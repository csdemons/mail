//! Единственная зафиксированная версия — queue.bin. Файл .pending никогда не
//! воспроизводится сам: в нём может быть ещё не подтверждённая пользователю запись.
use super::Store;
use crate::error::{AppError, Result};
use crate::offline::{Queue, BLOB};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

fn io_error(e: io::Error) -> AppError {
    AppError::Other(format!("Не удалось прочитать или сохранить очередь. Проверьте доступ и место на диске. {e}"))
}

// Файлы блокировки находятся рядом с каталогом профиля. Удалять их при
// освобождении нельзя: следующий процесс мог уже открыть тот же inode.
pub(super) fn lock(dir: &Path, name: &str) -> Result<File> {
    let path = dir.with_extension(name);
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    // Короткое пересечение с другим процессом или наследование дескриптора
    // между fork и exec не должно прерывать фиксацию ответа сервера.
    let mut retries = 25;
    loop {
        match try_lock(&options, &path) {
            Ok(file) => return Ok(file),
            Err(e) if retries > 0 && (e.kind() == io::ErrorKind::WouldBlock
                || (cfg!(windows) && e.raw_os_error() == Some(32))) => {
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(io_error(e)),
        }
    }
}

fn try_lock(options: &OpenOptions, path: &Path) -> io::Result<File> {
    let file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: дескриптор остаётся открытым на всё время блокировки.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(file)
}

#[cfg(unix)]
fn replace(tmp: &Path, dest: &Path) -> io::Result<()> {
    fs::rename(tmp, dest)?;
    // При ошибке после rename результат неопределён. Следующий вызов перечитает
    // текущий файл под блокировкой. Сетевой вызов после ошибки не разрешается.
    File::open(dest.parent().expect("queue directory"))?.sync_all()
}

#[cfg(windows)]
fn replace(tmp: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(tmp), wide(dest));
    // SAFETY: обе строки завершаются NUL и живут до возврата функции.
    let ok = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

fn read(dir: &Path, cipher: &XChaCha20Poly1305) -> Result<Queue> {
    let path = dir.join(BLOB);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !dir.is_dir() || dir.join("queue.pending").try_exists().map_err(io_error)?
                || dir.join("queue.tmp").try_exists().map_err(io_error)? {
                return Err(AppError::Other("Нет основной очереди. Проверьте хранилище и незавершённую запись.".into()));
            }
            return Ok(Queue::default());
        }
        Err(e) => return Err(io_error(e)),
        Ok(m) if !m.is_file() || m.len() < 24 + 16 => {
            return Err(AppError::Other("Файл очереди повреждён. Исходный файл сохранён.".into()));
        }
        _ => {}
    }
    let bytes = fs::read(path).map_err(io_error)?;
    let (nonce, ct) = bytes.split_at_checked(24)
        .ok_or_else(|| AppError::Other("Файл очереди обрезан.".into()))?;
    let plain = cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: ct, aad: BLOB.as_bytes() })
        .map_err(|_| AppError::Other("Не удалось расшифровать очередь. Проверьте ключ профиля. Файл сохранён.".into()))?;
    Queue::from_bytes(&plain)
}

fn commit(dir: &Path, cipher: &XChaCha20Poly1305, queue: &Queue) -> Result<()> {
    write_snapshot(dir, cipher, BLOB, &queue.to_bytes()?)
}

// Единый протокол записи для почты и чата. Имя файла входит в AAD.
pub(super) fn write_snapshot(dir: &Path, cipher: &XChaCha20Poly1305, name: &str, plain: &[u8]) -> Result<()> {
    let mut nonce = [0; 24];
    getrandom::getrandom(&mut nonce).map_err(|e| AppError::Other(e.to_string()))?;
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: name.as_bytes() })
        .map_err(|_| AppError::Other("Не удалось зашифровать очередь.".into()))?;
    let path = dir.join(name);
    let tmp = path.with_extension("pending");
    // Удалить хвост прерванной записи можно только после успешного чтения основной.
    if path.try_exists().map_err(io_error)? {
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(io_error(e)),
            _ => {}
        }
    }
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp).map_err(io_error)?;
    let written = file.write_all(&nonce).and_then(|_| file.write_all(&ct)).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = written.and_then(|_| replace(&tmp, &path)) {
        let _ = fs::remove_file(&tmp);
        return Err(io_error(e));
    }
    Ok(())
}

impl Store {
    /// Блокировка одного исполнителя на профиль удерживается и во время сети.
    pub(crate) fn queue_executor(&self) -> Result<File> {
        lock(&self.dir, "queue-executor")
    }

    fn queue_lock(&self) -> Result<File> {
        let guard = lock(&self.dir, "queue-write")?;
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        Ok(guard)
    }

    /// Снимок не кэшируется между записями. Отмена async-задачи не снимает
    /// блокировку с уже запущенной операции в spawn_blocking.
    pub(crate) fn queue_read<R>(&self, f: impl FnOnce(&Queue) -> R) -> Result<R> {
        let _guard = self.queue_lock()?;
        Ok(f(&read(&self.dir, &self.cipher)?))
    }

    pub(crate) fn queue_edit<R>(&self, f: impl FnOnce(&mut Queue) -> Result<R>) -> Result<R> {
        let _guard = self.queue_lock()?;
        let mut next = read(&self.dir, &self.cipher)?;
        let result = f(&mut next)?;
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        commit(&self.dir, &self.cipher, &next)?;
        Ok(result)
    }

    pub(crate) fn queue_prepare(&self) -> Result<Option<crate::offline::Item>> {
        let _guard = self.queue_lock()?;
        let mut next = read(&self.dir, &self.cipher)?;
        if next.items.is_empty() { return Ok(None); }
        let item = next.prepare_replay();
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        commit(&self.dir, &self.cipher, &next)?;
        Ok(item)
    }

    pub(crate) fn queue_clear_guards(&self) -> Result<(File, File, File, File)> {
        let executor = self.queue_executor()?;
        let writer = self.queue_lock()?;
        let q = read(&self.dir, &self.cipher)?;
        if !q.items.is_empty() || q.conflicts.iter().any(|c| c.retry.is_some()) {
            return Err(AppError::Other("В очереди или конфликтах остались действия и письма. Проверьте их перед очисткой.".into()));
        }
        let (chat, data) = self.chat_clear_guards()?;
        Ok((executor, writer, chat, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::store_in;
    use crate::offline::{encode, Op, MAX_ITEMS};

    fn fixture(name: &str, body: impl FnOnce(&Store)) {
        let base = std::env::temp_dir().join(format!("atom-q-{}-{name}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let st = store_in(&base.join("profile"), 7);
        body(&st);
        drop(st);
        fs::remove_dir_all(base).unwrap();
    }

    fn send() -> Op {
        Op::Send { raw: encode(b"Subject: example\r\n\r\nbody"), subject: "private-example".into(), to: vec![] }
    }

    #[test]
    fn queue_process_exit_after_prepare() {
        // Отдельный процесс прекращает работу без Drop и без фиксации результата.
        const CHILD: &str = "ATOM_TEST_QUEUE_CHILD_PID";
        if let Ok(pid) = std::env::var(CHILD) {
            let pid = pid.parse::<u32>().unwrap();
            let base = std::env::temp_dir().join(format!("atom-q-{pid}-exit"));
            let child = store_in(&base.join("profile"), 7);
            let _guard = child.queue_executor().unwrap();
            assert!(child.queue_prepare().unwrap().unwrap().in_flight);
            std::process::exit(72);
        }
        fixture("exit", |st| {
            st.queue_edit(|q| q.push(send())).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .env(CHILD, std::process::id().to_string())
                .arg("queue_process_exit_after_prepare").status().unwrap();
            assert_eq!(status.code(), Some(72));
            let _guard = st.queue_executor().unwrap();
            assert!(st.queue_prepare().unwrap().is_none());
            assert_eq!(st.queue_read(|q| q.conflicts[0].retry.clone()).unwrap(), Some(send()));
        });
    }

    #[test]
    fn encrypted_restart_after_send_keeps_one_manual_retry() {
        fixture("restart", |st| {
            let id = st.queue_edit(|q| q.push(send())).unwrap();
            let bytes = fs::read(st.dir.join(BLOB)).unwrap();
            assert!(!bytes.windows(15).any(|w| w == b"private-example"));
            let active = st.queue_prepare().unwrap().unwrap();
            assert_eq!(active.id, id);
            assert!(active.in_flight);
            assert!(st.queue_edit(|q| q.resolve_action(id, false)).is_err());
            // Процесс завершился после ответа SMTP, до фиксации результата.
            let fresh = store_in(&st.dir, 7);
            assert!(fresh.queue_prepare().unwrap().is_none());
            assert!(fresh.queue_clear_guards().is_err());
            let conflict = fresh.queue_read(|q| q.conflicts[0].clone()).unwrap();
            assert_eq!(conflict.retry, Some(send()));
            assert!(fresh.queue_edit(|q| q.resolve_action(conflict.id, true)).unwrap());
            assert!(fresh.queue_edit(|q| q.resolve_action(conflict.id, true)).is_err());
            assert_eq!(fresh.queue_read(|q| (q.items.len(), q.conflicts.len())).unwrap(), (1, 0));
        });
    }

    #[test]
    fn unreadable_or_invalid_queue_is_never_reinitialized() {
        fixture("corrupt", |st| {
            let path = st.dir.join(BLOB);
            assert!(st.queue_read(|q| q.items.is_empty()).unwrap());
            for bytes in [vec![], vec![0; 23], vec![7; 64]] {
                fs::write(&path, &bytes).unwrap();
                assert!(st.queue_edit(|q| q.push(send())).is_err());
                assert!(st.queue_prepare().is_err());
                assert!(st.queue_clear_guards().is_err());
                assert_eq!(fs::read(&path).unwrap(), bytes);
            }
            st.save_blob(BLOB, b"{}").unwrap();
            let before = fs::read(&path).unwrap();
            assert!(st.queue_edit(|q| q.push(send())).is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
            fs::remove_file(&path).unwrap();
            fs::create_dir(&path).unwrap();
            assert!(st.queue_prepare().is_err());
        });
    }

    #[test]
    fn write_failure_before_and_after_network_stops_replay() {
        fixture("io", |st| {
            let id = st.queue_edit(|q| q.push(send())).unwrap();
            let tmp = st.dir.join("queue.pending");
            let path = st.dir.join(BLOB);
            let before = fs::read(&path).unwrap();
            // Даже под root невозможно заменить каталог файлом.
            fs::create_dir(&tmp).unwrap();
            assert!(st.queue_prepare().is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
            fs::remove_dir(&tmp).unwrap();
            assert_eq!(st.queue_prepare().unwrap().unwrap().id, id);
            fs::create_dir(&tmp).unwrap();
            assert!(st.queue_edit(|q| q.complete(id, Ok(None))).is_err());
            fs::remove_dir(&tmp).unwrap();
            assert!(st.queue_prepare().unwrap().is_none());
            assert_eq!(st.queue_read(|q| q.conflicts.len()).unwrap(), 1);
        });
    }

    #[test]
    fn orphan_never_becomes_a_committed_send() {
        fixture("orphan", |st| {
            let tmp = st.dir.join("queue.pending");
            fs::write(&tmp, b"unfinished").unwrap();
            assert!(st.queue_prepare().is_err());
            assert_eq!(fs::read(&tmp).unwrap(), b"unfinished");
            fs::remove_file(&tmp).unwrap();
            let id = st.queue_edit(|q| q.push(send())).unwrap();
            fs::write(&tmp, b"unfinished").unwrap();
            assert_eq!(st.queue_prepare().unwrap().unwrap().id, id);
            assert!(!tmp.exists());
        });
    }

    #[test]
    fn exclusive_executor_and_no_lost_updates_across_sessions() {
        fixture("sessions", |st| {
            let second = store_in(&st.dir, 7);
            let guard = st.queue_executor().unwrap();
            assert!(second.queue_executor().is_err());
            let id = st.queue_edit(|q| q.push(send())).unwrap();
            st.queue_prepare().unwrap().unwrap();
            let next = second.queue_edit(|q| q.push(send())).unwrap();
            st.queue_edit(|q| q.complete(id, Ok(None))).unwrap();
            drop(guard);
            let _new = second.queue_executor().unwrap();
            assert_eq!(second.queue_read(|q| q.items[0].id).unwrap(), next);
            assert_eq!(second.queue_read(|q| q.items.len()).unwrap(), 1);
        });
    }

    #[test]
    fn schedule_timeout_and_full_queue_retain_original() {
        let mut q = Queue::default();
        let op = Op::Schedule { raw: encode(b"mail"), subject: "test".into(), send_at: "2030-01-01T10:00:00Z".into() };
        let id = q.push(op.clone()).unwrap();
        assert!(q.prepare_replay().unwrap().in_flight);
        assert!(q.complete(id, Err(AppError::Timeout)).unwrap());
        for _ in 0..MAX_ITEMS {
            q.push(Op::Delete { folder: "Trash".into(), targets: vec![], trash: None }).unwrap();
        }
        let cid = q.conflicts[0].id;
        assert!(q.resolve_action(cid, true).is_err());
        assert_eq!(q.conflicts[0].retry, Some(op));
        for n in 0..250 { q.conflict(n.to_string(), "test".into(), None); }
        assert_eq!(q.conflicts[0].id, cid);
    }

    #[test]
    fn unreachable_before_smtp_does_not_lose_mime() {
        let mut q = Queue::default();
        let id = q.push(send()).unwrap();
        q.prepare_replay().unwrap();
        assert!(q.complete(id, Err(AppError::Unreachable("smtp".into(), "down".into()))).unwrap());
        assert!(!q.items[0].in_flight);
        assert_eq!(q.prepare_replay().unwrap().id, id);
        q.complete(id, Err(AppError::DeliveryUnknown("lost reply".into()))).unwrap();
        assert!(q.prepare_replay().is_none());
        assert_eq!(q.conflicts[0].retry, Some(send()));
    }
}
