//! Всё, что зависит от версии Tauri: системные диалоги, открытие ссылок в
//! браузере, каталог настроек. Это реализация для Tauri 2; у сборки для старых
//! систем (Tauri 1) — своя, в `legacy/src/host.rs`, с теми же функциями.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, Result};

/// Сборка определяется во время работы (Windows / deb / rpm / AppImage).
pub const VARIANT: Option<&str> = None;

pub fn config_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_config_dir()
        .map_err(|e| AppError::Other(format!("Каталог настроек недоступен: {e}")))
}

/// Каталог данных программы (локальное хранилище писем) — не перемещаемый профиль.
pub fn data_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_local_data_dir()
        .map_err(|e| AppError::Other(format!("Каталог данных недоступен: {e}")))
}

/// Проверка орфографии в полях ввода (WebKitGTK: словари hunspell через enchant;
/// в Windows WebView2 проверка включена по умолчанию).
pub fn enable_spellcheck(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.with_webview(|wv| {
            use webkit2gtk::{WebContextExt, WebViewExt};
            if let Some(ctx) = wv.inner().context() {
                ctx.set_spell_checking_enabled(true);
                ctx.set_spell_checking_languages(&["ru_RU", "en_US"]);
            }
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

// ---------------------------------------------------------------- трей и значок

const TRAY_ID: &str = "main";

/// В Linux значок в трее работает через libayatana-appindicator (или libappindicator),
/// которая подгружается при создании значка; без неё создание завершило бы программу.
#[cfg(target_os = "linux")]
fn tray_library_present() -> bool {
    ["libayatana-appindicator3.so.1", "libappindicator3.so.1"].iter().any(|name| {
        let c = std::ffi::CString::new(*name).expect("no NUL");
        // SAFETY: dlopen с корректной строкой; дескриптор сразу закрывается.
        unsafe {
            let h = libc::dlopen(c.as_ptr(), libc::RTLD_LAZY);
            if h.is_null() {
                false
            } else {
                libc::dlclose(h);
                true
            }
        }
    })
}

fn icon_with_badge(count: u32) -> Option<tauri::image::Image<'static>> {
    let base = tauri::image::Image::from_bytes(include_bytes!("../icons/32x32.png")).ok()?;
    let (w, h) = (base.width(), base.height());
    let mut rgba = base.rgba().to_vec();
    if count > 0 && w == h {
        crate::desktop::draw_badge(&mut rgba, w, count, false);
    }
    Some(tauri::image::Image::new_owned(rgba, w, h))
}

// Пока в окне две страницы, get_webview_window("main") возвращает None.
#[cfg(windows)]
fn main_handle(app: &AppHandle) -> Option<tauri::Window> { app.get_window("main") }
#[cfg(not(windows))]
fn main_handle(app: &AppHandle) -> Option<tauri::WebviewWindow> { app.get_webview_window("main") }

pub fn hide_main(app: &AppHandle) {
    if let Some(w) = main_handle(app) {
        let _ = w.hide();
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = main_handle(app) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Значок в трее: щелчок — открыть окно, меню — «Открыть» и «Выход».
/// Возвращает false, если трей недоступен (тогда окно закрывается как обычно).
pub fn setup_tray(app: &AppHandle) -> bool {
    #[cfg(target_os = "linux")]
    if !tray_library_present() {
        log::info!("tray: appindicator library not found, tray disabled");
        return false;
    }
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let build = || -> tauri::Result<()> {
        let open = MenuItem::with_id(app, "open", "Открыть Atom Workspace", true, None::<&str>)?;
        let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
        let menu = Menu::with_items(app, &[&open, &PredefinedMenuItem::separator(app)?, &quit])?;
        let mut b = TrayIconBuilder::with_id(TRAY_ID)
            .tooltip("Atom Workspace")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "open" => show_main(app),
                "quit" => app.exit(0),
                _ => {}
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_main(tray.app_handle());
                }
            });
        if let Some(icon) = icon_with_badge(0) {
            b = b.icon(icon);
        }
        b.build(app)?;
        Ok(())
    };
    match build() {
        Ok(()) => true,
        Err(e) => {
            log::warn!("tray unavailable: {e}");
            false
        }
    }
}

/// Число непрочитанных: значок в трее, подсказка, значок на панели задач.
pub fn set_unread(app: &AppHandle, count: u32) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let tip = if count > 0 { format!("Atom Workspace — непрочитанных: {count}") } else { "Atom Workspace".to_string() };
        let _ = tray.set_tooltip(Some(tip));
        if let Some(icon) = icon_with_badge(count) {
            let _ = tray.set_icon(Some(icon));
        }
    }
    if let Some(w) = main_handle(app) {
        #[cfg(windows)]
        {
            let overlay = (count > 0).then(|| {
                let mut rgba = vec![0u8; 16 * 16 * 4];
                crate::desktop::draw_badge(&mut rgba, 16, count, true);
                tauri::image::Image::new_owned(rgba, 16, 16)
            });
            let _ = w.set_overlay_icon(overlay);
        }
        #[cfg(not(windows))]
        let _ = w.set_badge_count((count > 0).then_some(i64::from(count)));
    }
}

/// Выбор файлов (несколько). `None` — пользователь отменил.
pub async fn pick_files(app: &AppHandle) -> Option<Vec<PathBuf>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_files(move |paths| {
        let _ = tx.send(paths);
    });
    let paths = rx.await.ok().flatten()?;
    Some(paths.into_iter().filter_map(|p| p.into_path().ok()).collect())
}

/// Выбор папки. `None` — пользователь отменил.
pub async fn pick_folder(app: &AppHandle) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = tx.send(path);
    });
    rx.await.ok().flatten()?.into_path().ok()
}

/// Куда сохранить файл. `None` — пользователь отменил.
pub async fn save_file(app: &AppHandle, name: &str) -> Option<PathBuf> {
    // Автотесты: «выбранная» папка без системного диалога. В релизной сборке — никогда.
    if cfg!(debug_assertions) {
        if let Some(dir) = std::env::var_os("RRCKI_E2E_SAVE_DIR") {
            return Some(PathBuf::from(dir).join(name));
        }
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_file_name(name).save_file(move |path| {
        let _ = tx.send(path);
    });
    rx.await.ok().flatten()?.into_path().ok()
}

/// Разрешённые схемы внешних ссылок. Всё остальное (`file:`, `javascript:`,
/// `data:`, пользовательские схемы) программа не открывает: ссылка приходит
/// из письма или чата, то есть из недоверенного источника.
fn allowed_url_scheme(url: &str) -> bool {
    url::Url::parse(url)
        .map(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"))
        .unwrap_or(false)
}

pub fn open_url(app: &AppHandle, url: &str) -> Result<()> {
    if !allowed_url_scheme(url) {
        return Err(AppError::Other("Ссылки такой схемы программа не открывает".into()));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| AppError::Other(format!("Не удалось открыть браузер: {e}")))
}


/// Файл — в программе по умолчанию (Word, Excel, LibreOffice, просмотрщик PDF…).
/// Масштаб содержимого окна (как Ctrl+колесо в браузере). `false` — движок не умеет.
pub fn set_zoom(app: &AppHandle, label: &str, factor: f64) -> bool {
    #[cfg(windows)]
    let page = app.get_webview(label);
    #[cfg(not(windows))]
    let page = app.get_webview_window(label);
    page.is_some_and(|w| w.set_zoom(factor).is_ok())
}

pub fn open_file(app: &AppHandle, path: &std::path::Path) -> Result<()> {
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::Other(format!("Не удалось открыть файл: {e}")))
}

/// Главное окно — из настроек `tauri.conf.json` (там `create: false`), но с теми же
/// ограничениями переходов, что у окон писем.
pub fn create_main_window(app: &AppHandle) -> Result<()> {
    let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or_else(|| AppError::Other("Нет настроек главного окна".into()))?;
    tauri::WebviewWindowBuilder::from_config(app, &config)
        .map_err(|e| AppError::Other(e.to_string()))?
        .on_navigation(guard_navigation)
        .on_new_window(|u, _| deny_new_window(&u))
        .build()
        .map_err(|e| AppError::Other(format!("Не удалось открыть окно: {e}")))?;
    Ok(())
}

/// Окно программы не уходит на чужие страницы (у него нет адресной строки — удобная сцена
/// для поддельной формы входа). Ссылки открываются только обработчиками интерфейса — с
/// проверкой домена, — поэтому здесь переход просто не выполняется.
fn guard_navigation(u: &url::Url) -> bool {
    let ok = crate::commands::app_url_allowed(u);
    if !ok {
        log::warn!("navigation blocked: {}", u.scheme());
    }
    ok
}

fn deny_new_window<R: tauri::Runtime>(u: &url::Url) -> tauri::webview::NewWindowResponse<R> {
    log::warn!("new window blocked: {}", u.scheme());
    tauri::webview::NewWindowResponse::Deny
}

/// Отдельное окно приложения (тот же интерфейс); `init` выполняется до загрузки страницы.
pub fn open_window(app: &AppHandle, label: &str, title: &str, init: &str) -> Result<()> {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App("index.html".into()))
        .title(title)
        .inner_size(920.0, 820.0)
        .min_inner_size(480.0, 400.0)
        .initialization_script(init)
        .disable_drag_drop_handler()
        .on_navigation(guard_navigation)
        .on_new_window(|u, _| deny_new_window(&u))
        .build()
        .map_err(|e| AppError::Other(format!("Не удалось открыть окно: {e}")))?;
    Ok(())
}

/// Начать перетаскивание файлов из окна `label` в папку компьютера (в главном потоке).
pub fn start_drag_out(app: &AppHandle, label: &str, paths: Vec<PathBuf>) -> Result<()> {
    let w = app.get_webview_window(label).ok_or_else(|| AppError::Other("Окно не найдено".into()))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let win = w.clone();
    app.run_on_main_thread(move || {
        #[cfg(target_os = "linux")]
        let ok = win.gtk_window().map(|g| crate::dragout::start_gtk(&g, paths)).unwrap_or(false);
        #[cfg(not(target_os = "linux"))]
        let ok = drag::start_drag(&win, drag::DragItem::Files(paths), drag::Image::Raw(include_bytes!("../icons/32x32.png").to_vec()), |_, _| {}, drag::Options::default()).is_ok();
        let _ = tx.send(ok);
    })
    .map_err(|e| AppError::Other(e.to_string()))?;
    match rx.recv_timeout(std::time::Duration::from_secs(120)) {
        Ok(true) => Ok(()),
        _ => Err(AppError::Other("Не удалось начать перетаскивание — сохраните вложение кнопкой «Сохранить»".into())),
    }
}

/// Закрывает окна писем (при выходе из учётной записи).
/// Все окна, кроме главного: письма, редактор документов, звонки — в них данные и сеанс
/// учётной записи. Закрываются при выходе, переключении, блокировке и отключении Nextcloud.
pub fn close_account_windows(app: &AppHandle) {
    #[cfg(windows)]
    crate::site_panel::close_all(app);
    for (label, w) in app.webview_windows() {
        if label != "main" {
            let _ = w.destroy();
        }
    }
}

/// E2E: в отладочной сборке уведомления можно писать в файл (в Xvfb нет службы уведомлений).
fn notify_test_log(title: &str, body: &str) -> bool {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("RRCKI_E2E_NOTIFY_LOG") {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{title}\t{body}");
        }
        return true;
    }
    let _ = (title, body);
    false
}

/// Всплывающее уведомление ОС (Windows — центр уведомлений, Linux — служба уведомлений рабочего стола).
pub fn notify(app: &AppHandle, title: &str, body: &str) -> Result<()> {
    // Политика администратора: что из письма можно показывать в уведомлении ОС.
    let (title, body) = crate::policy::load().redact_notification(title, body);
    let (title, body) = (title.as_str(), body.as_str());
    if notify_test_log(title, body) {
        return Ok(());
    }
    use tauri_plugin_notification::NotificationExt;
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|e| AppError::Other(format!("Уведомление не показано: {e}")))
}

/// Аргументы WebView2 для всех страниц в профиле учётной записи (`web/<хэш>`).
///
/// WRY задаёт язык окружения WebView2 из языка интерфейса Windows
/// (`GetUserDefaultUILanguage` с разрешёнными нейтральными именами). Если язык
/// интерфейса задан как нейтральный `ru`, WebView2 отправляет `Accept-Language: ru`,
/// и сервер 1С выбирает локаль `/DOC/ru/` вместо `/DOC/ru_RU/` — веб-клиент
/// зависает после входа. Явный `accept-lang` повторяет заголовок Chrome, с которым
/// вход работает. Стандартные аргументы WRY повторены: свой список их заменяет.
pub(crate) const ACCOUNT_WEBVIEW_ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --accept-lang=ru-RU";

/// Окно с внешней страницей (редактор документов Nextcloud). Командам программы
/// эта страница недоступна: окна `doc-*` не входят в capabilities. Переходы на
/// чужие сайты не выполняются в этом окне (у него нет адресной строки — удобная
/// сцена для поддельной формы входа): такие ссылки открываются в браузере.
pub fn open_external_window(app: &AppHandle, label: &str, title: &str, url: url::Url, profile: &std::path::Path) -> Result<()> {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let base = url.clone();
    let (nav_app, new_app) = (app.clone(), app.clone());
    let nav_base = base.clone();
    let mut builder = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::External(url))
        .title(title)
        .inner_size(1280.0, 860.0)
        .min_inner_size(640.0, 480.0)
        .incognito(cfg!(target_os = "macos"));
    // Куки и хранилище страниц Nextcloud — в своём каталоге учётной записи (удаляется при
    // выходе), а не в общем профиле программы. В macOS отдельного каталога нет — без сохранения.
    // E2E (отладочная сборка): WebKitWebDriver видит только окна основного контекста веб-движка,
    // поэтому там окно остаётся в нём (каталог учётной записи всё равно создаётся и удаляется).
    let e2e = cfg!(debug_assertions) && std::env::var_os("RRCKI_E2E_SAVE_DIR").is_some();
    if !e2e {
        builder = builder.data_directory(profile.to_path_buf());
    }
    // Один набор аргументов на весь профиль учётной записи: WebView2 не допускает
    // разные аргументы для разных окон с одним каталогом данных.
    builder = builder.additional_browser_args(ACCOUNT_WEBVIEW_ARGS);
    builder
        .on_navigation(move |u| {
            if crate::nextcloud::editor_url_allowed(&nav_base, u) {
                return true;
            }
            if matches!(u.scheme(), "http" | "https" | "mailto") {
                let _ = open_url(&nav_app, u.as_str());
            }
            false
        })
        .on_new_window(move |u, _| {
            if matches!(u.scheme(), "http" | "https" | "mailto") {
                let _ = open_url(&new_app, u.as_str());
            }
            tauri::webview::NewWindowResponse::Deny
        })
        .build()
        .map_err(|e| AppError::Other(format!("Не удалось открыть окно редактора: {e}")))?;
    Ok(())
}

/// Окно внешнего сайта (например, веб-клиента 1С). Команды программы этому
/// окну недоступны: его метка не входит в capabilities. Навигация разрешена
/// только внутри исходного origin; чужие сайты открываются в браузере.
pub fn open_site_window(
    app: &AppHandle,
    label: &str,
    title: &str,
    url: url::Url,
    profile: &std::path::Path,
    allowed_origin: url::Origin,
) -> Result<()> {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let (nav_app, new_app) = (app.clone(), app.clone());
    let allowed = allowed_origin.clone();
    let mut builder = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::External(url))
        .title(title)
        .inner_size(1280.0, 860.0)
        .min_inner_size(640.0, 480.0)
        .data_directory(profile.to_path_buf())
        .additional_browser_args(ACCOUNT_WEBVIEW_ARGS);
    builder = builder
        .on_navigation(move |u| {
            if u.origin() == allowed || u.as_str() == "about:blank" {
                return true;
            }
            if matches!(u.scheme(), "http" | "https" | "mailto" | "tel") {
                let _ = open_url(&nav_app, u.as_str());
            }
            false
        })
        .on_new_window(move |u, _| {
            if matches!(u.scheme(), "http" | "https" | "mailto" | "tel") {
                let _ = open_url(&new_app, u.as_str());
            }
            tauri::webview::NewWindowResponse::Deny
        });
    builder
        .build()
        .map_err(|e| AppError::Other(format!("Не удалось открыть окно сайта: {e}")))?;
    Ok(())
}
#[cfg(test)]
mod url_policy_tests {
    use super::allowed_url_scheme;

    #[test]
    fn account_webview_keeps_wry_defaults_and_fixes_locale() {
        for flag in [
            "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection",
            "--autoplay-policy=no-user-gesture-required",
            "--accept-lang=ru-RU",
        ] {
            assert!(super::ACCOUNT_WEBVIEW_ARGS.split(' ').any(|arg| arg == flag), "{flag}");
        }
    }

    #[test]
    fn only_safe_schemes_are_opened() {
        for ok in ["https://example.org/a", "http://example.org", "mailto:a@b.ru", "tel:+74950000000"] {
            assert!(allowed_url_scheme(ok), "{ok}");
        }
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "data:text/html,<script>1</script>", "vscode://x", "C:\\Windows\\notepad.exe", ""] {
            assert!(!allowed_url_scheme(bad), "{bad}");
        }
    }
}
