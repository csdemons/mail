//! Дочерний WebView2 в области основного окна. Вызывается из async-команды.
use crate::error::{AppError, Result};
use crate::commands::{parse_site_window_url, web_profile, AccountCtx};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl};
use tauri::webview::{WebviewBuilder, NewWindowResponse};

const PREFIX: &str = "embedded-site-";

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

pub(crate) fn apply(app: &AppHandle, ctx: &AccountCtx, id: &str, action: &str, url: &str, bounds: [u32; 4]) -> Result<()> {
    let invalid = || AppError::Other("Недопустимые параметры панели сайта.".into());
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return Err(invalid());
    }
    let label = format!("{PREFIX}{id}");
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
        "open" | "resize" => {}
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
        return view.show().map_err(unavailable);
    }

    let target = parse_site_window_url(url)?;
    let origin = target.origin();
    let dir = web_profile(app, &ctx.key)?;
    let (nav, popup) = (app.clone(), app.clone());
    let (a, b) = (id.to_owned(), id.to_owned());
    let builder = WebviewBuilder::new(label, WebviewUrl::External(target))
        .data_directory(dir)
        .disable_drag_drop_handler()
        .on_navigation(move |u| {
            let ok = u.origin() == origin && u.username().is_empty() && u.password().is_none()
                && matches!(u.scheme(), "http" | "https");
            if !ok { let _ = nav.emit_to("main", "site-panel-blocked", &a); }
            ok
        })
        .on_new_window(move |_, _| {
            let _ = popup.emit_to("main", "site-panel-blocked", &b);
            NewWindowResponse::Deny
        });
    close_all(app);
    let view = win.add_child(builder, pos, extent).map_err(unavailable)?;
    if ctx.is_closed() {
        let _ = view.close();
        return Err(AppError::NotLoggedIn);
    }
    Ok(())
}
