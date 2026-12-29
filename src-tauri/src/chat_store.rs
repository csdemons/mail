//! Зашифрованные данные Talk. Восстанавливаемый кэш отделён от черновиков и очереди.
use super::{hash, queue_file::{lock, write_snapshot}, Store};
use crate::error::{AppError, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap, HashSet}, fs::{self, File}, path::Path};

const PAGE: usize = 100;
const MAX_ROOMS: usize = 24;
const MAX_TEXT: usize = 64 * 1024;
const MAX_STATE: usize = 8 * 1024 * 1024;
const MAX_CACHE: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Draft {
    pub text: String,
    pub mentions: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Phase { Waiting, Sending, Uncertain, Blocked }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Outgoing {
    pub id: String,
    pub token: String,
    pub text: String,
    pub reply_to: Option<i64>,
    pub silent: bool,
    pub phase: Phase,
    pub created: i64,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Data {
    #[serde(default)]
    pub organizer: BTreeMap<String, (String, Vec<i64>)>,
    pub drafts: HashMap<String, Draft>,
    pub items: Vec<Outgoing>,
}

pub(crate) fn new_id() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| AppError::Other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn invalid() -> AppError {
    AppError::Other("Не удалось прочитать очередь чата. Исходный файл сохранён.".into())
}

impl Data {
    pub fn draft(&mut self, token: String, draft: Draft) -> Result<()> {
        if draft.text.is_empty() {
            self.drafts.remove(&token);
        } else {
            if draft.text.len() > MAX_TEXT || draft.mentions.len() > 512 {
                return Err(AppError::Other("Черновик слишком большой.".into()));
            }
            self.drafts.insert(token, draft);
        }
        Ok(())
    }

    pub fn submit(&mut self, token: String, text: String, reply_to: Option<i64>, silent: bool) -> Result<()> {
        if self.items.len() >= 500 || text.trim().is_empty() || text.len() > MAX_TEXT {
            return Err(AppError::Other("Проверьте размер сообщения и свободное место в очереди чата.".into()));
        }
        let id = new_id()?;
        self.drafts.remove(&token);
        self.items.push(Outgoing {
            id, token, text, reply_to, silent, phase: Phase::Waiting,
            created: chrono::Utc::now().timestamp(),
        });
        Ok(())
    }

    /// Вызывать только под исключительной блокировкой отправителя.
    pub fn recover(&mut self) {
        for item in &mut self.items {
            if item.phase == Phase::Sending { item.phase = Phase::Uncertain; }
        }
    }

    pub fn prepare(&mut self, allowed: &HashSet<String>) -> Option<Outgoing> {
        for item in &mut self.items {
            if item.phase != Phase::Waiting { continue; }
            if !allowed.contains(&item.token) {
                item.phase = Phase::Blocked;
                continue;
            }
            item.phase = Phase::Sending;
            return Some(item.clone());
        }
        None
    }

    pub fn finish(&mut self, id: &str, ok: bool) {
        if ok {
            self.items.retain(|i| i.id != id);
        } else if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.phase = Phase::Uncertain;
        }
    }

    pub fn resolve(&mut self, id: &str, retry: bool) -> Result<()> {
        let pos = self.items.iter().position(|i| i.id == id && i.phase != Phase::Sending)
            .ok_or_else(|| AppError::Other("Сообщение уже отправлено или отправляется.".into()))?;
        if retry {
            if self.items[pos].phase == Phase::Waiting {
                return Err(AppError::Other("Сообщение уже в очереди.".into()));
            }
            self.items[pos].id = new_id()?;
            self.items[pos].phase = Phase::Waiting;
        } else { self.items.remove(pos); }
        Ok(())
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Cache {
    at: i64,
    pub rooms: Vec<Value>,
    history: HashMap<String, (i64, Vec<Value>)>,
}

impl Cache {
    pub fn allowed(&self, token: &str) -> bool {
        self.rooms.iter().any(|r| r["token"] == token)
    }

    pub fn available(&self, token: &str) -> bool {
        self.rooms.iter().any(|r| r["token"] == token && r["readOnly"] == false)
    }

    pub fn rooms(&mut self, rooms: Vec<Value>) {
        self.rooms = rooms.into_iter().filter(|r| r["sensitive"] == false && r["messageExpiration"] == 0
            && r["token"].as_str().is_some_and(|s| !s.is_empty())).map(|mut r| {
                r["hasCall"] = json!(false);
                r["inCall"] = json!(false);
                r["lastMessage"] = Value::Null;
                r
            }).collect();
        self.at = chrono::Utc::now().timestamp();
        self.history.retain(|k, _| self.rooms.iter().any(|r| r["token"] == *k));
    }

    pub fn update(&mut self, token: &str, messages: Vec<Value>, reset: bool) {
        if !self.allowed(token) { return; }
        let mut page = BTreeMap::new();
        if let Some((_, old)) = self.history.remove(token) {
            if !reset {
                for msg in old { page.insert(msg["id"].as_i64().unwrap_or(0), msg); }
            }
        }
        for mut msg in messages {
            let Some(id) = msg["id"].as_i64() else { continue };
            if msg["deleted"] != false || msg["expires"] != 0 {
                page.remove(&id);
            } else {
                if msg["update"] == true && !page.contains_key(&id) { continue; }
                msg["update"] = json!(false);
                page.insert(id, msg);
            }
        }
        while page.len() > PAGE { page.pop_first(); }
        self.history.insert(token.into(), (chrono::Utc::now().timestamp(), page.into_values().collect()));
        while self.history.len() > MAX_ROOMS { self.evict(); }
    }

    fn evict(&mut self) {
        if let Some(k) = self.history.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone()) {
            self.history.remove(&k);
        }
    }

    pub fn page(&self, token: &str) -> &[Value] {
        self.history.get(token).map_or(&[], |(_, v)| v.as_slice())
    }
}

fn state_file(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with("chat-state-") && (name.ends_with(".bin") || name.ends_with(".pending"))
}

pub(super) fn has_state(dir: &Path) -> Result<bool> {
    if !dir.try_exists()? { return Ok(false); }
    for entry in fs::read_dir(dir)? {
        if state_file(&entry?.path()) { return Ok(true); }
    }
    Ok(false)
}

impl Store {
    pub(crate) fn chat_enabled(&self) -> bool { self.days > 0 && !self.is_closed() }

    pub(crate) fn chat_executor(&self) -> Result<File> { lock(&self.dir, "talk-executor") }

    fn chat_lock(&self) -> Result<File> {
        let guard = lock(&self.dir, "talk-write")?;
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        Ok(guard)
    }

    fn read_chat(&self, name: &str) -> Result<Data> {
        let path = self.dir.join(name);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.dir.is_dir()
                && !path.with_extension("pending").try_exists()? => return Ok(Data::default()),
            Ok(m) if m.is_file() && m.len() <= (MAX_STATE + 40) as u64 => {}
            _ => return Err(invalid()),
        }
        let bytes = self.read_file(name).ok_or_else(invalid)?;
        serde_json::from_slice(&bytes).map_err(|_| invalid())
    }

    pub(crate) fn chat_clear_guards(&self) -> Result<(File, File)> {
        let exec = self.chat_executor()?;
        let writer = self.chat_lock()?;
        for entry in fs::read_dir(&self.dir)? {
            let path = entry?.path();
            if !state_file(&path) { continue; }
            let name = path.with_extension("bin");
            let data = self.read_chat(name.file_name().and_then(|n| n.to_str()).ok_or_else(invalid)?)?;
            if !data.items.is_empty() || !data.drafts.is_empty() {
                return Err(AppError::Other("Сохраните или удалите черновики и исходящие сообщения чата перед очисткой.".into()));
            }
        }
        Ok((exec, writer))
    }

    pub(crate) fn chat_read<R>(&self, id: &str, f: impl FnOnce(&Data) -> R) -> Result<R> {
        let _guard = self.chat_lock()?;
        Ok(f(&self.read_chat(&format!("chat-state-{}.bin", hash(id)))?))
    }

    pub(crate) fn chat_edit<R>(&self, id: &str, f: impl FnOnce(&mut Data) -> Result<R>) -> Result<R> {
        let _guard = self.chat_lock()?;
        let name = format!("chat-state-{}.bin", hash(id));
        let mut data = self.read_chat(&name)?;
        let result = f(&mut data)?;
        let bytes = serde_json::to_vec(&data).map_err(|_| invalid())?;
        if bytes.len() > MAX_STATE { return Err(AppError::Other("Очередь чата заполнена.".into())); }
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        write_snapshot(&self.dir, &self.cipher, &name, &bytes)?;
        Ok(result)
    }

    pub(crate) fn chat_cache<R>(&self, id: &str, write: bool, f: impl FnOnce(&mut Cache) -> R) -> Result<R> {
        let _guard = lock(&self.dir, "talk-cache")?;
        if self.is_closed() { return Err(AppError::NotLoggedIn); }
        let name = format!("chat-cache-{}.bin", hash(id));
        let mut cache: Cache = self.read_file(&name).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let cutoff = chrono::Utc::now().timestamp() - i64::from(self.days.clamp(1, 7)) * 86400;
        if cache.at < cutoff { cache = Cache::default(); }
        cache.history.retain(|_, (t, v)| {
            v.retain(|m| m["timestamp"].as_i64().is_some_and(|ts| ts >= cutoff));
            *t >= cutoff && !v.is_empty()
        });
        let result = f(&mut cache);
        if write && !self.is_closed() {
            loop {
                let bytes = serde_json::to_vec(&cache).map_err(|_| invalid())?;
                if bytes.len() <= MAX_CACHE {
                    self.write_file(&name, &bytes)?;
                    break;
                }
                if cache.history.is_empty() {
                    let _ = fs::remove_file(self.dir.join(&name));
                    return Err(AppError::Other("Слишком большой список чатов.".into()));
                }
                cache.evict();
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tests::store_in;

    fn fixture(name: &str, body: impl FnOnce(&Store)) {
        let base = std::env::temp_dir().join(format!("atom-chat-{}-{name}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let st = store_in(&base.join("profile"), 7);
        body(&st);
        drop(st);
        fs::remove_dir_all(base).unwrap();
    }

    fn room(token: &str, secret: bool, expiration: i64) -> Value {
        json!({"token":token, "sensitive":secret, "messageExpiration":expiration, "readOnly":false,
            "hasCall":true, "lastMessage":"private"})
    }

    #[test]
    fn history_excludes_sensitive_expiring_and_removed_rooms() {
        let mut c = Cache::default();
        c.rooms(vec![room("a",false,0), room("s",true,0), room("e",false,60)]);
        assert!(c.available("a") && !c.allowed("s") && !c.allowed("e"));
        assert!(c.rooms[0]["lastMessage"].is_null());
        assert_eq!(c.rooms[0]["hasCall"], false);
        c.update("a", (1..=140).map(|id| json!({"id":id,"deleted":false,"expires":0})).collect(), true);
        assert_eq!(c.page("a").len(), 100);
        c.update("a", vec![
            json!({"id":140,"deleted":true}), json!({"id":139,"expires":500,"deleted":false}),
            json!({"id":138,"deleted":false,"expires":0,"update":true,"text":"edited"}),
        ],false);
        assert_eq!(c.page("a").len(), 98);
        assert_eq!(c.page("a").last().unwrap()["text"],"edited");
        c.rooms(vec![room("a",true,0)]);
        assert!(c.page("a").is_empty());
    }

    #[test]
    fn encrypted_history_reopens_for_one_identity_only() {
        fixture("cache", |st| {
            st.chat_cache("alice", true, |c| {
                c.rooms(vec![room("a",false,0)]);
                c.update("a",vec![json!({"id":1,"deleted":false,"expires":0,
                    "text":"private-text","timestamp":chrono::Utc::now().timestamp()})],true);
            }).unwrap();
            let reopened = store_in(&st.dir, 7);
            assert!(reopened.chat_cache("bob",false, |c| c.page("a").is_empty()).unwrap());
            assert_eq!(reopened.chat_cache("alice",false, |c| c.page("a")[0]["text"].clone()).unwrap(),"private-text");
            let raw = fs::read(st.dir.join(format!("chat-cache-{}.bin",hash("alice")))).unwrap();
            assert!(!raw.windows(12).any(|w| w == b"private-text"));
        });
    }

    #[test]
    fn durable_draft_and_submission_are_one_transaction() {
        fixture("draft", |st| {
            st.chat_edit("one", |d| d.draft("a".into(), Draft { text:"draft-body".into(), mentions:vec![] })).unwrap();
            assert!(st.chat_clear_guards().is_err());
            let fresh = store_in(&st.dir, 7);
            assert!(fresh.chat_read("two", |d| d.drafts.is_empty()).unwrap());
            assert_eq!(fresh.chat_read("one", |d| d.drafts["a"].text.clone()).unwrap(),"draft-body");
            let tmp = st.dir.join(format!("chat-state-{}.pending", hash("one")));
            fs::create_dir(&tmp).unwrap();
            assert!(fresh.chat_edit("one", |d| d.submit("a".into(),"draft-body".into(),Some(8),true)).is_err());
            fs::remove_dir(&tmp).unwrap();
            assert!(fresh.chat_read("one", |d| d.drafts.contains_key("a") && d.items.is_empty()).unwrap());
            fresh.chat_edit("one", |d| d.submit("a".into(),"draft-body".into(),Some(8),true)).unwrap();
            assert!(fresh.chat_read("one", |d| d.drafts.is_empty() && d.items[0].silent && d.items[0].reply_to == Some(8)).unwrap());
        });
    }

    #[test]
    fn interrupted_attempt_requires_explicit_retry() {
        fixture("restart", |st| {
            let allowed = HashSet::from(["a".to_owned()]);
            let id = st.chat_edit("one",|d| {
                d.submit("a".into(),"message".into(),None,false)?;
                Ok(d.prepare(&allowed).unwrap().id)
            }).unwrap();
            let fresh = store_in(&st.dir, 7);
            fresh.chat_edit("one",|d| {
                assert!(d.resolve(&id,true).is_err());
                d.recover();
                assert!(d.prepare(&allowed).is_none());
                assert_eq!(d.items[0].phase,Phase::Uncertain);
                d.resolve(&id,true)?;
                assert_ne!(d.items[0].id,id);
                let next = d.prepare(&allowed).unwrap();
                d.finish(&next.id,true);
                Ok(())
            }).unwrap();
            assert!(fresh.chat_clear_guards().is_ok());
        });
    }

    #[test]
    fn missing_permission_does_not_send_or_drop_text() {
        let mut d=Data::default();
        d.submit("a".into(),"first".into(),None,false).unwrap();
        d.submit("b".into(),"second".into(),None,false).unwrap();
        let sent = d.prepare(&HashSet::from(["b".into()])).unwrap();
        assert_eq!(sent.token,"b");
        assert_eq!(d.items[0].phase,Phase::Blocked);
        assert_eq!(d.items[0].text,"first");
    }

    #[test]
    fn invalid_ciphertext_never_becomes_an_empty_outbox() {
        fixture("corrupt", |st| {
            let path=st.dir.join(format!("chat-state-{}.bin",hash("one")));
            fs::write(&path,[42;60]).unwrap();
            assert!(st.chat_edit("one",|d| d.submit("a".into(),"new".into(),None,false)).is_err());
            assert!(st.chat_clear_guards().is_err());
            assert_eq!(fs::read(path).unwrap(),vec![42;60]);
        });
    }
}
