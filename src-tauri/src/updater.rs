//! Проверка и установка обновлений.
//!
//! К каждому релизу CI прикладывает `latest.json`: версия, список изменений и для
//! каждой сборки — имя файла, ссылка и SHA-256. Клиент читает его по постоянной
//! ссылке `releases/latest/download/latest.json` (это не API GitHub, лимита
//! 60 запросов в час на IP нет), выбирает файл своей сборки, скачивает,
//! сверяет SHA-256 и ставит:
//! - Windows — установщик NSIS в тихом режиме, программа закрывается;
//! - Linux .deb/.rpm — через `pkexec` (пароль администратора); не вышло —
//!   пользователь получает путь к пакету и команду;
//! - AppImage — файл заменяется на месте, без прав администратора;
//! - macOS — программа (`.app`) заменяется на месте из архива `.app.tar.gz`.
//!
//! Подлинность: `latest.json` подписан ключом Ed25519 (файл `latest.json.sig`
//! рядом). Закрытый ключ есть только у сборки релизов (секрет CI), открытый
//! встроен в программу. Без верной подписи обновление не предлагается; без
//! SHA-256 у файла сборки — не скачивается. Версия ниже или равная текущей
//! не ставится (защита от отката на старую уязвимую версию).
//!
//! Администратор может переопределить адрес (внутреннее зеркало: туда копируются
//! `latest.json`, `latest.json.sig` и пакеты без изменений) или отключить проверку
//! файлом `update.json`: `{"url": "https://…/latest.json", "disabled": false}` —
//! только в `/etc/rrcki-mail/` или `%ProgramData%\RRCKI Mail\` (каталоги, куда
//! пишет только администратор).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{AppError, Result};

pub const DEFAULT_MANIFEST_URL: &str = "https://github.com/csdemons/mail/releases/latest/download/latest.json";

/// Открытые ключи подписи `latest.json` (Ed25519, base64 32 байт). Несколько —
/// чтобы сменить ключ: новый добавляется заранее, старый убирается позже.
const UPDATE_PUBLIC_KEYS: &[&str] = &["UhcIkgOlNtHqJjtYlNf4Ij6HHuRbEgFNh+zptMcVBaY="];

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

fn decode_key(b64: &str) -> Option<ed25519_dalek::VerifyingKey> {
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    ed25519_dalek::VerifyingKey::from_bytes(&raw.try_into().ok()?).ok()
}

fn trusted_keys() -> Vec<ed25519_dalek::VerifyingKey> {
    #[allow(unused_mut)]
    let mut keys: Vec<_> = UPDATE_PUBLIC_KEYS.iter().filter_map(|k| decode_key(k)).collect();
    // E2E: мок-сервер подписывает тестовым ключом. В релизной сборке этого кода нет.
    #[cfg(debug_assertions)]
    if let Ok(k) = std::env::var("RRCKI_E2E_UPDATE_PUBKEY") {
        keys.extend(decode_key(&k));
    }
    keys
}

/// Проверяет подпись (base64 64 байт) ровно над байтами `latest.json`.
pub fn verify_manifest(body: &[u8], signature_b64: &str, keys: &[ed25519_dalek::VerifyingKey]) -> Result<()> {
    use base64::Engine as _;
    let bad = || AppError::Other("Подпись обновления не прошла проверку — обновление не предлагается".into());
    let raw = base64::engine::general_purpose::STANDARD.decode(signature_b64.trim()).map_err(|_| bad())?;
    let sig = ed25519_dalek::Signature::from_slice(&raw).map_err(|_| bad())?;
    if keys.iter().any(|k| k.verify_strict(body, &sig).is_ok()) {
        Ok(())
    } else {
        Err(bad())
    }
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Разбор подписанного манифеста: версия и у каждого файла — SHA-256.
pub fn parse_manifest(body: &[u8]) -> Result<Manifest> {
    let m: Manifest = serde_json::from_slice(body).map_err(|e| AppError::Other(format!("Некорректный latest.json: {e}")))?;
    if parse_version(&m.version).iter().all(|&n| n == 0) {
        return Err(AppError::Other("latest.json: нет версии".into()));
    }
    for (variant, a) in &m.assets {
        if !is_sha256_hex(a.sha256.trim().trim_start_matches("sha256:")) {
            return Err(AppError::Other(format!("latest.json: у файла «{variant}» нет корректной SHA-256")));
        }
    }
    Ok(m)
}

#[derive(Debug, Clone, Deserialize)]
pub struct ManifestAsset {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: String,
    #[serde(default)]
    pub assets: HashMap<String, ManifestAsset>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateConfig {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub version: String,
    pub notes: String,
    pub size: u64,
    pub file_name: String,
    /// Сборка, для которой выбран файл (win, win8, deb, astra17, rpm, appimage).
    pub variant: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    /// Программа сейчас закроется (установщик запущен / будет перезапуск).
    pub restarting: bool,
    /// Если поставить автоматически не удалось — что сделать вручную.
    pub manual: Option<String>,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
}

fn http(timeout: Duration) -> Result<reqwest::Client> {
    // Только системные корни, намеренно: вшитый УЦ (certs/extra-ca.pem) не должен влиять
    // на доверие к обновлениям — иначе он смог бы подменить релиз. См. tls.rs.
    reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("RRCKI Mail/", env!("CARGO_PKG_VERSION"), " (updater)"))
        .build()
        .map_err(|e| AppError::Other(format!("HTTP-клиент: {e}")))
}

fn net(e: reqwest::Error) -> AppError {
    let mut detail = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(cause) = src {
        detail.push_str(&format!(": {cause}"));
        src = cause.source();
    }
    AppError::Other(format!("Сервер обновлений недоступен: {detail}"))
}

/// `update.json` администратора. Пользовательский каталог читается только в
/// отладочной сборке (E2E) — в релизе пользователь не может подменить источник.
pub fn load_config(user_config_dir: Option<&Path>) -> UpdateConfig {
    #[cfg(not(debug_assertions))]
    let user_config_dir: Option<&Path> = {
        let _ = user_config_dir;
        None
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        if let Ok(pd) = std::env::var("ProgramData") {
            paths.push(Path::new(&pd).join("RRCKI Mail").join("update.json"));
        }
    } else {
        paths.push(PathBuf::from("/etc/rrcki-mail/update.json"));
    }
    if let Some(d) = user_config_dir {
        paths.push(d.join("update.json"));
    }
    let mut cfg = UpdateConfig::default();
    for p in paths {
        if let Ok(raw) = std::fs::read(&p) {
            if let Ok(c) = serde_json::from_slice::<UpdateConfig>(&raw) {
                if c.url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
                    cfg.url = c.url;
                }
                cfg.disabled |= c.disabled;
            }
        }
    }
    // Групповая политика Windows (HKLM) важнее файлов.
    #[cfg(windows)]
    {
        if let Some(v) = crate::policy::registry::dword("UpdateDisabled") {
            cfg.disabled = v != 0;
        }
        if let Some(u) = crate::policy::registry::string("UpdateUrl").filter(|u| !u.trim().is_empty()) {
            cfg.url = Some(u);
        }
    }
    cfg
}

/// 0.3.10 > 0.3.9; суффиксы (`-beta`) отбрасываются.
pub fn parse_version(v: &str) -> Vec<u64> {
    v.trim()
        .trim_start_matches('v')
        .split(['-', '+', '~'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (parse_version(candidate), parse_version(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Установлен ли DEB-пакет. Имя пакета менялось (`rrcki-mail` → `atom-workspace`),
/// поэтому смотрим оба списка файлов: иначе чистая установка новой версии не считалась
/// бы вариантом deb и автообновление молчало.
fn deb_installed_in(root: &Path) -> bool {
    ["atom-workspace.list", "rrcki-mail.list"].iter().any(|name| root.join(name).exists())
}

/// Установлен ли RPM: имя пакета тоже менялось — проверяем оба.
fn rpm_installed() -> bool {
    ["atom-workspace", "rrcki-mail"].iter().any(|name| {
        std::process::Command::new("rpm").args(["-q", name]).output().map(|o| o.status.success()).unwrap_or(false)
    })
}

/// Какая сборка запущена. `forced` — сборка задана при компиляции (Astra 1.7).
pub fn detect_variant(forced: Option<&str>) -> String {
    // E2E: сборка без установки, «вариант» задаёт тест. В релизе этого кода нет.
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("RRCKI_E2E_VARIANT") {
        return v;
    }
    if let Some(v) = forced {
        return v.to_string();
    }
    if cfg!(windows) {
        // Сборка под Windows 8 — цель x86_64-win7-windows-*: target_vendor = "win7".
        return if cfg!(target_vendor = "win7") { "win8".into() } else { "win".into() };
    }
    if cfg!(target_os = "macos") {
        // Только установленная программа (внутри .app) обновляется сама.
        return if mac_bundle().is_some() { "mac".into() } else { "unknown".into() };
    }
    if std::env::var_os("APPIMAGE").is_some() {
        return "appimage".into();
    }
    if deb_installed_in(Path::new("/var/lib/dpkg/info")) {
        return "deb".into();
    }
    if rpm_installed() {
        return "rpm".into();
    }
    // Запуск из каталога сборки и т.п. — автообновления нет.
    "unknown".into()
}

async fn fetch_small(client: &reqwest::Client, url: &str, what: &str) -> Result<Vec<u8>> {
    let mut resp = client.get(url).send().await.map_err(net)?;
    if !resp.status().is_success() {
        return Err(AppError::Other(format!("Сервер обновлений: {what} — HTTP {}", resp.status())));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_MANIFEST_BYTES {
            return Err(AppError::Other(format!("Сервер обновлений: {what} слишком большой")));
        }
    }
    Ok(body)
}

/// `latest.json` и его подпись `latest.json.sig`; без верной подписи — ошибка.
pub async fn fetch_manifest(url: &str) -> Result<Manifest> {
    let parsed = url::Url::parse(url).map_err(|_| AppError::Other("Некорректный адрес обновлений".into()))?;
    if parsed.scheme() != "https" {
        return Err(AppError::Other("Обновления проверяются только по https".into()));
    }
    let client = http(Duration::from_secs(30))?;
    let body = fetch_small(&client, url, "latest.json").await?;
    let sig = fetch_small(&client, &format!("{url}.sig"), "подпись latest.json.sig").await?;
    verify_manifest(&body, &String::from_utf8_lossy(&sig), &trusted_keys())?;
    parse_manifest(&body)
}

pub fn pick(manifest: &Manifest, variant: &str) -> Option<ManifestAsset> {
    manifest.assets.get(variant).cloned()
}

/// Только https и только файлы с ожидаемым расширением.
fn check_asset(asset: &ManifestAsset) -> Result<()> {
    let url = url::Url::parse(&asset.url).map_err(|_| AppError::Other("Некорректная ссылка на обновление".into()))?;
    if url.scheme() != "https" {
        return Err(AppError::Other("Обновление должно скачиваться по https".into()));
    }
    let ok_ext = [".exe", ".deb", ".rpm", ".AppImage", ".app.tar.gz"].iter().any(|e| asset.name.ends_with(e));
    if !ok_ext || asset.name.contains(['/', '\\']) || asset.name.starts_with('.') {
        return Err(AppError::Other("Неожиданный файл обновления".into()));
    }
    Ok(())
}

/// Личный каталог для загрузки обновления: новый, только для текущего пользователя.
///
/// Общий `/tmp` нельзя: на многопользовательском Linux (терминальная ферма) другой
/// пользователь мог бы заранее создать каталог и подменить пакет между проверкой
/// SHA-256 и установкой через pkexec (от root). Поэтому: `$XDG_RUNTIME_DIR` или
/// `~/.cache/rrcki-mail` (0700, владелец — мы), внутри — новый каталог (mkdir
/// не принимает существующий), файлы создаются с O_EXCL и без перехода по ссылкам.
pub fn private_download_dir() -> Result<PathBuf> {
    private_dir("update")
}

/// Новый личный каталог (0700) для временных файлов: обновление, перетащенные вложения.
/// Общий личный временный каталог программы (там создаются каталоги `private_dir`).
pub(crate) fn private_root() -> Result<PathBuf> {
    private_base()
}

pub fn private_dir(prefix: &str) -> Result<PathBuf> {
    let base = private_base()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    for n in 0..20u32 {
        let dir = base.join(format!("{prefix}-{}-{stamp:x}-{n}", std::process::id()));
        #[allow(unused_mut)] // mode() — только в unix
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&dir) {
            Ok(()) => {
                crate::winacl::restrict(&dir);
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(AppError::Other("Не удалось создать временный каталог".into()))
}

#[cfg(unix)]
fn private_base() -> Result<PathBuf> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    // SAFETY: getuid() не имеет побочных эффектов и не может завершиться ошибкой.
    let uid = unsafe { libc::getuid() };
    let owned_private = |p: &Path| {
        std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink() && m.uid() == uid && m.mode() & 0o077 == 0)
    };
    if let Some(run) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        if owned_private(&run) {
            let dir = run.join("rrcki-mail");
            let _ = std::fs::DirBuilder::new().recursive(true).create(&dir);
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            if owned_private(&dir) {
                return Ok(dir);
            }
        }
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| AppError::Other("Не найден домашний каталог".into()))?;
    let dir = home.join(".cache").join("rrcki-mail");
    std::fs::DirBuilder::new().recursive(true).create(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    if !owned_private(&dir) {
        return Err(AppError::Other(format!("Каталог {} принадлежит другому пользователю или доступен другим — обновление не скачивается", dir.display())));
    }
    Ok(dir)
}

#[cfg(not(unix))]
fn private_base() -> Result<PathBuf> {
    // %TEMP% в Windows у каждого пользователя свой.
    Ok(std::env::temp_dir())
}

/// Новый файл: не перезаписывает существующий и не идёт по символьной ссылке.
pub fn create_new_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    o.open(path)
}

/// SHA-256 файла на диске — сверяется непосредственно перед установкой.
pub fn verify_file(path: &Path, sha256: &str) -> Result<()> {
    use std::io::Read as _;
    let want = sha256.trim().trim_start_matches("sha256:").to_ascii_lowercase();
    let mut f = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !is_sha256_hex(&want) || got != want {
        return Err(AppError::Other("Файл обновления изменился после загрузки — установка отменена".into()));
    }
    Ok(())
}

/// Скачивает файл в личный каталог `dir` и проверяет SHA-256.
pub async fn download(asset: &ManifestAsset, dir: &Path, progress: &Progress) -> Result<PathBuf> {
    check_asset(asset)?;
    let path = dir.join(&asset.name);
    let part = dir.join(format!("{}.part", asset.name));
    let mut resp = http(Duration::from_secs(60 * 60))?.get(&asset.url).send().await.map_err(net)?;
    if !resp.status().is_success() {
        return Err(AppError::Other(format!("Скачивание обновления: HTTP {}", resp.status())));
    }
    progress.done.store(0, Ordering::Relaxed);
    progress.total.store(resp.content_length().unwrap_or(asset.size), Ordering::Relaxed);
    let mut hasher = Sha256::new();
    let mut file = tokio::fs::File::from_std(create_new_file(&part)?);
    use tokio::io::AsyncWriteExt;
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        progress.done.fetch_add(chunk.len() as u64, Ordering::Relaxed);
    }
    file.flush().await?;
    drop(file);
    let got: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let want = asset.sha256.trim().trim_start_matches("sha256:").to_ascii_lowercase();
    // SHA-256 обязательна: манифест подписан, сумма в нём гарантирует целостность файла.
    if !is_sha256_hex(&want) || got != want {
        let _ = std::fs::remove_file(&part);
        return Err(AppError::Other("Контрольная сумма обновления не совпала — файл повреждён или подменён".into()));
    }
    std::fs::rename(&part, &path)?;
    // Хэш выше посчитан по потоку из сети; теперь — по самому файлу на диске.
    verify_file(&path, &asset.sha256)?;
    Ok(path)
}

/// Ставит скачанный файл. На Windows и для AppImage программа после этого
/// должна закрыться (`restarting: true`).
pub fn install(variant: &str, file: &Path) -> Result<InstallResult> {
    let manual = |cmd: String| Ok(InstallResult { restarting: false, manual: Some(cmd) });
    match variant {
        "win" | "win8" => {
            // /P — без вопросов, только окно прогресса; /R — запустить программу после установки.
            match std::process::Command::new(file).args(["/P", "/R"]).spawn() {
                Ok(_) => Ok(InstallResult { restarting: true, manual: None }),
                // 740 — программа установлена «для всех пользователей» (Program Files),
                // установщику нужны права администратора. CreateProcess их не
                // запрашивает; запуск через оболочку (как двойной щелчок) покажет UAC.
                Err(e) if e.raw_os_error() == Some(740) => {
                    run_elevated(file)?;
                    Ok(InstallResult { restarting: true, manual: None })
                }
                Err(e) => Err(AppError::Other(format!("Не удалось запустить установщик: {e}"))),
            }
        }
        "appimage" => {
            let target = std::env::var_os("APPIMAGE").map(PathBuf::from).ok_or_else(|| AppError::Other("Путь к AppImage неизвестен".into()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))?;
            }
            // rename в пределах одного каталога атомарен; иначе — копирование.
            if std::fs::rename(file, &target).is_err() {
                std::fs::copy(file, &target)?;
            }
            std::process::Command::new(&target).spawn().map_err(|e| AppError::Other(format!("Перезапуск: {e}")))?;
            Ok(InstallResult { restarting: true, manual: None })
        }
        "deb" | "astra17" | "rpm" => {
            let path = file.display().to_string();
            let (tool, args): (&str, Vec<&str>) = if variant == "rpm" {
                ("dnf", vec!["install", "-y", &path])
            } else {
                // Без --allow-downgrades: подписанный манифест и так не предлагает старых версий.
                ("apt-get", vec!["install", "-y", &path])
            };
            let hint = format!("sudo {tool} {}", args.iter().map(|a| if a.contains(' ') { format!("'{a}'") } else { a.to_string() }).collect::<Vec<_>>().join(" "));
            let status = std::process::Command::new("pkexec").arg(tool).args(&args).status();
            match status {
                Ok(s) if s.success() => {
                    // Пакет обновил /usr/bin/rrcki-mail — запускаем новую версию.
                    let _ = std::process::Command::new("/usr/bin/rrcki-mail").spawn();
                    Ok(InstallResult { restarting: true, manual: None })
                }
                _ => manual(hint),
            }
        }
        "mac" => install_mac(file),
        _ => manual(format!("Скачанный файл: {}", file.display())),
    }
}

fn codesign_valid(app: &Path) -> bool {
    std::process::Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(app).status().is_ok_and(|s| s.success())
}

/// Team ID подписи (`None` — подпись ad-hoc или её нет).
fn team_id(app: &Path) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/codesign").arg("-dv").arg(app).output().ok()?;
    parse_team_id(&String::from_utf8_lossy(&out.stderr))
}

fn parse_team_id(codesign_dv: &str) -> Option<String> {
    codesign_dv.lines().find_map(|l| l.strip_prefix("TeamIdentifier=")).map(str::trim).filter(|t| !t.is_empty() && *t != "not set").map(str::to_string)
}

/// Папка программы `….app`, если запущена установленная программа.
fn mac_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?.to_path_buf();
    (bundle.extension().is_some_and(|e| e == "app") && exe.parent()?.ends_with("Contents/MacOS")).then_some(bundle)
}

/// Наибольший распакованный размер программы и число файлов в архиве обновления macOS.
const MAX_APP_UNPACKED: u64 = 1024 * 1024 * 1024;
const MAX_APP_ENTRIES: usize = 50_000;

/// Архив обновления macOS (`.app.tar.gz`): ровно одна папка `*.app` верхнего уровня;
/// только файлы, папки и символьные ссылки; ни абсолютных путей, ни `..`; ссылки — внутри
/// `.app`; ограничены суммарный размер и число записей. Проверка — до распаковки
/// системным `tar`, хотя архив и так подписан (SHA-256 из подписанного latest.json).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn check_app_archive(path: &Path) -> std::result::Result<(), String> {
    use std::path::Component;
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(f));
    let mut top: Option<std::ffi::OsString> = None;
    let (mut total, mut count) = (0u64, 0usize);
    for entry in ar.entries().map_err(|e| format!("архив не читается: {e}"))? {
        let entry = entry.map_err(|e| format!("архив не читается: {e}"))?;
        count += 1;
        if count > MAX_APP_ENTRIES {
            return Err("слишком много файлов".into());
        }
        let p = entry.path().map_err(|e| e.to_string())?.into_owned();
        let mut depth: Vec<std::ffi::OsString> = Vec::new();
        for c in p.components() {
            match c {
                Component::Normal(n) => depth.push(n.to_os_string()),
                Component::CurDir => {}
                _ => return Err(format!("недопустимый путь {}", p.display())),
            }
        }
        let Some(first) = depth.first() else { continue };
        if !Path::new(first).extension().is_some_and(|e| e == "app") {
            return Err(format!("файл вне папки программы: {}", p.display()));
        }
        match &top {
            None => top = Some(first.clone()),
            Some(t) if t != first => return Err("в архиве больше одной программы".into()),
            _ => {}
        }
        let kind = entry.header().entry_type();
        if kind.is_symlink() {
            let target = entry.link_name().map_err(|e| e.to_string())?.ok_or("ссылка без цели")?.into_owned();
            // Цель относительно папки, где лежит ссылка, не выходит за пределы .app.
            let mut at: i64 = depth.len() as i64 - 1;
            for c in target.components() {
                match c {
                    Component::Normal(_) => at += 1,
                    Component::CurDir => {}
                    Component::ParentDir => at -= 1,
                    _ => return Err(format!("ссылка наружу: {} → {}", p.display(), target.display())),
                }
                if at < 1 {
                    return Err(format!("ссылка наружу: {} → {}", p.display(), target.display()));
                }
            }
        } else if !(kind.is_file() || kind.is_dir()) {
            return Err(format!("недопустимый тип записи: {}", p.display()));
        }
        total = total.saturating_add(entry.header().size().unwrap_or(0));
        if total > MAX_APP_UNPACKED {
            return Err("распакованная программа слишком большая".into());
        }
    }
    top.map(|_| ()).ok_or_else(|| "в архиве нет программы (.app)".into())
}

/// macOS: архив с новой `.app` распаковывается рядом со скачанным файлом, затем
/// старая программа заменяется новой (переименованием в той же папке) и запускается.
fn install_mac(file: &Path) -> Result<InstallResult> {
    let bundle = mac_bundle().ok_or_else(|| AppError::Other("Программа запущена не из папки «Программы»".into()))?;
    let reveal = |why: String| {
        let _ = std::process::Command::new("/usr/bin/open").arg("-R").arg(file).spawn();
        Ok(InstallResult { restarting: false, manual: Some(format!("{why}. Архив с новой версией открыт в Finder: распакуйте его и перетащите программу в «Программы». Файл: {}", file.display())) })
    };
    // Состав архива проверяется до распаковки: одна папка .app, без выхода за её пределы.
    if let Err(e) = check_app_archive(file) {
        return reveal(format!("Архив обновления отклонён: {e}"));
    }
    let dir = file.parent().ok_or_else(|| AppError::Other("Каталог загрузки неизвестен".into()))?.join("unpacked");
    std::fs::create_dir(&dir)?;
    let ok = std::process::Command::new("/usr/bin/tar").arg("-xzf").arg(file).arg("-C").arg(&dir).status().map(|s| s.success()).unwrap_or(false);
    let new_app = std::fs::read_dir(&dir).ok().and_then(|mut it| it.find_map(|e| e.ok().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "app"))));
    let Some(new_app) = new_app.filter(|_| ok) else {
        return reveal("Архив обновления не распаковался".into());
    };
    // Подпись новой программы цела, а если текущая подписана сертификатом разработчика
    // (Developer ID), новая подписана тем же разработчиком (Team ID).
    if !codesign_valid(&new_app) {
        return reveal("Подпись новой версии не прошла проверку — обновление не установлено".into());
    }
    if let Some(team) = team_id(&bundle) {
        if team_id(&new_app).as_deref() != Some(team.as_str()) {
            return reveal("Новая версия подписана другим разработчиком — обновление не установлено".into());
        }
    }
    let parent = bundle.parent().ok_or_else(|| AppError::Other("Папка программы неизвестна".into()))?;
    let staged = parent.join(format!(".{}.new", bundle.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    let old = parent.join(format!(".{}.old", bundle.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    let _ = std::fs::remove_dir_all(&staged);
    let _ = std::fs::remove_dir_all(&old);
    // ditto сохраняет подпись, права и расширенные атрибуты внутри .app.
    let copied = std::process::Command::new("/usr/bin/ditto").arg(&new_app).arg(&staged).status().map(|s| s.success()).unwrap_or(false);
    if !copied {
        let _ = std::fs::remove_dir_all(&staged);
        return reveal(format!("Нет прав на запись в {}", parent.display()));
    }
    if let Err(e) = std::fs::rename(&bundle, &old) {
        let _ = std::fs::remove_dir_all(&staged);
        return reveal(format!("Не удалось заменить программу: {e}"));
    }
    if let Err(e) = std::fs::rename(&staged, &bundle) {
        let _ = std::fs::rename(&old, &bundle);
        return reveal(format!("Не удалось заменить программу: {e}"));
    }
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_dir_all(&dir);
    std::process::Command::new("/usr/bin/open").arg("-n").arg(&bundle).spawn().map_err(|e| AppError::Other(format!("Перезапуск: {e}")))?;
    Ok(InstallResult { restarting: true, manual: None })
}

/// Запуск установщика с повышением прав (ShellExecute «runas» — запрос UAC),
/// без командной строки: путь передаётся как есть, спецсимволы в нём не мешают.
#[cfg(windows)]
fn run_elevated(file: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let verb = wide(std::ffi::OsStr::new("runas"));
    let path = wide(file.as_os_str());
    let params = wide(std::ffi::OsStr::new("/P /R"));
    // SAFETY: все строки — нуль-терминированные UTF-16 и живут до конца вызова.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), path.as_ptr(), params.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    if (r as isize) <= 32 {
        return Err(AppError::Other(format!("Не удалось запустить установщик с правами администратора (код {})", r as isize)));
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_elevated(_file: &Path) -> Result<()> {
    Err(AppError::Other("Требуются права администратора".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_id_from_codesign() {
        assert_eq!(parse_team_id("Executable=/x\nTeamIdentifier=AB12CD34EF\nSealed Resources version=2"), Some("AB12CD34EF".into()));
        assert_eq!(parse_team_id("Signature=adhoc\nTeamIdentifier=not set"), None);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.3.10", "0.3.9"));
        assert!(is_newer("v1.0.0", "0.9.99"));
        assert!(is_newer("1.0.0", "0.51.1"));
        assert!(!is_newer("0.3.6", "0.3.6"));
        assert!(!is_newer("0.3.6", "0.3.6~astra1.7"));
        assert!(is_newer("0.4", "0.3.99"));
        assert!(!is_newer("0.3.5", "0.3.6"));
    }

    #[test]
    fn mac_update_archive_is_checked_before_unpacking() {
        fn archive(entries: &[(&str, Option<&str>)]) -> std::path::PathBuf {
            let path = std::env::temp_dir().join(format!("mac-upd-{}-{}.tar.gz", std::process::id(), entries.len() * 31 + entries.first().map_or(0, |e| e.0.len())));
            let gz = flate2::write::GzEncoder::new(std::fs::File::create(&path).unwrap(), flate2::Compression::fast());
            let mut b = tar::Builder::new(gz);
            for (name, link) in entries {
                let mut h = tar::Header::new_gnu();
                match link {
                    Some(t) => {
                        h.set_entry_type(tar::EntryType::Symlink);
                        h.set_size(0);
                        h.set_cksum();
                        b.append_link(&mut h, name, t).unwrap();
                    }
                    None => {
                        h.set_size(2);
                        h.set_mode(0o644);
                        h.set_cksum();
                        b.append_data(&mut h, name, &b"ok"[..]).unwrap();
                    }
                }
            }
            b.into_inner().unwrap().finish().unwrap();
            path
        }
        let good = archive(&[("RRCKI Mail.app/Contents/Info.plist", None), ("RRCKI Mail.app/Contents/MacOS/rrcki-mail", None), ("RRCKI Mail.app/Contents/Frameworks/Current", Some("A"))]);
        assert_eq!(check_app_archive(&good), Ok(()));
        let outside = archive(&[("RRCKI Mail.app/Contents/Info.plist", None), ("evil.sh", None)]);
        assert!(check_app_archive(&outside).is_err());
        let link_out = archive(&[("RRCKI Mail.app/Contents/Info.plist", None), ("RRCKI Mail.app/x", Some("../../etc"))]);
        assert!(check_app_archive(&link_out).is_err());
        let link_abs = archive(&[("RRCKI Mail.app/Contents/Info.plist", None), ("RRCKI Mail.app/y", Some("/etc/passwd"))]);
        assert!(check_app_archive(&link_abs).is_err());
        let two = archive(&[("A.app/f", None), ("B.app/f", None)]);
        assert!(check_app_archive(&two).is_err());
        for p in [good, outside, link_out, link_abs, two] {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn parses_manifest_and_rejects_bad_assets() {
        let m: Manifest = serde_json::from_str(r#"{"version":"0.3.7","notes":"- новое","assets":{
            "win":{"name":"rrcki-mail_0.3.7_x64-setup.exe","url":"https://github.com/x/y/releases/download/v0.3.7/rrcki-mail_0.3.7_x64-setup.exe","sha256":"ab","size":5},
            "deb":{"name":"../evil.deb","url":"https://x/evil.deb"},
            "rpm":{"name":"a.rpm","url":"http://x/a.rpm"}}}"#).unwrap();
        assert_eq!(m.version, "0.3.7");
        assert!(check_asset(&pick(&m, "win").unwrap()).is_ok());
        assert!(check_asset(&pick(&m, "deb").unwrap()).is_err());
        assert!(check_asset(&pick(&m, "rpm").unwrap()).is_err());
        assert!(pick(&m, "astra17").is_none());
    }

    fn test_key() -> (ed25519_dalek::SigningKey, ed25519_dalek::VerifyingKey) {
        let sk = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let vk = sk.verifying_key();
        (sk, vk)
    }

    fn sign(sk: &ed25519_dalek::SigningKey, body: &[u8]) -> String {
        use base64::Engine as _;
        use ed25519_dalek::Signer as _;
        base64::engine::general_purpose::STANDARD.encode(sk.sign(body).to_bytes())
    }

    #[test]
    fn manifest_signature_is_required_and_checked() {
        let (sk, vk) = test_key();
        let body = br#"{"version":"1.2.3","assets":{}}"#;
        let sig = sign(&sk, body);
        assert!(verify_manifest(body, &sig, &[vk]).is_ok());
        // Подменён один байт манифеста.
        assert!(verify_manifest(br#"{"version":"9.2.3","assets":{}}"#, &sig, &[vk]).is_err());
        // Подписан другим ключом.
        let other = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        assert!(verify_manifest(body, &sign(&other, body), &[vk]).is_err());
        // Пустая, мусорная, обрезанная подпись; нет доверенных ключей.
        for bad in ["", "not base64!", &sig[..20]] {
            assert!(verify_manifest(body, bad, &[vk]).is_err(), "{bad}");
        }
        assert!(verify_manifest(body, &sig, &[]).is_err());
        // Встроенный ключ корректен.
        assert!(trusted_keys().len() >= UPDATE_PUBLIC_KEYS.len());
        assert!(UPDATE_PUBLIC_KEYS.iter().all(|k| decode_key(k).is_some()));
    }

    #[test]
    fn accepts_signature_made_by_openssl_in_ci() {
        // Подпись сделана так же, как в CI: `openssl pkeyutl -sign -rawin` (ключ tests/servers/update-test-key.pem).
        let vk = decode_key("4AF+AFb4f3ka6BZU5jOqcgMUv3K0MRcK7SP/z57l4u0=").unwrap();
        let body = br#"{"version":"1.0.0","assets":{}}"#;
        assert!(verify_manifest(body, "FEvwJwJW++adoB5II/MP/SAUkvZmW7bvmRXPklJqso4JcpF+GK7COiTPb8K4L1OiDfp+xvMPHyKhcSAPqRChBg==\n", &[vk]).is_ok());
    }

    #[test]
    fn manifest_requires_sha256_for_every_file() {
        let ok = format!(r#"{{"version":"1.0.0","assets":{{"win":{{"name":"a.exe","url":"https://x/a.exe","sha256":"{}"}}}}}}"#, "a".repeat(64));
        assert!(parse_manifest(ok.as_bytes()).is_ok());
        for sha in ["", "00", &"g".repeat(64), &"a".repeat(63)] {
            let m = format!(r#"{{"version":"1.0.0","assets":{{"win":{{"name":"a.exe","url":"https://x/a.exe","sha256":"{sha}"}}}}}}"#);
            assert!(parse_manifest(m.as_bytes()).is_err(), "sha {sha:?}");
        }
        let no_sha = r#"{"version":"1.0.0","assets":{"win":{"name":"a.exe","url":"https://x/a.exe"}}}"#;
        assert!(parse_manifest(no_sha.as_bytes()).is_err());
        assert!(parse_manifest(br#"{"version":"","assets":{}}"#).is_err());
        // Откат: подписанный старый манифест не предлагается.
        assert!(!is_newer("0.9.0", "0.9.2"));
    }

    #[cfg(unix)]
    #[test]
    fn download_dir_is_private_and_new() {
        use std::os::unix::fs::PermissionsExt;
        let a = private_download_dir().unwrap();
        let b = private_download_dir().unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(a.parent().unwrap()).unwrap().permissions().mode() & 0o077, 0);
        // Файл не перезаписывается и не открывается через символьную ссылку.
        let f = a.join("x.part");
        create_new_file(&f).unwrap();
        assert!(create_new_file(&f).is_err());
        let link = a.join("l.part");
        std::os::unix::fs::symlink("/etc/passwd", &link).unwrap();
        assert!(create_new_file(&link).is_err());
        // Подмена файла после загрузки ловится сверкой перед установкой.
        std::fs::write(a.join("pkg.deb"), b"good").unwrap();
        let good = "770e607624d689265ca6c44884d0807d9b054d23c473c106c72be9de08b7376c";
        assert!(verify_file(&a.join("pkg.deb"), good).is_ok());
        std::fs::write(a.join("pkg.deb"), b"MALICIOUS").unwrap();
        assert!(verify_file(&a.join("pkg.deb"), good).is_err());
        assert!(verify_file(&a.join("pkg.deb"), "").is_err());
        std::fs::remove_dir_all(&a).unwrap();
        std::fs::remove_dir_all(&b).unwrap();
    }

    #[test]
    fn detects_deb_after_package_rename() {
        // Старые установки: rrcki-mail.list, новые: atom-workspace.list — оба варианта deb.
        let dir = std::env::temp_dir().join(format!("rrcki-detect-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!deb_installed_in(&dir));
        std::fs::write(dir.join("rrcki-mail.list"), "").unwrap();
        assert!(deb_installed_in(&dir));
        std::fs::remove_file(dir.join("rrcki-mail.list")).unwrap();
        std::fs::write(dir.join("atom-workspace.list"), "").unwrap();
        assert!(deb_installed_in(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_admin_config() {
        let dir = std::env::temp_dir().join(format!("rrcki-upd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("update.json"), r#"{"url":"https://mirror.local/latest.json","disabled":true}"#).unwrap();
        let c = load_config(Some(&dir));
        assert_eq!(c.url.as_deref(), Some("https://mirror.local/latest.json"));
        assert!(c.disabled);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
