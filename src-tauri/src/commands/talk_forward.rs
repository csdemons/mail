//! Один вызов — одна операция публикации. Путь берём из Talk, а не из WebView.
use super::*;
use nextcloud::{clean_path, int, parse_message, seg, TALK_CHAT};
use reqwest::Method;
use serde_json::{json, Value};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    token: String,
    id: i64,
    author_id: String,
    text: String,
    files: Vec<String>,
    part: usize,
}

fn stale() -> AppError {
    AppError::Other("Сообщение или вложение изменилось либо недоступно. Обновите беседу.".into())
}

fn literal(s: &str) -> String {
    // Упоминание из исходной беседы не должно вызвать уведомление в другой.
    s.replace('@', "@\u{200b}")
}

fn checked(raw: &Value, src: &Source, me: &str) -> Result<nextcloud::TalkMessage> {
    let m = parse_message(raw, me);
    if m.id != src.id || m.author_id != src.author_id || m.text != src.text
        || m.files.iter().map(|f| &f.id).ne(src.files.iter())
        || m.deleted || m.system || m.expires != 0 || m.poll.is_some()
        || src.part >= m.files.len().max(1) || (m.files.is_empty() && m.text.trim().is_empty())
    { return Err(stale()); }
    Ok(m)
}

pub async fn send(ctx: &AccountCtx, id: &str, target: String, source: Option<Source>, comment: String) -> Result<Value> {
    if target.is_empty() || target.len() > 128 { return Err(stale()); }
    let client = nc(ctx).await?;
    if talk_local::identity(&client.creds, &client.me) != id { return Err(AppError::NotLoggedIn); }
    let mut body = if let Some(src) = source {
        if src.id <= 0 || src.token.is_empty() || src.token.len() > 128 { return Err(stale()); }
        let query = [("lookIntoFuture","0".into()), ("includeLastKnown","1".into()), ("limit","1".into()),
            ("lastKnownMessageId",src.id.to_string()), ("setReadMarker","0".into()), ("markNotificationsAsRead","0".into())];
        let (_, _, rows) = client.ocs(Method::GET, &format!("{TALK_CHAT}{}",seg(&src.token)), &query, None, "Исходное сообщение").await?;
        let raw = rows.as_array().and_then(|a| a.iter().find(|r| int(&r["id"]) == src.id)).ok_or_else(stale)?;
        let m = checked(raw, &src, &client.me)?;
        let label = literal(&format!("↪ {}:\n{}", m.author, m.text));
        if let Some(file) = m.files.get(src.part) {
            let path = clean_path(file.path.as_deref().ok_or_else(stale)?)?;
            let fid = file.id.parse::<i64>().map_err(|_| stale())?;
            if path == "/" || fid <= 0 || client.file_id(&path).await? != fid { return Err(stale()); }
            let meta = json!({"messageType":if m.voice {"voice-message"} else {"comment"}, "caption":label.trim()});
            json!({"shareType":10,"shareWith":target,"permissions":1,"path":path,"talkMetaData":meta.to_string()})
        } else { json!({"message":label}) }
    } else {
        if comment.trim().is_empty() || comment.chars().count() > 1000 { return Err(stale()); }
        json!({"message":comment.trim()})
    };
    talk_local::current(ctx, id).await?;
    let share = body.get("shareType").is_some();
    let path = if share { "ocs/v2.php/apps/files_sharing/api/v1/shares".to_owned() } else { format!("{TALK_CHAT}{}", seg(&target)) };
    let mut random = [0u8; 32];
    getrandom::getrandom(&mut random).map_err(|_| stale())?;
    body["referenceId"] = Value::String(random.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(""));
    let (_, _, data) = client.ocs(Method::POST, &path, &[], Some(body), "Пересылка").await?;
    if int(&data["id"]) <= 0 { return Err(AppError::Other("Нет подтверждения от Nextcloud. Проверьте беседу.".into())); }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_server_message_before_publication() {
        let src = Source { token:"room".into(),id:9,author_id:"u".into(),text:"test".into(),files:vec![],part:0 };
        let mut raw = json!({"id":9,"actorId":"u","message":"test","messageType":"comment"});
        assert!(checked(&raw, &src, "me").is_ok());
        raw["message"] = "changed".into();
        assert!(checked(&raw, &src, "me").is_err());
        raw["message"] = "test".into();
        raw["messageType"] = "comment_deleted".into();
        assert!(checked(&raw, &src, "me").is_err());
        assert!(!literal("@all").contains("@all"));
    }
}
