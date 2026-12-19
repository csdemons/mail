//! РџР°РїРєРё Рё РїРёСЃСЊРјР°: СЃРїРёСЃРѕРє, С‡С‚РµРЅРёРµ, С„Р»Р°Р¶РєРё, РїРѕРёСЃРє, СЃРѕС…СЂР°РЅС‘РЅРЅС‹Рµ РІРёРґС‹, РІР»РѕР¶РµРЅРёСЏ, РїРµСЂРµРјРµС‰РµРЅРёРµ Рё СѓРґР°Р»РµРЅРёРµ, СЃРїР°Рј, РѕС‚РїРёСЃРєР°, В«РѕС‚Р»РѕР¶РёС‚СЊВ», РѕР±С‰Р°СЏ РїР°РїРєР° В«Р’С…РѕРґСЏС‰РёРµВ».

use super::*;

/// РњРіРЅРѕРІРµРЅРЅС‹Р№ РїРѕРёСЃРє РїРѕ РёРЅРґРµРєСЃСѓ: РІСЃРµ СЃРІРѕРё РїР°РїРєРё, РѕС‚РїСЂР°РІРёС‚РµР»СЊ/РїРѕР»СѓС‡Р°С‚РµР»Рё/С‚РµРјР°,
/// РёРјРµРЅР° РІР»РѕР¶РµРЅРёР№ Рё С‚РµРєСЃС‚ РїРёСЃРµРј, С…СЂР°РЅРёРјС‹С… РЅР° РєРѕРјРїСЊСЋС‚РµСЂРµ. Р—Р°РїСЂРѕСЃ вЂ” СЃ РѕРїРµСЂР°С‚РѕСЂР°РјРё
/// (`РѕС‚:`, `РєРѕРјСѓ:`, `С‚РµРјР°:`, `РІР»РѕР¶РµРЅРёРµ:`, `РІР°Р¶РЅС‹Рµ`, `РїРѕСЃР»Рµ:`вЂ¦ вЂ” СЃРј. РјРѕРґСѓР»СЊ `search`).
#[tauri::command]
pub async fn search_mail(state: State<'_, AppState>, query: String) -> Result<Vec<imap::MessageSummary>> {
    let ctx = state.ctx().await?;
    let q = crate::search::Query::parse(&query);
    if !q.account_ok(&ctx.key) {
        return Ok(Vec::new());
    }
    let Some(st) = local(&ctx).await else { return Ok(Vec::new()) };
    tokio::task::spawn_blocking(move || st.search(&q, 300)).await.map_err(|e| AppError::Other(e.to_string()))
}

/// РџРёСЃСЊРјРѕ РїРѕ Message-ID СЃСЂРµРґРё С…СЂР°РЅСЏС‰РёС…СЃСЏ РЅР° РєРѕРјРїСЊСЋС‚РµСЂРµ (СЃСЃС‹Р»РєР° РёР· РєР°СЂС‚РѕС‡РєРё Deck Рё С‚. Рї.).
#[tauri::command]
pub async fn mail_by_msgid(state: State<'_, AppState>, msg_id: String) -> Result<Option<imap::MessageSummary>> {
    let ctx = state.ctx().await?;
    let id = format!("<{}>", msg_id.trim().trim_matches(['<', '>']));
    if id.len() < 4 {
        return Ok(None);
    }
    let Some(st) = local(&ctx).await else { return Ok(None) };
    tokio::task::spawn_blocking(move || st.select(&std::collections::HashSet::new(), |m| m.message_id.as_deref() == Some(id.as_str()), 1).into_iter().next())
        .await
        .map_err(|e| AppError::Other(e.to_string()))
}

/// РџРѕРёСЃРє РЅР° СЃРµСЂРІРµСЂРµ РїРѕ РІСЃРµРј СЃРІРѕРёРј РїР°РїРєР°Рј (Р±РµР· РѕР±С‰РёС… СЏС‰РёРєРѕРІ) вЂ” РѕС‚РґРµР»СЊРЅС‹Рј
/// СЃРѕРµРґРёРЅРµРЅРёРµРј, С‡С‚РѕР±С‹ РЅРµ Р·Р°РґРµСЂР¶РёРІР°С‚СЊ РѕСЃС‚Р°Р»СЊРЅСѓСЋ СЂР°Р±РѕС‚Сѓ.
pub(crate) async fn server_search(creds: &Credentials, q: &crate::search::Query) -> Result<Vec<imap::MessageSummary>> {
    let mut conn = tokio::time::timeout(Duration::from_secs(20), imap::connect(creds)).await.map_err(|_| AppError::Timeout)??;
    let folders = imap::folder_tree(&mut conn).await?;
    let mut out = Vec::new();
    for f in folders.iter().filter(|f| f.selectable && !imap::is_shared(f) && q.folder_ok(&f.path)) {
        let found = tokio::time::timeout(Duration::from_secs(60), async {
            let uids = imap::search_server(&mut conn, &f.id, q).await?;
            let uids: Vec<u32> = uids.into_iter().take(if q.has_attachment { 300 } else { 100 }).collect();
            imap::summaries_of(&mut conn, &f.id, &uids).await
        })
        .await;
        match found {
            Ok(Ok(items)) => out.extend(items.into_iter().filter(|m| q.matches_structure(m)).take(100)),
            Ok(Err(e)) if e.is_connection() => return Err(e),
            Ok(Err(e)) => log::warn!("server search in a folder failed: {e}"),
            Err(_) => return Err(AppError::Timeout),
        }
        if out.len() >= 500 {
            break;
        }
    }
    conn.logout().await;
    out.sort_by_key(|m| std::cmp::Reverse(m.date.as_deref().and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map_or(0, |d| d.timestamp())));
    Ok(out)
}

/// РџРѕРёСЃРє РїРѕ С‚РµРєСЃС‚Сѓ РІСЃРµС… РїРёСЃРµРј РЅР° СЃРµСЂРІРµСЂРµ (СЃРІРѕРёС… РїР°РїРѕРє).
#[tauri::command]
pub async fn search_server(state: State<'_, AppState>, query: String) -> Result<Vec<imap::MessageSummary>> {
    let ctx = state.ctx().await?;
    let q = crate::search::Query::parse(&query);
    if !q.is_meaningful() || !q.account_ok(&ctx.key) {
        return Ok(Vec::new());
    }
    server_search(&ctx.creds, &q).await
}

/// РЎРѕС…СЂР°РЅС‘РЅРЅС‹Р№ РїРѕРёСЃРє: Р·Р°РїСЂРѕСЃ СЃ РѕРїРµСЂР°С‚РѕСЂР°РјРё Рё РіРґРµ РёСЃРєР°С‚СЊ (`current` | `all`).
#[derive(Serialize, serde::Deserialize, Clone)]
pub struct SavedView {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) query: String,
    pub(crate) scope: String,
}

pub(crate) fn views_path(app: &AppHandle) -> Result<PathBuf> {
    Ok(host::config_dir(app)?.join("views.json"))
}

/// РЎРѕС…СЂР°РЅС‘РЅРЅС‹Рµ РїРѕРёСЃРєРё РїРѕР»СЊР·РѕРІР°С‚РµР»СЏ (РѕР±С‰РёРµ РґР»СЏ РІСЃРµС… РµРіРѕ СѓС‡С‘С‚РЅС‹С… Р·Р°РїРёСЃРµР№).
#[tauri::command]
pub fn views_get(app: AppHandle) -> Result<Vec<SavedView>> {
    let Ok(raw) = std::fs::read(views_path(&app)?) else { return Ok(Vec::new()) };
    Ok(serde_json::from_slice(&raw).unwrap_or_default())
}

#[tauri::command]
pub fn views_save(app: AppHandle, views: Vec<SavedView>) -> Result<()> {
    if views.len() > 50 {
        return Err(AppError::Other("РќРµ Р±РѕР»СЊС€Рµ 50 СЃРѕС…СЂР°РЅС‘РЅРЅС‹С… РїРѕРёСЃРєРѕРІ".into()));
    }
    for v in &views {
        if v.name.trim().is_empty() || v.name.chars().count() > 60 || v.query.chars().count() > 500 || v.id.len() > 40 || !matches!(v.scope.as_str(), "current" | "all") {
            return Err(AppError::Other(format!("РќРµРєРѕСЂСЂРµРєС‚РЅС‹Р№ СЃРѕС…СЂР°РЅС‘РЅРЅС‹Р№ РїРѕРёСЃРє В«{}В»", v.name.chars().take(60).collect::<String>())));
        }
    }
    let raw = serde_json::to_vec_pretty(&views).map_err(|e| AppError::Other(e.to_string()))?;
    settings::write_private(&views_path(&app)?, &raw)
}

/// РџРѕРёСЃРє РІ РґСЂСѓРіРёС… РїРѕРґРєР»СЋС‡С‘РЅРЅС‹С… СѓС‡С‘С‚РЅС‹С… Р·Р°РїРёСЃСЏС… (РЅР° РёС… СЃРµСЂРІРµСЂР°С…). РљР°Р¶РґР°СЏ вЂ” СЃРІРѕРёРј
/// СЃРѕРµРґРёРЅРµРЅРёРµРј, СЃ РµС‘ РїР°СЂРѕР»РµРј; СѓС‡С‘С‚РЅС‹Рµ Р·Р°РїРёСЃРё, РєРѕС‚РѕСЂС‹Рµ РЅРµ РѕС‚РІРµС‚РёР»Рё, РїРµСЂРµС‡РёСЃР»РµРЅС‹ РІ `errors`.
#[tauri::command]
pub async fn search_others(app: AppHandle, state: State<'_, AppState>, query: String) -> Result<UnifiedInbox> {
    let ctx = state.ctx().await?;
    let q = crate::search::Query::parse(&query);
    let mut items = Vec::new();
    let mut errors = Vec::new();
    if !q.is_meaningful() {
        return Ok(UnifiedInbox { items, errors });
    }
    for s in other_accounts(&app, &state).await {
        let key = settings::account_key(&s);
        if !q.account_ok(&key) {
            continue;
        }
        if let Err(e) = check_background_access(&state, &s).await {
            errors.push(format!("{}: {e}", account_label(&s)));
            continue;
        }
        let Some(password) = password_of(&state, &s).await else {
            errors.push(format!("{}: РїР°СЂРѕР»СЊ РЅРµ СЃРѕС…СЂР°РЅС‘РЅ", s.email()));
            continue;
        };
        match server_search(&creds_of(&s, password), &q).await {
            Ok(found) => items.extend(found.into_iter().map(|m| UnifiedItem { account: key.clone(), label: account_label(&s), active: false, message: m })),
            Err(e) => errors.push(format!("{}: {e}", s.email())),
        }
    }
    let ts = |i: &UnifiedItem| i.message.date.as_deref().and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map(|d| d.timestamp()).unwrap_or(0);
    items.sort_by_key(|i| std::cmp::Reverse(ts(i)));
    items.truncate(500);
    state.mail_ctx(&ctx.scope).await?;
    Ok(UnifiedInbox { items, errors })
}

async fn refresh_folders(ctx: &AccountCtx) -> Result<Vec<Folder>> {
    if ctx.creds.ews.is_some() {
        return with_ctx!(ctx, c => imap::folder_tree(c));
    }
    let _refresh = ctx.folder_refresh.lock().await;
    if ctx.is_closed() { return Err(AppError::NotLoggedIn); }
    let mut list = with_ctx!(ctx, c => imap::folder_tree(c))?;
    for f in list.iter_mut().filter(|f| f.selectable) {
        if ctx.is_closed() { return Err(AppError::NotLoggedIn); }
        // Таймаут и повтор относятся к одной папке. Ожидающие операции основного
        // соединения получают его перед обработкой следующей папки (FIFO у tokio::Mutex).
        // Опрос INBOX идёт по отдельному соединению и этот обход не ждёт.
        with_ctx!(ctx, c => imap::update_counts(c, f))?;
    }
    if ctx.is_closed() { return Err(AppError::NotLoggedIn); }
    Ok(list)
}

#[tauri::command]
pub async fn list_folders(state: State<'_, AppState>) -> Result<Vec<Folder>> {
    let ctx = state.ctx().await?;
    let folders = match refresh_folders(&ctx).await {
        Ok(f) => f,
        // Р‘РµР· СЃРІСЏР·Рё вЂ” СЃРїРёСЃРѕРє РїР°РїРѕРє СЃ РєРѕРјРїСЊСЋС‚РµСЂР°.
        Err(e) if e.is_offline() => match local(&ctx).await.and_then(|st| st.folders()) {
            Some(f) => return Ok(f),
            None => return Err(e),
        },
        Err(e) => return Err(e),
    };
    if let Some(st) = local(&ctx).await {
        st.set_folders(&folders);
    }
    Ok(folders)
}

#[tauri::command]
pub async fn list_messages(
    state: State<'_, AppState>,
    folder: String,
    before_uid: Option<u32>,
    limit: u32,
) -> Result<MessagePage> {
    let ctx = state.ctx().await?;
    let page = match with_ctx!(ctx, c => imap::list_messages(c, &folder, before_uid, limit)) {
        Ok(p) => p,
        // Р‘РµР· СЃРІСЏР·Рё вЂ” РїРёСЃСЊРјР° РёР· РёРЅРґРµРєСЃР° РЅР° РєРѕРјРїСЊСЋС‚РµСЂРµ.
        Err(e) if e.is_offline() => match local(&ctx).await.and_then(|st| st.page(&folder, before_uid, limit.clamp(1, 200) as usize)) {
            Some(p) => return Ok(p),
            None => return Err(e),
        },
        Err(e) => return Err(e),
    };
    let mut page = page;
    if let Some(st) = local(&ctx).await {
        st.merge_page(&folder, before_uid, &page);
        st.fill_snippets(&folder, &mut page.items);
    }
    Ok(page)
}

/// РџРµСЂРµСЃС‹Р»РєР°: РІР»РѕР¶РµРЅРёСЏ РёСЃС…РѕРґРЅРѕРіРѕ РїРёСЃСЊРјР° СЃС‚Р°РЅРѕРІСЏС‚СЃСЏ РІР»РѕР¶РµРЅРёСЏРјРё РЅРѕРІРѕРіРѕ вЂ” РєР°Рє
/// С„Р°Р№Р»С‹, РІС‹Р±СЂР°РЅРЅС‹Рµ РІ РґРёР°Р»РѕРіРµ (РІ Р»РёС‡РЅРѕРј РІСЂРµРјРµРЅРЅРѕРј РєР°С‚Р°Р»РѕРіРµ, СѓР±РёСЂР°СЋС‚СЃСЏ РїРѕСЃР»Рµ РѕС‚РїСЂР°РІРєРё).
#[tauri::command]
pub async fn forward_attachments(state: State<'_, AppState>, folder: String, uid: u32) -> Result<Vec<PickedFile>> {
    let ctx = state.ctx().await?;
    let raw = match local_raw(&ctx, &folder, uid).await {
        Some(r) => r,
        None => with_ctx!(ctx, c => imap::message_raw(c, &folder, uid))?,
    };
    let parts = tokio::task::spawn_blocking(move || imap::attachments_in(&raw)).await.map_err(|e| AppError::Other(e.to_string()))??;
    let total: u64 = parts.iter().map(|(_, d)| d.len() as u64).sum();
    if total > MAX_OUTGOING_MB * 1024 * 1024 {
        return Err(AppError::Other(format!("Р’Р»РѕР¶РµРЅРёСЏ РїРёСЃСЊРјР° Р±РѕР»СЊС€Рµ {MAX_OUTGOING_MB} РњР‘ вЂ” РїРѕС‡С‚РѕРІС‹Р№ СЃРµСЂРІРµСЂ РёС… РЅРµ РїСЂРёРјРµС‚; РѕС‚РїСЂР°РІСЊС‚Рµ РёС… СЃСЃС‹Р»РєРѕР№ Nextcloud")));
    }
    let mut out = Vec::new();
    for (name, data) in parts {
        let safe = imap::sanitize_filename(&name);
        let safe = if safe.is_empty() { "file".to_string() } else { safe };
        // РЎРІРѕР№ РєР°С‚Р°Р»РѕРі РЅР° РєР°Р¶РґС‹Р№ С„Р°Р№Р»: РѕРґРёРЅР°РєРѕРІС‹Рµ РёРјРµРЅР° РЅРµ РјРµС€Р°СЋС‚, РїРѕСЃР»Рµ РѕС‚РїСЂР°РІРєРё
        // РєР°С‚Р°Р»РѕРі СѓР±РёСЂР°РµС‚СЃСЏ РІРјРµСЃС‚Рµ СЃ С„Р°Р№Р»РѕРј (`forget_picked`).
        let dir = crate::updater::private_dir("drop")?;
        let path = dir.join(&safe);
        {
            use std::io::Write as _;
            let mut f = crate::updater::create_new_file(&path)?;
            f.write_all(&data)?;
        }
        let id = state.next_pick.fetch_add(1, Ordering::Relaxed).to_string();
        ctx.picked.lock().await.insert(id.clone(), PickedResource::mailed(&ctx.key, path));
        out.push(PickedFile { id, name: safe, size: data.len() as u64 });
    }
    Ok(out)
}

/// Р’Р»РѕР¶РµРЅРёРµ вЂ” РІ РїСЂРѕРіСЂР°РјРјРµ РєРѕРјРїСЊСЋС‚РµСЂР° (РґРІРѕР№РЅРѕР№ С‰РµР»С‡РѕРє): РєРѕРїРёСЏ РІ Р»РёС‡РЅРѕРј РІСЂРµРјРµРЅРЅРѕРј
/// РєР°С‚Р°Р»РѕРіРµ, Р·Р°С‚РµРј РѕС‚РєСЂС‹С‚РёРµ РїСЂРѕРіСЂР°РјРјРѕР№ РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ. РўРѕР»СЊРєРѕ РґРѕРєСѓРјРµРЅС‚С‹, С‚Р°Р±Р»РёС†С‹,
/// РєР°СЂС‚РёРЅРєРё Рё С‚. Рї. вЂ” РёСЃРїРѕР»РЅСЏРµРјС‹Рµ С„Р°Р№Р»С‹ С‚Р°Рє РЅРµ РѕС‚РєСЂС‹РІР°СЋС‚СЃСЏ.
#[tauri::command]
pub async fn attachment_open(app: AppHandle, state: State<'_, AppState>, folder: String, uid: u32, index: usize, allow_macros: Option<bool>) -> Result<String> {
    let ctx = state.ctx().await?;
    let (name, data) = attachment(&ctx, &folder, uid, index).await?;
    // Р•РґРёРЅР°СЏ РїРѕР»РёС‚РёРєР° РѕС‚РєСЂС‹С‚РёСЏ РІР»РѕР¶РµРЅРёР№: С„РѕСЂРјР°С‚С‹, РјР°РєСЂРѕСЃС‹ Рё РјРµС‚РєР° В«РёР· РёРЅС‚РµСЂРЅРµС‚Р°В».
    crate::attachment_open::check(&name, crate::attachment_open::Trust::Mail, allow_macros == Some(true))?;
    let path = tokio::task::spawn_blocking(move || crate::dragout::stage_for_open(&name, &data)).await.map_err(|e| AppError::Other(e.to_string()))??;
    // E2E (РѕС‚Р»Р°РґРѕС‡РЅР°СЏ СЃР±РѕСЂРєР°): РїСЂРѕРіСЂР°РјРјСѓ РЅРµ Р·Р°РїСѓСЃРєР°РµРј вЂ” РїСЂРѕРІРµСЂСЏРµС‚СЃСЏ РїРѕРґРіРѕС‚РѕРІР»РµРЅРЅС‹Р№ С„Р°Р№Р».
    #[cfg(debug_assertions)]
    if std::env::var_os("RRCKI_E2E_SAVE_DIR").is_some() {
        return Ok(path.to_string_lossy().into_owned());
    }
    host::open_file(&app, &path)?;
    Ok(path.to_string_lossy().into_owned())
}

/// РџРµСЂРµС‚Р°СЃРєРёРІР°РЅРёРµ РІР»РѕР¶РµРЅРёСЏ РёР· РїРёСЃСЊРјР° РІ РїР°РїРєСѓ РєРѕРјРїСЊСЋС‚РµСЂР°: РєРѕРїРёСЏ РІРѕ РІСЂРµРјРµРЅРЅРѕРј
/// РєР°С‚Р°Р»РѕРіРµ, Р·Р°С‚РµРј СЃРёСЃС‚РµРјРЅРѕРµ РїРµСЂРµС‚Р°СЃРєРёРІР°РЅРёРµ РёР· РѕРєРЅР°, РіРґРµ РЅР°С‡Р°Р»Рё С‚СЏРЅСѓС‚СЊ.
#[tauri::command]
pub async fn attachment_drag_out(app: AppHandle, window: tauri::Window, state: State<'_, AppState>, folder: String, uid: u32, index: usize) -> Result<()> {
    let ctx = state.ctx().await?;
    let (name, data) = attachment(&ctx, &folder, uid, index).await?;
    // Та же политика, что при открытии/сохранении: формат и метка «файл из интернета».
    crate::attachment_open::check(&name, crate::attachment_open::Trust::Mail, true)?;
    let path = tokio::task::spawn_blocking(move || crate::dragout::stage(&name, &data)).await.map_err(|e| AppError::Other(e.to_string()))??;
    crate::dragout::mark_from_internet(&path);
    // E2E (РѕС‚Р»Р°РґРѕС‡РЅР°СЏ СЃР±РѕСЂРєР°): РІ Xvfb РЅРµС‚ РєРЅРѕРїРєРё РјС‹С€Рё, РєРѕС‚РѕСЂСѓСЋ РѕС‚РїСѓСЃС‚СЏС‚, вЂ” СЃРёСЃС‚РµРјРЅРѕРµ
    // РїРµСЂРµС‚Р°СЃРєРёРІР°РЅРёРµ РЅРµ РЅР°С‡РёРЅР°РµРј, РїСЂРѕРІРµСЂСЏРµС‚СЃСЏ РїРѕРґРіРѕС‚РѕРІР»РµРЅРЅС‹Р№ С„Р°Р№Р».
    #[cfg(debug_assertions)]
    if std::env::var_os("RRCKI_E2E_SAVE_DIR").is_some() {
        return Ok(());
    }
    let label = window.label().to_string();
    tokio::task::spawn_blocking(move || host::start_drag_out(&app, &label, vec![path])).await.map_err(|e| AppError::Other(e.to_string()))?
}

/// В«Р­С‚Рѕ СЃРїР°РјВ» вЂ” РІ В«РЎРїР°РјВ» СЃ РјРµС‚РєРѕР№ $Junk; В«РќРµ СЃРїР°РјВ» вЂ” РІРѕ В«Р’С…РѕРґСЏС‰РёРµВ» СЃ РјРµС‚РєРѕР№ $NotJunk
/// (РјРµС‚РєРё РїРѕРЅРёРјР°СЋС‚ С„РёР»СЊС‚СЂС‹ СЃРїР°РјР° СЃРµСЂРІРµСЂР° Рё Thunderbird).
#[tauri::command]
pub async fn mark_spam(state: State<'_, AppState>, folder: String, uids: Vec<u32>, spam: bool) -> Result<String> {
    let ctx = state.ctx().await?;
    let target = with_conn!(once state, c => async {
        let (add, remove) = if spam { ("$Junk", "$NotJunk") } else { ("$NotJunk", "$Junk") };
        imap::set_keyword(c, &folder, &uids, remove, false).await?;
        imap::set_keyword(c, &folder, &uids, add, true).await?;
        let target = if spam { imap::junk_folder(c).await? } else { "INBOX".to_string() };
        if target != folder {
            imap::move_messages(c, &folder, &uids, &target).await?;
        }
        Ok(target)
    })?;
    if let Some(st) = local(&ctx).await {
        st.remove(&folder, &uids);
    }
    Ok(target)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsubscribeResult {
    /// Р“РѕС‚РѕРІРѕ (РѕРґРЅРёРј Р·Р°РїСЂРѕСЃРѕРј РёР»Рё РїРёСЃСЊРјРѕРј).
    pub(crate) done: bool,
    /// РћС‚РїРёСЃРєР° С‚РѕР»СЊРєРѕ РЅР° СЃР°Р№С‚Рµ СЂР°СЃСЃС‹Р»РєРё вЂ” Р°РґСЂРµСЃ РґР»СЏ Р±СЂР°СѓР·РµСЂР°.
    pub(crate) open_url: Option<String>,
    pub(crate) how: String,
}

/// РћС‚РїРёСЃР°С‚СЊСЃСЏ РѕС‚ СЂР°СЃСЃС‹Р»РєРё: RFC 8058 (РѕРґРёРЅ POST, Р±РµР· Р±СЂР°СѓР·РµСЂР°), РёРЅР°С‡Рµ РїРёСЃСЊРјРѕРј
/// РЅР° Р°РґСЂРµСЃ РѕС‚РїРёСЃРєРё, РёРЅР°С‡Рµ вЂ” СЃСЃС‹Р»РєР° РґР»СЏ Р±СЂР°СѓР·РµСЂР°.
#[tauri::command]
pub async fn unsubscribe(state: State<'_, AppState>, scope: MailScope, folder: String, uid: u32, confirm: Option<bool>) -> Result<UnsubscribeResult> {
    let ctx = state.mail_ctx(&scope).await?;
    let raw = match local_raw(&ctx, &folder, uid).await {
        Some(r) => r,
        None => with_ctx!(ctx, c => imap::raw_of(c, &folder, uid))?,
    };
    let msg = mail_parser::MessageParser::default().parse_headers(&raw).ok_or(AppError::NotFound)?;
    let u = imap::unsubscribe_of(&msg).ok_or_else(|| AppError::Other("Р’ РїРёСЃСЊРјРµ РЅРµС‚ СЃРїРѕСЃРѕР±Р° РѕС‚РїРёСЃР°С‚СЊСЃСЏ".into()))?;
    // RFC 8058: РѕРґРЅРёРј POST. DKIM РІ СЂР°Р·Р±РѕСЂРµ Р·Р°РіРѕР»РѕРІРєРѕРІ РЅРµ РїСЂРѕРІРµСЂСЏРµС‚СЃСЏ, РїРѕСЌС‚РѕРјСѓ
    // Р·Р°РїСЂРѕСЃ РґРµР»Р°РµРј С‚РѕР»СЊРєРѕ РїРѕСЃР»Рµ СЏРІРЅРѕРіРѕ РїРѕРґС‚РІРµСЂР¶РґРµРЅРёСЏ РїРѕР»СЊР·РѕРІР°С‚РµР»СЏ.
    if u.one_click && confirm != Some(true) {
        return Ok(UnsubscribeResult { done: false, open_url: u.https.clone(), how: "С‚СЂРµР±СѓРµС‚СЃСЏ РїРѕРґС‚РІРµСЂР¶РґРµРЅРёРµ".into() });
    }
    if let (true, Some(link)) = (u.one_click && confirm == Some(true), u.https.as_deref()) {
        let url = url::Url::parse(link).map_err(|_| AppError::Other("РќРµРєРѕСЂСЂРµРєС‚РЅР°СЏ СЃСЃС‹Р»РєР° РѕС‚РїРёСЃРєРё".into()))?;
        // РўРѕС‚ Р¶Рµ РєРѕРЅС‚СЂРѕР»СЊ, С‡С‚Рѕ Рё РґР»СЏ РєР°СЂС‚РёРЅРѕРє: С‚РѕР»СЊРєРѕ РїСѓР±Р»РёС‡РЅС‹Р№ РёРЅС‚РµСЂРЅРµС‚, Р±РµР· РїРµСЂРµРЅР°РїСЂР°РІР»РµРЅРёР№.
        let policy = crate::policy::load();
        let host = url.host_str().unwrap_or_default().trim_start_matches('[').trim_end_matches(']').to_string();
        // E2E: СЃРµСЂРІРµСЂ СЂР°СЃСЃС‹Р»РєРё вЂ” РјРѕРє РЅР° localhost (РІ СЂРµР»РёР·Рµ С‚РѕР»СЊРєРѕ РїСѓР±Р»РёС‡РЅС‹Рµ Р°РґСЂРµСЃР°).
        let allow_local = cfg!(debug_assertions) && std::env::var_os("RRCKI_E2E_ALLOW_LOCAL_IMAGES").is_some();
        if let Some(addrs) = crate::html::resolve_public(&url, allow_local, &policy).await {
            for addr in addrs {
                let mut b = reqwest::Client::builder().timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none());
                if policy.remote_images != crate::policy::RemoteImages::Proxy {
                    b = b.no_proxy().resolve(&host, addr);
                }
                let client = b.build().map_err(|e| AppError::Other(e.to_string()))?;
                let resp = client
                    .post(url.clone())
                    .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body("List-Unsubscribe=One-Click")
                    .send()
                    .await;
                // 3xx вЂ” РЅРµ СѓСЃРїРµС…: СЃРµСЂРІРµСЂ РїРµСЂРµРЅР°РїСЂР°РІРёР», РѕС‚РїРёСЃРєР° РЅРµ РїРѕРґС‚РІРµСЂР¶РґРµРЅР°.
                if resp.as_ref().is_ok_and(|r| r.status().is_success()) {
                    return Ok(UnsubscribeResult { done: true, open_url: None, how: "Р·Р°РїСЂРѕСЃРѕРј РЅР° СЃРµСЂРІРµСЂ СЂР°СЃСЃС‹Р»РєРё".into() });
                }
            }
        }
    }
    if let Some(mailto) = u.mailto.as_deref() {
        let creds = ctx.creds.clone();
        let profile = ctx.profile().await;
        let rest = &mailto["mailto:".len()..];
        let (addr, query) = rest.split_once('?').unwrap_or((rest, ""));
        let addr = percent_encoding::percent_decode_str(addr).decode_utf8_lossy().to_string();
        let param = |k: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| percent_encoding::percent_decode_str(&v.replace('+', " ")).decode_utf8_lossy().to_string()));
        let message = smtp::build(smtp::Outgoing {
            from_name: Some(profile.display_name.clone()),
            from_address: profile.email(),
            to: vec![addr],
            cc: vec![],
            bcc: vec![],
            subject: param("subject").unwrap_or_else(|| "unsubscribe".into()),
            body: param("body").unwrap_or_else(|| "unsubscribe".into()),
            html: None,
            in_reply_to: None,
            references: None,
            attachments: vec![],
            read_receipt: false,
            extra_headers: vec![],
        })?;
        if ctx.creds.ews.is_some() {
            send_as(&ctx, &message.formatted()).await?;
        } else {
            smtp::send(&profile.smtp_host, profile.smtp_port, &creds.username, &creds.password, &message).await?;
        }
        return Ok(UnsubscribeResult { done: true, open_url: None, how: "РїРёСЃСЊРјРѕРј РЅР° Р°РґСЂРµСЃ РѕС‚РїРёСЃРєРё".into() });
    }
    Ok(UnsubscribeResult { done: false, open_url: u.https, how: "РЅР° СЃР°Р№С‚Рµ СЂР°СЃСЃС‹Р»РєРё".into() })
}

/// В«РћС‚Р»РѕР¶РёС‚СЊВ»: РїРёСЃСЊРјР° СѓС…РѕРґСЏС‚ РІ РїР°РїРєСѓ В«РћС‚Р»РѕР¶РµРЅРЅС‹РµВ» Рё РІ СЃСЂРѕРє РІРѕР·РІСЂР°С‰Р°СЋС‚СЃСЏ РІРѕ В«Р’С…РѕРґСЏС‰РёРµВ»
/// РЅРµРїСЂРѕС‡РёС‚Р°РЅРЅС‹РјРё (СЃСЂРѕРє вЂ” РєР»СЋС‡РµРІРѕРµ СЃР»РѕРІРѕ РЅР° СЃРµСЂРІРµСЂРµ, РІРёРґРЅРѕ РЅР° РІСЃРµС… РєРѕРјРїСЊСЋС‚РµСЂР°С…).
#[tauri::command]
pub async fn snooze(state: State<'_, AppState>, folder: String, uids: Vec<u32>, until: String) -> Result<String> {
    let ctx = state.ctx().await?;
    let at = chrono::DateTime::parse_from_rfc3339(&until).map_err(|_| AppError::Other("РќРµРєРѕСЂСЂРµРєС‚РЅРѕРµ РІСЂРµРјСЏ".into()))?.with_timezone(&chrono::Utc);
    if at <= chrono::Utc::now() {
        return Err(AppError::Other("Р’С‹Р±РµСЂРёС‚Рµ РІСЂРµРјСЏ РІ Р±СѓРґСѓС‰РµРј".into()));
    }
    // РЎСЂРѕРє вЂ” СЃ С‚РѕС‡РЅРѕСЃС‚СЊСЋ РґРѕ РјРёРЅСѓС‚С‹, РѕРєСЂСѓРіР»СЏРµС‚СЃСЏ РІРІРµСЂС… (РЅРµ СЂР°РЅСЊС€Рµ РІС‹Р±СЂР°РЅРЅРѕРіРѕ РІСЂРµРјРµРЅРё).
    let at = if at.timestamp() % 60 == 0 { at } else { at + chrono::Duration::seconds(60 - at.timestamp() % 60) };
    let kw = format!("{}{}", imap::SNOOZE_PREFIX, at.format("%Y%m%d%H%M"));
    let target = with_conn!(once state, c => async {
        let target = imap::snoozed_folder(c, true).await?.expect("created");
        imap::clear_snooze(c, &folder, &uids).await?;
        imap::set_keyword(c, &folder, &uids, &kw, true).await?;
        if target != folder {
            imap::move_messages(c, &folder, &uids, &target).await?;
        }
        Ok(target)
    })?;
    if let Some(st) = local(&ctx).await {
        st.remove(&folder, &uids);
    }
    Ok(target)
}

/// Р’РµСЂРЅСѓС‚СЊ РѕС‚Р»РѕР¶РµРЅРЅС‹Рµ РїРёСЃСЊРјР° РІРѕ В«Р’С…РѕРґСЏС‰РёРµВ» СЃРµР№С‡Р°СЃ.
#[tauri::command]
pub async fn unsnooze(state: State<'_, AppState>, folder: String, uids: Vec<u32>) -> Result<()> {
    let ctx = state.ctx().await?;
    with_conn!(once state, c => async {
        imap::clear_snooze(c, &folder, &uids).await?;
        imap::move_messages(c, &folder, &uids, "INBOX").await
    })?;
    if let Some(st) = local(&ctx).await {
        st.remove(&folder, &uids);
    }
    Ok(())
}

/// РЎСЂРѕРє РЅР°СЃС‚СѓРїРёР» вЂ” РїРёСЃСЊРјР° РІРѕР·РІСЂР°С‰Р°СЋС‚СЃСЏ РІРѕ В«Р’С…РѕРґСЏС‰РёРµВ» РЅРµРїСЂРѕС‡РёС‚Р°РЅРЅС‹РјРё.
pub(crate) async fn return_snoozed(ctx: &AccountCtx) -> Result<usize> {
    with_ctx!(once ctx, c => async {
        let Some(folder) = imap::snoozed_folder(c, false).await? else { return Ok(0) };
        let due = imap::snoozed_due(c, &folder, chrono::Utc::now()).await?;
        if due.is_empty() {
            return Ok(0);
        }
        imap::clear_snooze(c, &folder, &due).await?;
        let _: () = imap::set_flag_many(c, &folder, &due, FlagKind::Seen, false).await?;
        imap::move_messages(c, &folder, &due, "INBOX").await?;
        Ok(due.len())
    })
}

/// РћС‚РІРµС‚ РЅР° Р·Р°РїСЂРѕСЃ СѓРІРµРґРѕРјР»РµРЅРёСЏ Рѕ РїСЂРѕС‡С‚РµРЅРёРё: `send` вЂ” РѕС‚РїСЂР°РІРёС‚СЊ, РёРЅР°С‡Рµ С‚РѕР»СЊРєРѕ
/// РѕС‚РјРµС‚РёС‚СЊ, С‡С‚Рѕ РІРѕРїСЂРѕСЃ СЂРµС€С‘РЅ (Р±РѕР»СЊС€Рµ РЅРµ СЃРїСЂР°С€РёРІР°С‚СЊ). РњРµС‚РєР° $MDNSent вЂ” РєР°Рє Сѓ Thunderbird.
#[tauri::command]
pub async fn mdn_respond(state: State<'_, AppState>, scope: MailScope, folder: String, uid: u32, send: bool) -> Result<()> {
    let ctx = state.mail_ctx(&scope).await?;
    if send {
        let profile = ctx.profile().await;
        let raw = match local_raw(&ctx, &folder, uid).await {
            Some(r) => r,
            None => with_ctx!(ctx, c => imap::raw_of(c, &folder, uid))?,
        };
        let msg = mail_parser::MessageParser::default().parse_headers(&raw).ok_or(AppError::NotFound)?;
        let to = msg
            .header_raw("Disposition-Notification-To")
            .and_then(|v| smtp::split_addresses(v).into_iter().next())
            .map(|a| a.rsplit('<').next().unwrap_or(&a).trim_end_matches('>').trim().to_string())
            .filter(|a| a.contains('@'))
            .ok_or_else(|| AppError::Other("РћС‚РїСЂР°РІРёС‚РµР»СЊ РЅРµ Р·Р°РїСЂР°С€РёРІР°Р» СѓРІРµРґРѕРјР»РµРЅРёРµ".into()))?;
        let id = msg.message_id().map(|i| format!("<{}>", i.trim_matches(['<', '>'])));
        let mdn = smtp::build_mdn(&profile.display_name, &profile.email(), &to, msg.subject().unwrap_or_default(), id.as_deref());
        send_as(&ctx, &mdn).await?;
    }
    with_ctx!(ctx, c => imap::set_keyword(c, &folder, &[uid], "$MDNSent", true))?;
    if let Some(st) = local(&ctx).await {
        st.patch(&folder, uid, |m| m.keywords.push("$MDNSent".into()));
    }
    Ok(())
}

#[tauri::command]
pub async fn get_message(state: State<'_, AppState>, folder: String, uid: u32) -> Result<MessageDetail> {
    let ctx = state.ctx().await?;
    let st = local(&ctx).await;
    // РџРёСЃСЊРјРѕ РµСЃС‚СЊ РЅР° РєРѕРјРїСЊСЋС‚РµСЂРµ вЂ” РѕС‚РєСЂС‹РІР°РµС‚СЃСЏ СЃСЂР°Р·Сѓ, Р±РµР· СЃРµСЂРІРµСЂР°.
    if let Some(st) = &st {
        if let (Some(raw), Some(summary)) = (st.raw(&folder, uid), st.summary(&folder, uid)) {
            let detail = imap::detail_from_raw(summary, &raw);
            if let Ok(mut guard) = ctx.conn.try_lock() {
                if let Some(c) = guard.as_mut() {
                    c.prime_raw(&folder, uid, raw);
                }
            }
            return Ok(detail);
        }
    }
    let result = with_ctx!(ctx, c => async {
        let detail = imap::get_message(c, &folder, uid).await?;
        if let (Some(st), Some(raw)) = (&st, c.last_raw(&folder, uid)) {
            st.put_raw(&folder, uid, raw);
        }
        Ok(detail)
    });
    match result {
        Err(e) if e.is_offline() && st.is_some() => Err(AppError::Other("РќРµС‚ СЃРІСЏР·Рё СЃ СЃРµСЂРІРµСЂРѕРј, Р° С‚РµРєСЃС‚ СЌС‚РѕРіРѕ РїРёСЃСЊРјР° РЅРµ СЃРѕС…СЂР°РЅС‘РЅ РЅР° РєРѕРјРїСЊСЋС‚РµСЂРµ вЂ” РѕРЅРѕ РѕС‚РєСЂРѕРµС‚СЃСЏ, РєРѕРіРґР° СЃРІСЏР·СЊ РїРѕСЏРІРёС‚СЃСЏ.".into())),
        other => other,
    }
}

#[tauri::command]
pub async fn set_flag(
    state: State<'_, AppState>,
    folder: String,
    uid: u32,
    flag: FlagKind,
    value: bool,
) -> Result<()> {
    let ctx = state.ctx().await?;
    let queued = queue_first(&ctx).await? || match with_ctx!(ctx, c => imap::set_flag(c, &folder, uid, flag, value)) {
        Ok(()) => false,
        Err(e) if queue_on(&ctx, &e).await => true,
        Err(e) => return Err(e),
    };
    if queued {
        let targets = targets(&ctx, &folder, &[uid]).await;
        enqueue(&ctx, Op::Flag { folder: folder.clone(), targets, flag: flag_name(flag).into(), value }).await?;
    }
    if let Some(st) = local(&ctx).await {
        st.patch(&folder, uid, |m| match flag {
            FlagKind::Seen => m.unread = !value,
            FlagKind::Flagged => m.flagged = value,
            FlagKind::Important => m.important = value,
        });
    }
    Ok(())
}

/// РЎРѕС…СЂР°РЅСЏРµС‚ РІР»РѕР¶РµРЅРёРµ: РїСѓС‚СЊ РІС‹Р±РёСЂР°РµС‚ РїРѕР»СЊР·РѕРІР°С‚РµР»СЊ РІ СЃРёСЃС‚РµРјРЅРѕРј РґРёР°Р»РѕРіРµ,
/// frontend РїСѓС‚СЊ РЅРµ РїРµСЂРµРґР°С‘С‚. Р’РѕР·РІСЂР°С‰Р°РµС‚ РїСѓС‚СЊ РёР»Рё `None`, РµСЃР»Рё РѕС‚РјРµРЅРёР»Рё.
#[tauri::command]
pub async fn save_attachment(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: String,
    uid: u32,
    index: usize,
) -> Result<Option<String>> {
    let ctx = state.ctx().await?;
    let (name, data) = attachment(&ctx, &folder, uid, index).await?;

    let Some(path) = host::save_file(&app, &name).await else {
        return Ok(None);
    };
    tokio::fs::write(&path, data).await?;
    crate::dragout::mark_from_internet(&path);
    Ok(Some(path.display().to_string()))
}

/// HTML РїРёСЃСЊРјР° СЃ РєР°СЂС‚РёРЅРєР°РјРё РёР· РёРЅС‚РµСЂРЅРµС‚Р°. РљР°СЂС‚РёРЅРєРё Р·Р°РіСЂСѓР¶Р°РµС‚ РїСЂРѕРіСЂР°РјРјР° (РЅРµ СЃС‚СЂР°РЅРёС†Р°),
/// IMAP-СЃРѕРµРґРёРЅРµРЅРёРµ РІРѕ РІСЂРµРјСЏ Р·Р°РіСЂСѓР·РєРё РЅРµ Р·Р°РЅСЏС‚Рѕ.
#[tauri::command]
pub async fn message_html_remote(state: State<'_, AppState>, folder: String, uid: u32) -> Result<String> {
    let (_, urls) = with_conn!(state, c => imap::message_html_with_remote(c, &folder, uid))?;
    // РђРІС‚РѕС‚РµСЃС‚С‹: РєР°СЂС‚РёРЅРєР° СЃ РјРѕРє-СЃРµСЂРІРµСЂР° РЅР° localhost. Р’ СЂРµР»РёР·РЅРѕР№ СЃР±РѕСЂРєРµ вЂ” РЅРёРєРѕРіРґР°.
    let allow_local = cfg!(debug_assertions) && std::env::var_os("RRCKI_E2E_ALLOW_LOCAL_IMAGES").is_some();
    let policy = crate::policy::load();
    if policy.remote_images == crate::policy::RemoteImages::Off {
        return Err(AppError::Other("Р—Р°РіСЂСѓР·РєР° РєР°СЂС‚РёРЅРѕРє РёР· РёРЅС‚РµСЂРЅРµС‚Р° РѕС‚РєР»СЋС‡РµРЅР° Р°РґРјРёРЅРёСЃС‚СЂР°С‚РѕСЂРѕРј".into()));
    }
    let images = crate::html::fetch_remote(&urls, allow_local, &policy).await;
    with_conn!(state, c => imap::rerender_html(c, &folder, uid, &images))
}

/// Р’Р»РѕР¶РµРЅРёРµ РґР»СЏ РїСЂРµРґРїСЂРѕСЃРјРѕС‚СЂР° РІ РѕРєРЅРµ РїСЂРѕРіСЂР°РјРјС‹ (РєР°СЂС‚РёРЅРєРё, PDF, С‚РµРєСЃС‚).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentData {
    pub(crate) name: String,
    /// РЎРѕРґРµСЂР¶РёРјРѕРµ РІ base64.
    pub(crate) data: String,
}

/// РџСЂРµРґРїСЂРѕСЃРјРѕС‚СЂ Р±РѕР»СЊС€Рµ СЌС‚РѕРіРѕ СЂР°Р·РјРµСЂР° РЅРµ Р·Р°РіСЂСѓР¶Р°РµС‚СЃСЏ РІ РёРЅС‚РµСЂС„РµР№СЃ вЂ” С‚РѕР»СЊРєРѕ В«РЎРѕС…СЂР°РЅРёС‚СЊВ».
pub(crate) const MAX_PREVIEW_BYTES: usize = 30 * 1024 * 1024;

#[tauri::command]
pub async fn attachment_data(state: State<'_, AppState>, folder: String, uid: u32, index: usize) -> Result<AttachmentData> {
    let ctx = state.ctx().await?;
    use base64::Engine as _;
    let (name, data) = attachment(&ctx, &folder, uid, index).await?;
    if data.len() > MAX_PREVIEW_BYTES {
        return Err(AppError::Other(format!("Р¤Р°Р№Р» СЃР»РёС€РєРѕРј Р±РѕР»СЊС€РѕР№ РґР»СЏ РїСЂРѕСЃРјРѕС‚СЂР° ({} РњР‘) вЂ” СЃРѕС…СЂР°РЅРёС‚Рµ РµРіРѕ", data.len() / 1024 / 1024)));
    }
    Ok(AttachmentData { name, data: base64::engine::general_purpose::STANDARD.encode(data) })
}

#[tauri::command]
pub async fn create_folder(state: State<'_, AppState>, scope: MailScope, name: String) -> Result<()> {
    if name.trim().is_empty() || name.len() > 400 {
        return Err(AppError::Other("РќРµРєРѕСЂСЂРµРєС‚РЅРѕРµ РёРјСЏ РїР°РїРєРё".into()));
    }
    let ctx = state.mail_ctx(&scope).await?;
    with_ctx!(ctx, c => imap::create_folder(c, &name))
}

#[tauri::command]
pub async fn move_messages(state: State<'_, AppState>, scope: MailScope, folder: String, uids: Vec<u32>, target: String) -> Result<()> {
    let ctx = state.mail_ctx(&scope).await?;
    let queued = queue_first(&ctx).await? || match with_ctx!(ctx, c => imap::move_messages(c, &folder, &uids, &target)) {
        Ok(()) => false,
        Err(e) if queue_on(&ctx, &e).await => true,
        Err(e) => return Err(e),
    };
    if queued {
        let targets = targets(&ctx, &folder, &uids).await;
        state.mail_ctx(&scope).await?;
        enqueue(&ctx, Op::Move { folder: folder.clone(), targets, target: target.clone() }).await?;
    }
    if let Some(st) = local(&ctx).await {
        st.remove(&folder, &uids);
    }
    Ok(())
}

fn validate_delete(folder: &str, trash: Option<&str>, permanent: bool) -> Result<()> {
    match (trash, permanent) {
        (Some(t), false) if !t.trim().is_empty() && t != folder => Ok(()),
        (None, true) => Ok(()),
        _ => Err(AppError::Other("Проверьте папку назначения и подтвердите способ удаления".into())),
    }
}

/// Окончательное удаление требует отдельного явного намерения.
#[tauri::command]
pub async fn delete_messages(
    state: State<'_, AppState>,
    scope: MailScope,
    folder: String,
    uids: Vec<u32>,
    trash: Option<String>,
    permanent: bool,
) -> Result<imap::DeleteOutcome> {
    let ctx = state.mail_ctx(&scope).await?;
    validate_delete(&folder, trash.as_deref(), permanent)?;
    if uids.is_empty() {
        return Ok(imap::DeleteOutcome::Noop);
    }
    let direct: Option<imap::DeleteOutcome> = if queue_first(&ctx).await? {
        None
    } else {
        match with_ctx!(ctx, c => imap::delete_messages(c, &folder, &uids, trash.as_deref())) {
            Ok(p) => Some(p),
            Err(e) if queue_on(&ctx, &e).await => None,
            Err(e) => return Err(e),
        }
    };
    let outcome = match direct {
        Some(p) => p,
        None => {
            let targets = targets(&ctx, &folder, &uids).await;
            state.mail_ctx(&scope).await?;
            enqueue(&ctx, Op::Delete { folder: folder.clone(), targets, trash: trash.clone() }).await?;
            imap::DeleteOutcome::Queued
        }
    };
    if let Some(st) = local(&ctx).await {
        st.remove(&folder, &uids);
    }
    Ok(outcome)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedItem {
    pub(crate) account: String,
    pub(crate) label: String,
    pub(crate) active: bool,
    #[serde(flatten)]
    pub(crate) message: imap::MessageSummary,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedInbox {
    pub(crate) items: Vec<UnifiedItem>,
    /// РЈС‡С‘С‚РЅС‹Рµ Р·Р°РїРёСЃРё, РєРѕС‚РѕСЂС‹Рµ СЃРµР№С‡Р°СЃ РЅРµ РѕС‚РІРµС‚РёР»Рё.
    pub(crate) errors: Vec<String>,
}

/// РћР±С‰РёРµ В«Р’С…РѕРґСЏС‰РёРµВ»: РїРѕСЃР»РµРґРЅРёРµ РїРёСЃСЊРјР° РІСЃРµС… СѓС‡С‘С‚РЅС‹С… Р·Р°РїРёСЃРµР№, РЅРѕРІС‹Рµ СЃРІРµСЂС…Сѓ.
#[tauri::command]
pub async fn unified_inbox(app: AppHandle, state: State<'_, AppState>, limit: u32) -> Result<UnifiedInbox> {
    unified(&app, &state, imap::FolderRole::Inbox, limit).await
}

/// РћР±С‰Р°СЏ РїР°РїРєР° РЅРµСЃРєРѕР»СЊРєРёС… СѓС‡С‘С‚РЅС‹С… Р·Р°РїРёСЃРµР№ РїРѕ СЂРѕР»Рё: inbox, sent, drafts, archive,
/// junk, trash. РџРѕСЃР»РµРґРЅРёРµ РїРёСЃСЊРјР° РєР°Р¶РґРѕР№ СѓС‡С‘С‚РЅРѕР№ Р·Р°РїРёСЃРё, РЅРѕРІС‹Рµ СЃРІРµСЂС…Сѓ; Сѓ РєРѕРіРѕ
/// С‚Р°РєРѕР№ РїР°РїРєРё РЅРµС‚ вЂ” РїСЂРѕСЃС‚Рѕ Р±РµР· РїРёСЃРµРј.
#[tauri::command]
pub async fn unified_folder(app: AppHandle, state: State<'_, AppState>, role: String, limit: u32) -> Result<UnifiedInbox> {
    let role = imap::parse_role(&role).ok_or_else(|| AppError::Other("РќРµРёР·РІРµСЃС‚РЅР°СЏ РїР°РїРєР°".into()))?;
    unified(&app, &state, role, limit).await
}

pub(crate) async fn unified(app: &AppHandle, state: &AppState, role: imap::FolderRole, limit: u32) -> Result<UnifiedInbox> {
    let limit = limit.clamp(1, 100);
    let ctx = state.ctx().await?;
    let profile = ctx.profile().await;
    let active = ctx.key.clone();
    let mut items = Vec::new();
    let mut errors = Vec::new();
    if let Some(page) = with_ctx!(ctx, c => imap::role_messages(c, role, limit))? {
        items.extend(page.items.into_iter().map(|m| UnifiedItem { account: active.clone(), label: account_label(&profile), active: true, message: m }));
    }
    for s in other_accounts(app, state).await {
        let key = settings::account_key(&s);
        match on_other(state, &s, move |c| Box::pin(imap::role_messages(c, role, limit))).await {
            Ok(Some(page)) => items.extend(page.items.into_iter().map(|m| UnifiedItem { account: key.clone(), label: account_label(&s), active: false, message: m })),
            Ok(None) => {}
            Err(e) => errors.push(format!("{}: {e}", s.email())),
        }
    }
    let ts = |i: &UnifiedItem| i.message.date.as_deref().and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok()).map(|d| d.timestamp()).unwrap_or(0);
    items.sort_by_key(|i| std::cmp::Reverse(ts(i)));
    items.truncate(limit as usize * 2);
    state.mail_ctx(&ctx.scope).await?;
    Ok(UnifiedInbox { items, errors })
}

#[cfg(test)]
mod delete_tests {
    use super::validate_delete;

    #[test]
    fn missing_trash_does_not_imply_permanent_delete() {
        assert!(validate_delete("INBOX", Some("Trash"), false).is_ok());
        assert!(validate_delete("Trash", None, true).is_ok());
        assert!(validate_delete("INBOX", None, false).is_err());
        assert!(validate_delete("Trash", Some("Trash"), false).is_err());
        assert!(validate_delete("INBOX", Some(" "), false).is_err());
        assert!(validate_delete("INBOX", Some("Trash"), true).is_err());
    }
}
