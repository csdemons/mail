//! Встроенная панель сайта есть только в Tauri 2 (Windows 10/11).
//! В legacy-сборке для Windows 8/8.1 WebView2-панель недоступна.

use crate::commands::AccountCtx;
use crate::error::{AppError, Result};
use tauri::AppHandle;

pub(crate) fn close_all(_app: &AppHandle) {}

pub(crate) async fn apply(
    _app: &AppHandle,
    _ctx: &AccountCtx,
    _id: &str,
    _action: &str,
    _url: &str,
    _bounds: [u32; 4],
) -> Result<()> {
    Err(AppError::Other(
        "Встроенная панель сайта недоступна в этой сборке. Откройте сайт в отдельном окне.".into(),
    ))
}
