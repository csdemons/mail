//! Дочерний WebView2 в области основного окна. Вызывается из async-команды.
use crate::error::{AppError, Result};
use crate::commands::{parse_site_window_url, web_profile, AccountCtx};
use crate::site_navigation::{navigation_error, Blocked, Reason};
use tauri::{AppHandle, Emitter, EventTarget, Manager, PhysicalPosition, PhysicalSize, WebviewUrl};
use tauri::webview::{WebviewBuilder, NewWindowResponse};

const PREFIX: &str = "embedded-site-";

// Диагностический запуск. Путь строит Rust, вкладка не передаёт имя каталога.
// Обычный профиль не трогаем, даже если Runtime не поддерживает InPrivate.
fn trial_profile(account_dir: &std::path::Path) -> Result<std::path::PathBuf> {
    let failed = || AppError::Other("Не удалось создать отдельный профиль для проверки.".into());
    if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_some() {
        return Err(AppError::Other("Путь к данным WebView2 задан через переменную среды. Проверка недоступна.".into()));
    }
    let root = account_dir.parent().ok_or_else(failed)?;
    let path = root.join(format!("site-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&path).map_err(|_| failed())?;
    crate::winacl::restrict(&path);
    // cleanup_web_profiles удаляет каталог при следующем запуске, после выхода WebView2.
    if std::fs::File::create_new(path.with_extension("forget")).is_err() {
        let _ = std::fs::remove_dir(&path);
        return Err(failed());
    }
    Ok(path)
}

fn report(app: &AppHandle, id: &str, reason: Reason, url: &url::Url) {
    let event = Blocked::new(id, reason, url);
    let _ = app.emit_to(EventTarget::webview("main"), "site-panel-blocked", event);
}

fn unavailable(_: tauri::Error) -> AppError {
    AppError::Other("Не удалось показать сайт внутри программы. Откройте его в отдельном окне.".into())
}

pub(crate) fn close_all(app: &AppHandle) {
    for (name, view) in app.webviews() {
        if name.starts_with(PREFIX) {
            let _ = view.hide();
            let _ = view.close();
        }
    }
}

// История принадлежит самому WebView2, включая переходы SPA. Адреса и
// параметры запросов не пересылаются в основное окно и не пишутся на диск клиентом.
async fn history(view: &tauri::Webview, back: bool) -> Result<()> {
    let (send, receive) = tokio::sync::oneshot::channel();
    view.with_webview(move |page| {
        // SAFETY: работа с COM только в потоке WebView2. Контроллер жив до
        // выхода из замыкания, указатель BOOL действителен до завершения вызова.
        let result = unsafe {
            page.controller().CoreWebView2().and_then(|web| {
                let mut allowed = Default::default();
                if back { web.CanGoBack(&mut allowed)?; } else { web.CanGoForward(&mut allowed)?; }
                if !allowed.as_bool() { return Ok(false); }
                if back { web.GoBack()?; } else { web.GoForward()?; }
                Ok(true)
            })
        };
        let _ = send.send(result.ok());
    }).map_err(unavailable)?;
    match tokio::time::timeout(std::time::Duration::from_secs(3), receive).await {
        Ok(Ok(Some(true))) => Ok(()),
        Ok(Ok(Some(false))) => Err(AppError::Other("В этом направлении больше нет страниц.".into())),
        _ => Err(AppError::Other("Не удалось выполнить переход в этой вкладке.".into())),
    }
}

// Ни одна другая нативная страница не должна перекрывать активную вкладку.
fn hide_others(app: &AppHandle, current: &str) -> Result<()> {
    for (name, view) in app.webviews() {
        if name.starts_with(PREFIX) && name != current { view.hide().map_err(unavailable)?; }
    }
    Ok(())
}

pub(crate) async fn apply(app: &AppHandle, ctx: &AccountCtx, id: &str, action: &str, url: &str, bounds: [u32; 4]) -> Result<()> {
    let invalid = || AppError::Other("Недопустимые параметры панели сайта.".into());
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err(invalid());
    }
    let label = format!("{PREFIX}{}-{id}", crate::store::account_hash(&ctx.key));
    let child = app.get_webview(&label);
    match action {
        "close" => {
            if let Some(view) = child {
                let _ = view.hide();
                view.close().map_err(unavailable)?;
            }
            return Ok(());
        }
        "hide" => return child.map_or(Ok(()), |v| v.hide().map_err(unavailable)),
        "back" | "forward" => return history(&child.ok_or_else(invalid)?, action == "back").await,
        "reload" => return child.ok_or_else(invalid)?.reload().map_err(unavailable),
        "open" | "open-trial" | "resize" => {}
        _ => return Err(invalid()),
    }
    let win = app.get_window("main").ok_or_else(invalid)?;
    let size = win.inner_size().map_err(unavailable)?;
    let [x, y, width, height] = bounds;
    // Координаты в физических пикселях. Оставляем видимыми панель и адрес сайта.
    if x < 12 || y < 36 || x >= size.width || y >= size.height {
        return Err(invalid());
    }
    let pos = PhysicalPosition::new(x as i32, y as i32);
    let extent = PhysicalSize::new(width.min(size.width - x), height.min(size.height - y));
    if extent.width < 32 || extent.height < 32 { return Err(invalid()); }
    if action == "resize" {
        let view = child.ok_or_else(invalid)?;
        view.set_position(pos).map_err(unavailable)?;
        view.set_size(extent).map_err(unavailable)?;
        hide_others(app, &label)?;
        return view.show().map_err(unavailable);
    }

    // 20 сохранённых сайтов и отдельная вкладка документооборота.
    if child.is_some() || app.webviews().keys().filter(|n| n.starts_with(PREFIX)).count() >= 21 {
        return Err(AppError::Other("Закройте одну из открытых вкладок.".into()));
    }
    let target = parse_site_window_url(url)?;
    let origin = target.origin();
    let dir = web_profile(app, &ctx.key)?;
    let trial = action == "open-trial";
    let dir = if trial { trial_profile(&dir)? } else { dir };
    let (nav, popup) = (app.clone(), app.clone());
    let (a, b) = (id.to_owned(), id.to_owned());
    let builder = WebviewBuilder::new(label.clone(), WebviewUrl::External(target))
        .data_directory(dir)
        .additional_browser_args(crate::host::ACCOUNT_WEBVIEW_ARGS)
        .incognito(trial)
        .disable_drag_drop_handler()
        .on_navigation(move |u| {
            if let Some(reason) = navigation_error(&origin, u) {
                report(&nav, &a, reason, u);
                return false;
            }
            true
        })
        .on_new_window(move |url, _| {
            report(&popup, &b, Reason::Popup, &url);
            NewWindowResponse::Deny
        });
    hide_others(app, &label)?;
    let view = win.add_child(builder, pos, extent).map_err(unavailable)?;
    if ctx.is_closed() {
        let _ = view.close();
        return Err(AppError::NotLoggedIn);
    }
    Ok(())
}

#[cfg(test)]
mod ipc_bridge_tests {
    #[test]
    fn wry_ipc_bridge_is_configurable_on_all_platforms() {
        for (name, source) in [
            ("webview2", include_str!("../../vendor/wry/src/webview2/mod.rs")),
            ("webkitgtk", include_str!("../../vendor/wry/src/webkitgtk/mod.rs")),
            ("wkwebview", include_str!("../../vendor/wry/src/wkwebview/mod.rs")),
        ] {
            assert!(source.contains("Object.defineProperty(window, 'ipc'"), "{name}: нет моста ipc");
            assert!(source.contains("configurable: true"), "{name}: мост ipc должен быть конфигурируемым для 1С");
        }
    }
}
