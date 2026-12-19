//! Команды приложения (вызываются из интерфейса через `invoke`). Код общий для
//! обычной сборки (Tauri 2) и сборки для старых систем (Tauri 1, Astra 1.7):
//! всё, что отличается между версиями Tauri, — в модуле `host`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use serde::Serialize;
use tauri::{AppHandle, State};
use tokio::sync::Mutex;
use crate::error::{AppError, Result};
use crate::host;
use crate::{dav, imap, nextcloud, settings, smtp, sogo, store, totp, updater};
use crate::imap::{Connection, Credentials, FlagKind, Folder, MessageDetail, MessagePage};
use crate::settings::Settings;
use crate::offline::{self, Op, Target};

const OP_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct AppState {
    /// Активная учётная запись: всё, что принадлежит её сеансу (соединения,
    /// хранилище, Nextcloud, SOGo…). Команда берёт ссылку на контекст в момент
    /// запуска и работает только с ним: переключение на другую учётную запись
    /// посреди операции не переносит её в чужой ящик.
    active: Mutex<Option<Arc<AccountCtx>>>,
    next_pick: AtomicU64,
    /// Найденное обновление и ход его скачивания.
    update: Mutex<Option<(updater::UpdateInfo, updater::ManifestAsset)>>,
    update_progress: updater::Progress,
    /// Вход, ожидающий кода TOTP (программа заблокирована): почта не подключена.
    pending: Mutex<Option<Pending>>,
    /// Поколение сеанса: каждая новая операция входа/выхода делает старые незавершённые
    /// операции недействительными. Результат устаревшей операции не применяется.
    generation: Generation,
    /// Новый секрет TOTP, пока пользователь не подтвердил его кодом.
    totp_setup: Mutex<Option<(String, String)>>,
    /// Перебор при настройке (до сохранения секрета).
    totp_throttle: Mutex<totp::Throttle>,
    /// Проверки кода выполняются по одной.
    totp_gate: Mutex<()>,
    /// Письма в «окне отмены» (каждое — со своим контекстом учётной записи).
    pub outbox: Outbox,
    /// Номер сессии: фоновые задачи прошлой сессии (до выхода/блокировки) завершаются.
    session: AtomicU64,
    /// Значок в трее создан.
    tray: std::sync::atomic::AtomicBool,
    /// Закрытие окна сворачивает в трей.
    close_to_tray: std::sync::atomic::AtomicBool,
    /// Импорт, резервные копии: фоновые задачи с ходом выполнения.
    jobs: crate::transfer::Jobs,
    /// Выбранные источники импорта: id → файлы (пути не уходят во frontend).
    import_sources: Mutex<HashMap<String, crate::transfer::Source>>,
    /// Пароли учётных записей, добавленных без «Запомнить» (только в памяти процесса).
    session_passwords: Mutex<HashMap<String, String>>,
    /// Соединения с другими (неактивными) учётными записями: непрочитанные, общие «Входящие».
    others: Mutex<HashMap<String, Connection>>,
    /// UIDVALIDITY и последний UID «Входящих» других учётных записей (для уведомлений).
    others_last: Mutex<HashMap<String, (Option<u32>, u32)>>,
    /// Переключение, отключение учётной записи и выход выполняются по одному.
    switching: Mutex<()>,
    /// Блокировка приложения не должна ждать сетевой проверки другого почтового профиля.
    site_windows: Mutex<()>,
}

/// Откуда взялся файл в реестре вложений.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickOrigin {
    /// Выбран пользователем на его диске — оригинал, удалять нельзя никогда.
    UserFile,
    /// Вложение из письма (в том числе из пересылаемого) — копия программы.
    MailAttachment,
    /// Копия, созданная программой из буфера обмена или вставки.
    AppCopy,
}

/// Управляемый ресурс вложения: явно фиксирует владельца, происхождение и то, что
/// программе разрешено удалить после отправки. Пользовательские оригиналы не удаляются.
#[derive(Debug, Clone)]
pub(crate) struct PickedResource {
    pub(crate) path: PathBuf,
    /// Учётная запись, к которой относится файл (реестр и так на сеанс, но фиксируем явно).
    pub(crate) owner_account: String,
    pub(crate) origin: PickOrigin,
    /// Копия, созданная программой (в приватном каталоге). Для оригинала — None.
    pub(crate) owned_copy: Option<PathBuf>,
}

impl PickedResource {
    /// Файл, выбранный пользователем: удаление запрещено.
    pub(crate) fn user(owner: &str, path: PathBuf) -> Self {
        Self { path, owner_account: owner.to_string(), origin: PickOrigin::UserFile, owned_copy: None }
    }

    /// Копия вложения из письма (пересылка): удаляем только её, не каталог пользователя.
    pub(crate) fn mailed(owner: &str, path: PathBuf) -> Self {
        Self { path: path.clone(), owner_account: owner.to_string(), origin: PickOrigin::MailAttachment, owned_copy: Some(path) }
    }

    /// Копия, созданная программой (буфер обмена, вставка).
    pub(crate) fn copy(owner: &str, path: PathBuf) -> Self {
        Self { path: path.clone(), owner_account: owner.to_string(), origin: PickOrigin::AppCopy, owned_copy: Some(path) }
    }
}

/// Идентификатор для обнаружения устаревших команд. Не является секретом.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MailScope {
    pub key: String,
    pub session: String,
}

/// Всё, что принадлежит сеансу одной учётной записи. Создаётся при входе
/// (переключении), закрывается при выходе, блокировке и переключении; операции,
/// начатые в этом сеансе, держат на него ссылку и не видят другую учётную запись.
pub struct AccountCtx {
    scope: MailScope,
    /// `логин@сервер` в нижнем регистре.
    pub key: String,
    creds: Credentials,
    /// Настройки (SMTP, DAV, имя отправителя…) — меняются из окна настроек.
    profile: Mutex<Settings>,
    /// Открытое IMAP-соединение; переиспользуется между командами.
    conn: Mutex<Option<Connection>>,
    /// Отдельное соединение для опроса INBOX: обход папок и другие операции
    /// на основном соединении не должны задерживать уведомления о новых письмах.
    poll_conn: Mutex<Option<Connection>>,
    /// Два окна не должны запускать два конкурирующих обхода IMAP.
    folder_refresh: Mutex<()>,
    /// Файлы для вложения: id → управляемый ресурс. Пути не передаются во frontend
    /// и не принимаются от него.
    picked: Mutex<HashMap<String, PickedResource>>,
    /// Найденные календари и адресные книги (автообнаружение один раз за сессию).
    calendars: Mutex<Option<Vec<dav::Collection>>>,
    books: Mutex<Option<Vec<dav::Collection>>>,
    /// Подключение к Nextcloud: учётные данные и ID пользователя.
    talk_live: talk_live::Live,
    nc: Mutex<Option<(nextcloud::NcCreds, String)>>,
    /// Незавершённый вход через браузер (Login Flow v2).
    nc_flow: Mutex<Option<(url::Url, nextcloud::LoginFlow)>>,
    /// Сессия веб-API SOGo для поиска адресатов (или текст ошибки входа,
    /// чтобы не повторять неудачный вход на каждое нажатие клавиши).
    sogo: Mutex<Option<std::result::Result<sogo::SogoSession, String>>>,
    /// Локальное хранилище писем и индекс поиска.
    store: Mutex<Option<Arc<store::Store>>>,
    /// Почему хранилище не открылось (показывается в настройках).
    store_error: Mutex<Option<String>>,
    closed: std::sync::atomic::AtomicBool,
    /// Есть связь с почтовым сервером. Без неё команды не пытаются подключиться
    /// (переподключается планировщик) — сразу работают с письмами на компьютере.
    online: std::sync::atomic::AtomicBool,
    /// С какого момента нет связи и почему.
    offline_info: std::sync::Mutex<Option<(String, String)>>,
    /// Сериализация доступа к очереди и последняя ошибка записи.
    queue_error: Mutex<Option<String>>,
    /// Очередь выполняется на сервере (одна попытка за раз).
    replaying: Mutex<()>,
    replay_active: std::sync::atomic::AtomicBool,
}

impl AccountCtx {
    /// Обновляет профиль в памяти после изменения настроек (например, адресов отправителя).
    pub(crate) async fn set_profile(&self, p: Settings) {
        *self.profile.lock().await = p;
    }
    fn new(creds: Credentials, profile: Settings, session: u64) -> Self {
        let key = account_key(&creds.username, &creds.host);
        AccountCtx {
            scope: MailScope { key: key.clone(), session: session.to_string() },
            key,
            talk_live: Default::default(),
            nc: Mutex::new(load_nc(&profile)),
            creds,
            profile: Mutex::new(profile),
            conn: Mutex::new(None),
            poll_conn: Mutex::new(None),
            folder_refresh: Mutex::new(()),
            picked: Mutex::default(),
            calendars: Mutex::new(None),
            books: Mutex::new(None),
            nc_flow: Mutex::new(None),
            sogo: Mutex::new(None),
            store: Mutex::new(None),
            store_error: Mutex::new(None),
            closed: std::sync::atomic::AtomicBool::new(false),
            online: std::sync::atomic::AtomicBool::new(true),
            offline_info: std::sync::Mutex::new(None),
            queue_error: Mutex::new(None),
            replaying: Mutex::new(()),
            replay_active: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn online(&self) -> bool {
        self.online.load(Ordering::SeqCst)
    }

    /// Связи нет: дальше команды работают без сервера, пока планировщик не подключится.
    fn went_offline(&self, e: &AppError) {
        if self.online.swap(false, Ordering::SeqCst) {
            log::warn!("mail server unreachable, working offline: {e}");
        }
        let mut info = self.offline_info.lock().unwrap_or_else(|p| p.into_inner());
        let since = info.as_ref().map(|(s, _)| s.clone()).unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
        *info = Some((since, e.to_string()));
    }

    fn came_online(&self) {
        if !self.online.swap(true, Ordering::SeqCst) {
            log::info!("mail server reachable again");
        }
        *self.offline_info.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    async fn profile(&self) -> Settings {
        self.profile.lock().await.clone()
    }

    /// Сеанс закрыт (выход, блокировка, переключение).
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Закрыть сеанс: хранилище, соединения IMAP и SOGo, Nextcloud, календари,
    /// выбранные файлы. Операции, ещё держащие контекст, могут завершиться
    /// (например, копия отправленного письма) — только в ящике этой учётной записи.
    async fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if let Some(st) = self.store.lock().await.take() {
            let _ = tokio::task::spawn_blocking(move || st.close()).await;
        }
        *self.nc.lock().await = None;
        self.talk_live.clear().await;
        *self.nc_flow.lock().await = None;
        *self.calendars.lock().await = None;
        *self.books.lock().await = None;
        self.picked.lock().await.clear();
        if let Some(Ok(session)) = self.sogo.lock().await.take() {
            session.logout().await;
        }
        if let Some(conn) = self.conn.lock().await.take() {
            conn.logout().await;
        }
        if let Some(conn) = self.poll_conn.lock().await.take() {
            conn.logout().await;
        }
    }
}

fn check_scope(actual: &MailScope, expected: &MailScope, closed: bool) -> Result<()> {
    if closed || actual != expected {
        return Err(AppError::Other("Сеанс изменился. Обновите список писем и повторите выбор.".into()));
    }
    Ok(())
}

impl AppState {
    /// Контекст активной учётной записи.
    async fn ctx(&self) -> Result<Arc<AccountCtx>> {
        self.active.lock().await.clone().ok_or(AppError::NotLoggedIn)
    }

    // Сравниваем с тем же Arc, на котором выполнятся операция и запись очереди.
    async fn mail_ctx(&self, expected: &MailScope) -> Result<Arc<AccountCtx>> {
        let ctx = self.ctx().await?;
        check_scope(&ctx.scope, expected, ctx.is_closed())?;
        Ok(ctx)
    }

    async fn ctx_opt(&self) -> Option<Arc<AccountCtx>> {
        self.active.lock().await.clone()
    }

    /// Стартует новую операцию входа; возвращает её поколение.
    fn begin_operation(&self) -> u64 {
        self.generation.next()
    }

    /// Актуальна ли операция с этим поколением (не было выхода/переключения).
    fn is_current(&self, gen: u64) -> bool {
        self.generation.is_current(gen)
    }

    /// Кладёт вход, ожидающий TOTP. Предыдущий становится недействительным.
    async fn set_pending(&self, creds: Credentials, profile: Settings, remember: Option<bool>) -> u64 {
        let gen = self.begin_operation();
        *self.pending.lock().await = Some(Pending { creds, profile, remember, gen });
        gen
    }

    /// Забирает вход, только если он всё ещё из ожидаемого поколения.
    async fn take_pending_if(&self, gen: u64) -> Option<Pending> {
        let mut p = self.pending.lock().await;
        if p.as_ref().is_some_and(|x| x.gen == gen) { p.take() } else { None }
    }

    /// Возвращает ожидающий вход после неудачной попытки (без смены поколения).
    async fn restore_pending(&self, p: Pending) {
        *self.pending.lock().await = Some(p);
    }

    /// Отменяет ожидающий вход (выход, блокировка, переключение).
    async fn clear_pending(&self) {
        *self.pending.lock().await = None;
    }

    /// Закрытие главного окна не завершает программу (она в трее).
    pub fn keeps_running(&self) -> bool {
        self.tray.load(Ordering::SeqCst) && self.close_to_tray.load(Ordering::SeqCst)
    }
}

/// Сессия, которая начнётся после верного кода TOTP.
struct Pending {
    creds: Credentials,
    profile: Settings,
    /// Ручной вход: сохранить пароль (Some(true)), забыть (Some(false)); блокировка — None.
    remember: Option<bool>,
    /// Поколение, в котором создан этот вход: применяется, только пока оно актуально.
    gen: u64,
}

/// Счётчик поколений сеанса. Переходы входа/выхода нумеруются; операция применяет
/// результат, только если её поколение всё ещё текущее.
#[derive(Default)]
pub(crate) struct Generation(AtomicU64);

impl Generation {
    /// Начинает новую операцию: всё, что начато раньше, становится устаревшим.
    pub(crate) fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub(crate) fn is_current(&self, gen: u64) -> bool {
        self.0.load(Ordering::SeqCst) == gen
    }
}

fn account_key(username: &str, host: &str) -> String {
    format!("{}@{}", username.to_lowercase(), host.to_lowercase())
}

/// Выполняет операцию на соединении активной учётной записи (контекст берётся в
/// момент вызова). Если соединение оборвалось (сервер закрыл его по таймауту
/// простоя и т.п.) — переподключается и повторяет операцию один раз.
macro_rules! with_conn {
    ($state:expr, $c:ident => $body:expr) => {{
        let __ctx = $state.ctx().await?;
        with_ctx!(__ctx, $c => $body)
    }};
    // Неидемпотентная операция (APPEND в «Отправленные»): после таймаута не повторять —
    // сервер мог уже сохранить письмо, повтор дал бы копию.
    (once $state:expr, $c:ident => $body:expr) => {{
        let __ctx = $state.ctx().await?;
        with_ctx!(once __ctx, $c => $body)
    }};
}

/// То же на соединении заданного контекста учётной записи.
macro_rules! with_ctx {
    ($ctx:expr, $c:ident => $body:expr) => {
        with_ctx!(@run $ctx, conn, true, $c, $body, false, false)
    };
    (once $ctx:expr, $c:ident => $body:expr) => {
        with_ctx!(@run $ctx, conn, true, $c, $body, true, false)
    };
    // Для операций очереди потеря соединения тоже может означать потерю ответа.
    (single $ctx:expr, $c:ident => $body:expr) => {
        with_ctx!(@run $ctx, conn, true, $c, $body, true, true)
    };
    (@run $ctx:expr, $field:ident, $mark_offline:expr, $c:ident, $body:expr, $no_timeout_retry:expr, $single:expr) => {{
        let mut guard = $ctx.$field.lock().await;
        let mut attempt = 0;
        loop {
            if guard.is_none() {
                // Без связи не ждём таймаута на каждом действии — переподключается планировщик.
                if !$ctx.online() {
                    break Err(AppError::ConnectionLost);
                }
                match imap::connect(&$ctx.creds).await {
                    Ok(c) => *guard = Some(c),
                    Err(e) => {
                        if $mark_offline && e.is_offline() {
                            $ctx.went_offline(&e);
                        }
                        break Err(e);
                    }
                }
            }
            let $c = guard.as_mut().expect("connection present");
            let result = match tokio::time::timeout(OP_TIMEOUT, $body).await {
                Ok(r) => r,
                Err(_) => Err(AppError::Timeout),
            };
            let result = guard.as_mut().expect("connection present").move_phase.finish(result);
            match result {
                Err(e @ AppError::MoveUncertain(_)) => {
                    // После таймаута сокет может содержать запоздалый ответ.
                    *guard = None;
                    break Err(e);
                }
                Err(e) if e.is_connection() => {
                    *guard = None;
                    if attempt == 0 && !$single && !($no_timeout_retry && matches!(e, AppError::Timeout)) {
                        attempt += 1;
                        log::warn!("IMAP connection lost, reconnecting: {e}");
                        continue;
                    }
                    break Err(e);
                }
                other => break other,
            }
        }
    }};
}

/// Опрос INBOX идёт по отдельному соединению: медленный обход папок, правила
/// и другие операции основного соединения не должны его задерживать. Его обрыв
/// не переводит весь ящик в офлайн — следующий опрос переподключится.
macro_rules! with_poll_conn {
    ($state:expr, $c:ident => $body:expr) => {{
        let __ctx = $state.ctx().await?;
        with_ctx!(@run __ctx, poll_conn, false, $c, $body, true, false)
    }};
}

/// Начать сеанс учётной записи: прежний контекст закрывается, создаётся новый.
/// `allow_offline`: пароль уже проверен раньше (сохранён, блокировка) — если
/// сервер недоступен, а письма есть на компьютере, сеанс открывается без сети.
/// Возвращает доступность сети и идентификатор именно созданного сеанса.
async fn start_session(app: &AppHandle, state: &AppState, creds: Credentials, profile: Settings, allow_offline: bool) -> Result<(bool, MailScope)> {
    let conn = match imap::connect(&creds).await {
        Ok(c) => Some(c),
        Err(e) if allow_offline && e.is_offline() && offline_possible(app, &account_key(&creds.username, &creds.host)) => {
            log::warn!("mail server unreachable at start, opening offline: {e}");
            None
        }
        Err(e) => return Err(e),
    };
    let session = state.session.fetch_add(1, Ordering::SeqCst);
    let ctx = Arc::new(AccountCtx::new(creds, profile, session));
    let scope = ctx.scope.clone();
    let online = conn.is_some();
    match conn {
        Some(c) => *ctx.conn.lock().await = Some(c),
        None => ctx.went_offline(&AppError::Unreachable(ctx.creds.host.clone(), "нет связи".into())),
    }
    open_store(app, &ctx).await;
    if let Some(old) = state.active.lock().await.replace(ctx.clone()) {
        old.close().await;
    }
    tauri::async_runtime::spawn(run_scheduler(app.clone(), ctx));
    Ok((online, scope))
}

/// Можно ли открыть сеанс без сети: хранить почту на компьютере разрешено, и
/// хранилище учётной записи уже есть (список папок сохранён).
fn offline_possible(app: &AppHandle, key: &str) -> bool {
    crate::policy::load().local_store() && host::data_dir(app).is_ok_and(|root| store::account_dir(&root, key).join("folders.bin").exists())
}

/// Закрыть сеанс активной учётной записи (контекст убирается из состояния).
async fn end_session(state: &AppState) {
    // Всё, что начато до этого момента (вход, разблокировка), больше не применяется.
    state.begin_operation();
    state.clear_pending().await;
    state.session.fetch_add(1, Ordering::SeqCst);
    state.jobs.cancel_all();
    state.import_sources.lock().await.clear();
    let old = state.active.lock().await.take();
    if let Some(old) = old {
        old.close().await;
    }
}

fn load_nc(p: &Settings) -> Option<(nextcloud::NcCreds, String)> {
    if p.nextcloud_login.is_empty() {
        return None;
    }
    let base = nextcloud::normalize_base(&p.nextcloud_url).ok()?;
    let password = settings::nc_load_password(base.as_str(), &p.nextcloud_login)?;
    let uid = if p.nextcloud_uid.is_empty() { p.nextcloud_login.clone() } else { p.nextcloud_uid.clone() };
    Some((nextcloud::NcCreds { base, login: p.nextcloud_login.clone(), app_password: password }, uid))
}

fn account_of(s: &Settings, scope: Option<MailScope>) -> Account {
    Account {
        scope,
        username: s.username.clone(),
        host: s.host.clone(),
        port: s.port,
        locked: false,
        offline: false,
        email: s.email(),
        exchange: s.is_exchange(),
    }
}

/// Учётная запись Exchange: календарь и контакты — через EWS на её соединении.
fn exchange(ctx: &AccountCtx) -> bool {
    ctx.creds.ews.is_some()
}

fn ews_of(c: &mut Connection) -> Result<&mut crate::ews::EwsSession> {
    c.ews().ok_or_else(|| AppError::Other("Не учётная запись Exchange".into()))
}

async fn current_account(state: &AppState) -> Result<String> {
    if let Some(c) = state.ctx_opt().await {
        return Ok(c.key.clone());
    }
    if let Some(p) = state.pending.lock().await.as_ref() {
        return Ok(account_key(&p.creds.username, &p.creds.host));
    }
    Err(AppError::NotLoggedIn)
}

async fn nc_status_of(ctx: &AccountCtx) -> NcStatus {
    let profile = ctx.profile().await;
    let nc = ctx.nc.lock().await.clone();
    NcStatus {
        url: if profile.nextcloud_url.is_empty() { settings::DEFAULT_NEXTCLOUD_URL.into() } else { profile.nextcloud_url.clone() },
        connected: nc.is_some(),
        chat_id: nc.as_ref().map(|(c, uid)| talk_local::identity(c, uid)).unwrap_or_default(),
        login: nc.as_ref().map(|(c, _)| c.login.clone()).unwrap_or_default(),
        uid: nc.map(|(_, u)| u).unwrap_or_default(),
    }
}

async fn nc(ctx: &AccountCtx) -> Result<nextcloud::Nc> {
    let (creds, uid) = ctx
        .nc
        .lock()
        .await
        .clone()
        .ok_or_else(|| AppError::Other("Nextcloud не подключён — подключите его в Настройках".into()))?;
    nextcloud::Nc::new(creds, &uid)
}

// Команды по областям; здесь — общее: состояние, контекст учётной записи, сеанс, макросы.
pub(crate) mod ui;
pub(crate) mod session;
pub(crate) mod offline_mode;
pub(crate) mod mail;
pub(crate) mod compose;
pub(crate) mod mail_rules;
pub(crate) mod counterparties;
pub(crate) mod calendar;
pub(crate) mod cloud;
pub(crate) mod talk;
pub(crate) mod talk_local;
mod talk_push;
mod talk_live;
mod talk_forward;
pub(crate) mod deck;
pub(crate) mod files;
pub(crate) mod system;

// Всё из модулей видно как crate::commands::… (общие помощники, типы, команды).
#[allow(unused_imports)]
pub(crate) use self::{ui::*, session::*, offline_mode::*, mail::*, compose::*, mail_rules::*, counterparties::*, calendar::*, cloud::*, talk::*, deck::*, files::*, system::*};

/// Обработчик `invoke` — один на обе сборки; список команд — `src-tauri/commands.list`
/// (build.rs собирает из него `$OUT_DIR/app_commands.rs` и проверяет, что он совпадает с
/// функциями `#[tauri::command]`).
macro_rules! app_commands {
    () => {
        include!(concat!(env!("OUT_DIR"), "/app_commands.rs"))
    };
}

pub(crate) use app_commands;

#[cfg(test)]
mod generation_tests {
    use super::Generation;

    #[test]
    fn new_operation_invalidates_previous_generation() {
        let g = Generation::default();
        let first = g.next();
        assert!(g.is_current(first));
        let second = g.next();
        assert!(!g.is_current(first), "старая операция не должна применяться");
        assert!(g.is_current(second));
    }

    #[test]
    fn stale_generation_is_never_current() {
        let g = Generation::default();
        let gen = g.next();
        g.next();
        g.next();
        assert!(!g.is_current(gen));
        assert!(!g.is_current(0), "нулевое поколение не выдаётся");
    }
}
