//! Локальная работа Talk. Все операции связаны с MailScope и точной учётной записью Nextcloud.
use super::*;
use crate::store::chat_store::{Draft, Phase};
use serde_json::{json, Value};
use std::collections::HashSet;

pub(super) fn identity(c: &nextcloud::NcCreds, uid: &str) -> String {
    store::account_hash(&format!("{}\0{}\0{}", c.base, c.login, uid))
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Action {
    Live { owner: String, event: talk_live::Event },
    Forward { target: String, source: Option<talk_forward::Source>, comment: String },
    Organizer,
    Organize { token: String, folder: String, marks: Vec<i64> },
    List,
    Rooms,
    Open { token: String },
    Draft { token: String, draft: Draft },
    Submit { token: String, text: String, reply_to: Option<i64>, silent: bool },
    Resolve { id: String, retry: bool },
    Flush,
}

async fn disk<R: Send + 'static>(f: impl FnOnce() -> Result<R> + Send + 'static) -> Result<R> {
    tokio::task::spawn_blocking(f).await.map_err(|_| AppError::Other("Ошибка хранилища чата.".into()))?
}

async fn storage(ctx: &AccountCtx) -> Option<Arc<store::Store>> {
    if ctx.is_closed() || !crate::policy::load().local_store() { return None; }
    local(ctx).await.filter(|s| s.chat_enabled())
}

pub(super) async fn current(ctx: &AccountCtx, id: &str) -> Result<()> {
    if !ctx.is_closed() && ctx.nc.lock().await.as_ref().is_some_and(|(c, uid)| identity(c, uid) == id) {
        Ok(())
    } else { Err(AppError::NotLoggedIn) }
}

pub(super) async fn save_rooms(ctx: &AccountCtx, client: &nextcloud::Nc, rooms: &[nextcloud::TalkRoom]) {
    let Some(st) = storage(ctx).await else { return };
    let id = identity(&client.creds, &client.me);
    let list = rooms.iter().filter(|r| !r.sensitive && r.message_expiration == 0)
        .map(|r| json!(r)).collect();
    if disk(move || st.chat_cache(&id, true, |c| c.rooms(list))).await.is_err() {
        log::warn!("Talk: room cache unavailable");
    }
}

pub(super) async fn save_page(ctx: &AccountCtx, client: &nextcloud::Nc, token: &str, page: &nextcloud::TalkChunk, reset: bool) {
    if !reset && page.messages.is_empty() { return; }
    let Some(st) = storage(ctx).await else { return };
    let id = identity(&client.creds, &client.me);
    let token = token.to_owned();
    let messages = page.messages.iter().map(|m| json!(m)).collect();
    let refs: HashSet<_> = page.messages.iter().filter(|m| m.own && m.id > 0 && !m.reference_id.is_empty())
        .map(|m| m.reference_id.clone()).collect();
    if disk(move || {
        if !refs.is_empty() {
            let ack = |i: &store::chat_store::Outgoing| i.token == token && refs.contains(&i.id)
                && matches!(i.phase, Phase::Sending | Phase::Uncertain);
            if st.chat_read(&id, |d| d.items.iter().any(ack))? {
                st.chat_edit(&id, |d| { d.items.retain(|i| !ack(i)); Ok(()) })?;
            }
        }
        st.chat_cache(&id, true, |c| c.update(&token, messages, reset))
    }).await.is_err() { log::warn!("Talk: history cache unavailable"); }
}

async fn flush(ctx: &AccountCtx, st: Arc<store::Store>, id: String) -> Result<Value> {
    let (s, key) = (st.clone(), id.clone());
    let (_executor, waiting) = disk(move || {
        let guard = s.chat_executor()?;
        let (interrupted, waiting) = s.chat_read(&key, |d| (
            d.items.iter().any(|i| i.phase == Phase::Sending),
            d.items.iter().any(|i| i.phase == Phase::Waiting),
        ))?;
        if interrupted { s.chat_edit(&key, |d| { d.recover(); Ok(()) })?; }
        Ok((guard, waiting))
    }).await?;
    if !waiting { return Ok(Value::Null); }
    let client = nc(ctx).await?;
    if identity(&client.creds, &client.me) != id { return Err(AppError::NotLoggedIn); }
    // До POST можно безопасно ждать связи. Не передаём накопленное в закрытую,
    // удалённую, конфиденциальную беседу или беседу с истечением срока сообщений.
    let rooms = client.talk_rooms().await?;
    save_rooms(ctx, &client, &rooms).await;
    let allowed: Arc<HashSet<_>> = Arc::new(rooms.into_iter()
        .filter(|r| !r.read_only && !r.sensitive && r.message_expiration == 0)
        .map(|r| r.token).collect());
    let references = client.talk_features().await.is_ok_and(|f| f.references);
    for _ in 0..16 {
        current(ctx, &id).await?;
        if st.is_closed() || !crate::policy::load().local_store() { break; }
        let (s, key, permitted) = (st.clone(), id.clone(), allowed.clone());
        let next = disk(move || {
            if !s.chat_read(&key, |d| d.items.iter().any(|i| i.phase == Phase::Waiting))? {
                return Ok(None);
            }
            s.chat_edit(&key, |d| Ok(d.prepare(&permitted)))
        }).await?;
        let Some(item) = next else { break };
        current(ctx, &id).await?;
        if st.is_closed() { return Err(AppError::NotLoggedIn); }
        let confirmed = client.post_outgoing(&item, references).await.is_ok();
        let (s, key) = (st.clone(), id.clone());
        disk(move || s.chat_edit(&key, |d| { d.finish(&item.id, confirmed); Ok(()) })).await?;
        if !confirmed { break; }
    }
    Ok(Value::Null)
}

#[tauri::command]
pub async fn talk_local(state: State<'_, AppState>, scope: MailScope, chat_id: String, action: Action) -> Result<Value> {
    let ctx = state.mail_ctx(&scope).await?;
    current(&ctx, &chat_id).await?;
    // Сетевые действия работают и при запрете локального хранилища.
    let action = match action {
        Action::Live { owner, event } => {
            let value = ctx.talk_live.event(&ctx, &chat_id, owner, event).await?;
            current(&ctx, &chat_id).await?;
            return Ok(value);
        }
        Action::Forward { target, source, comment } => {
            let value = talk_forward::send(&ctx, &chat_id, target, source, comment).await?;
            current(&ctx, &chat_id).await?;
            return Ok(value);
        }
        local => local,
    };
    let Some(st) = storage(&ctx).await else {
        return match action {
            Action::Organizer | Action::List | Action::Rooms | Action::Open { .. } => Ok(Value::Null),
            _ => Err(AppError::Other("Локальное хранение чата недоступно.".into())),
        };
    };
    let id = chat_id.clone();
    let result = if matches!(action, Action::Flush) {
        flush(&ctx, st, id).await?
    } else {
        disk(move || match action {
            Action::Organizer => st.chat_read(&id, |d| json!(d.organizer)),
            Action::Organize { token, folder, marks } => {
                if token.is_empty() || token.len() > 256 || folder.chars().count() > 48
                    || folder.chars().any(char::is_control) || marks.len() > 100
                    || marks.iter().any(|m| *m <= 0)
                    || !st.chat_cache(&id, false, |c| c.allowed(&token))? {
                    return Err(AppError::Other("Настройки беседы недоступны на устройстве.".into()));
                }
                st.chat_edit(&id, |d| {
                    if folder.is_empty() && marks.is_empty() {
                        d.organizer.remove(&token);
                    } else {
                        d.organizer.insert(token, (folder, marks));
                    }
                    if serde_json::to_vec(&d.organizer).map_err(|_| AppError::Other("Ошибка записи".into()))?.len() > 262144 {
                        return Err(AppError::Other("Слишком много закладок".into()));
                    }
                    Ok(Value::Null)
                })
            }
            Action::List => st.chat_read(&id, |d| json!({"items": d.items, "drafts": d.drafts.len()})),
            Action::Rooms => st.chat_cache(&id, false, |c| json!(c.rooms)),
            Action::Open { token } => {
                let (allowed, messages) = st.chat_cache(&id, false, |c| (c.allowed(&token), json!(c.page(&token))))?;
                if !allowed { return Ok(Value::Null); }
                st.chat_read(&id, |d| json!({"draft":d.drafts.get(&token), "messages":messages}))
            }
            Action::Draft { token, draft } => {
                if !draft.text.is_empty() && !st.chat_cache(&id, false, |c| c.available(&token))? {
                    return Err(AppError::Other("Черновики этой беседы недоступны на устройстве.".into()));
                }
                st.chat_edit(&id, |d| { d.draft(token, draft)?; Ok(Value::Null) })
            }
            Action::Submit { token, text, reply_to, silent } => {
                if !st.chat_cache(&id, false, |c| c.available(&token))? {
                    return Err(AppError::Other("Обновите список бесед и проверьте доступ к чату.".into()));
                }
                st.chat_edit(&id, |d| {
                    d.submit(token, text, reply_to, silent)?;
                    Ok(json!(d.items))
                })
            }
            Action::Resolve { id: target, retry } => st.chat_edit(&id, |d| {
                d.resolve(&target, retry)?;
                Ok(json!(d.items))
            }),
            Action::Live { .. } | Action::Forward { .. } | Action::Flush => unreachable!(),
        }).await?
    };
    current(&ctx, &chat_id).await?;
    Ok(result)
}
