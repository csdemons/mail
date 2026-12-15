//! Внутренний signaling Talk v3. Сеансы участников и cookies не выходят в WebView.
use super::*;
use nextcloud::{seg, Nc, TALK_ROOM};
use reqwest::Method;
use serde_json::{json, Value};

const SIGNAL: &str = "ocs/v2.php/apps/spreed/api/v3/signaling";
type Peers = HashMap<String, String>;

struct Session {
    owner: String,
    token: String,
    client: Nc,
    sid: String,
    peers: Mutex<Peers>,
    names: Peers,
    publish: bool,
}
#[derive(Default)]
pub(super) struct Live {
    active: Mutex<Option<Arc<Session>>>,
    joining: Mutex<Option<String>>,
    pub push: talk_push::Push,
}
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Event {
    Join { token: String },
    Pull,
    Typing { active: bool },
    Leave,
    Watch,
    Stop,
}
fn unavailable() -> AppError { AppError::Other("Сеанс индикатора набора недоступен.".into()) }

fn participants(data: &Value, me: &str, sid: &str) -> Peers {
    data.as_array().into_iter().flatten().filter_map(|row| {
        let session = row["sessionId"].as_str()?;
        if session == sid || session.is_empty() || session == "0" || session.len() > 512 { return None; }
        let user = row["userId"].as_str().unwrap_or("");
        if !user.is_empty() && user == me { return None; }
        Some((session.to_owned(), user.to_owned()))
    }).take(256).collect()
}

fn updates(rows: &[Value], peers: &Peers, names: &Peers) -> Vec<Value> {
    rows.iter().filter(|row| row["type"] == "message").filter_map(|row| {
        let data = row["data"].as_str()?;
        if data.len() > 4096 { return None; }
        let msg = serde_json::from_str::<Value>(data).ok()?;
        let active = match msg["type"].as_str()? {
            "startedTyping" => true,
            "stoppedTyping" => false,
            _ => return None,
        };
        let from = msg["from"].as_str()?;
        let uid = peers.get(from)?;
        let name = names.get(uid).filter(|s| !s.is_empty()).unwrap_or(uid);
        Some(json!({"key":store::account_hash(from),"name":if name.is_empty() {"Участник"} else {name.as_str()},"active":active}))
    }).take(512).collect()
}

impl Session {
    async fn join(mut client: Nc, owner: String, token: String) -> Result<Option<Self>> {
        let (_, _, settings) = client.ocs(Method::GET, &format!("{SIGNAL}/settings"), &[("token", token.clone())], None, "Сигнализация Talk").await?;
        if settings["signalingMode"] != "internal" { return Ok(None); }
        let (_, _, caps) = client.ocs(Method::GET, "ocs/v2.php/cloud/capabilities", &[], None, "Настройки Talk").await?;
        // В Talk PRIVACY_PUBLIC = 0. Неизвестное значение не даёт разрешения на отправку.
        let publish = caps.pointer("/capabilities/spreed/config/chat/typing-privacy").and_then(Value::as_i64) == Some(0);
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes).map_err(|_| unavailable())?;
        let tab = bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("");
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-nextcloud-talk-session-tab-id", tab.parse().map_err(|_| unavailable())?);
        client.client = crate::tls::client_builder()?.default_headers(headers).cookie_store(true)
            .timeout(Duration::from_secs(45)).connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none()).build().map_err(|_| unavailable())?;
        let path = format!("{TALK_ROOM}/{}/participants/active", seg(&token));
        let (_, _, room) = client.ocs(Method::POST, &path, &[], Some(json!({"force":false})), "Вход в беседу").await?;
        let sid = room["sessionId"].as_str().filter(|s| !s.is_empty() && *s != "0").ok_or_else(unavailable)?.to_owned();
        let mut names = Peers::new();
        let mut peers = Peers::new();
        // Не ждём первого ответа long-poll, если набор начался сразу после открытия.
        let path = format!("{TALK_ROOM}/{}/participants", seg(&token));
        if let Ok((_, _, data)) = client.ocs(Method::GET, &path, &[], None, "Участники").await {
            for p in data.as_array().into_iter().flatten() {
                let uid = if p["actorType"] == "users" { p["actorId"].as_str().unwrap_or("") } else { "" };
                if !uid.is_empty() {
                    if uid == client.me { continue; }
                    names.insert(uid.to_owned(), nextcloud::text(&p["displayName"]));
                }
                for peer in p["sessionIds"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    if peer != sid && !peer.is_empty() && peer != "0" && peer.len() <= 512 && peers.len() < 256 {
                        peers.insert(peer.to_owned(), uid.to_owned());
                    }
                }
            }
        }
        Ok(Some(Self { owner, token, client, sid, peers: Mutex::new(peers), names, publish }))
    }

    async fn pull(&self) -> Result<Value> {
        let (_, _, data) = self.client.ocs(Method::GET, &format!("{SIGNAL}/{}", seg(&self.token)), &[], None, "События Talk").await?;
        let rows = data.as_array().ok_or_else(unavailable)?;
        let users = rows.iter().rev().find(|r| r["type"] == "usersInRoom").ok_or_else(unavailable)?;
        let peers = participants(&users["data"], &self.client.me, &self.sid);
        let events = updates(rows, &peers, &self.names);
        let online = peers.keys().map(|s| store::account_hash(s)).collect::<Vec<_>>();
        *self.peers.lock().await = peers;
        Ok(json!({"online":online,"events":events}))
    }

    async fn typing(&self, active: bool) -> Result<()> {
        if !self.publish { return Ok(()); }
        let kind = if active { "startedTyping" } else { "stoppedTyping" };
        let items: Vec<_> = self.peers.lock().await.keys().map(|to| {
            json!({"ev":"message","sessionId":self.sid,"fn":json!({"type":kind,"to":to}).to_string()})
        }).collect();
        if items.is_empty() { return Ok(()); }
        let body = json!({"messages":Value::Array(items).to_string()});
        self.client.ocs(Method::POST, &format!("{SIGNAL}/{}", seg(&self.token)), &[], Some(body), "Индикатор набора").await?;
        Ok(())
    }

    async fn leave(&self) {
        let path = format!("{TALK_ROOM}/{}/participants/active", seg(&self.token));
        let _ = self.client.ocs(Method::DELETE, &path, &[], None, "Выход из беседы").await;
    }
}

impl Live {
    pub async fn clear(&self) {
        self.joining.lock().await.take();
        self.active.lock().await.take();
        self.push.clear().await;
    }
    pub async fn event(&self, ctx: &AccountCtx, id: &str, owner: String, event: Event) -> Result<Value> {
        if owner.is_empty() || owner.len() > 96 { return Err(unavailable()); }
        let client = nc(ctx).await?;
        if talk_local::identity(&client.creds, &client.me) != id { return Err(AppError::NotLoggedIn); }
        match event {
            Event::Watch | Event::Stop => Ok(json!(self.push.wait(&client, owner, matches!(event, Event::Stop)).await?)),
            Event::Join { token } => {
                if token.is_empty() || token.len() > 128 { return Err(unavailable()); }
                *self.joining.lock().await = Some(owner.clone());
                let Some(session) = Session::join(client, owner.clone(), token).await? else { return Ok(json!(false)) };
                talk_local::current(ctx, id).await?;
                let mut joining = self.joining.lock().await;
                if joining.as_deref() != Some(&owner) {
                    drop(joining);
                    session.leave().await;
                    return Ok(json!(false));
                }
                joining.take();
                let prev = self.active.lock().await.replace(Arc::new(session));
                drop(joining);
                if let Some(old) = prev { tokio::spawn(async move { old.leave().await }); }
                Ok(json!(true))
            }
            Event::Leave => {
                let mut joining = self.joining.lock().await;
                if joining.as_ref() == Some(&owner) { joining.take(); }
                drop(joining);
                let session = {
                    let mut slot = self.active.lock().await;
                    if slot.as_ref().is_some_and(|s| s.owner == owner) { slot.take() } else { None }
                };
                if let Some(old) = session { old.leave().await; }
                Ok(Value::Null)
            }
            op => {
                let session = self.active.lock().await.clone().filter(|s| s.owner == owner).ok_or_else(unavailable)?;
                if let Event::Typing { active } = op {
                    session.typing(active).await?;
                    Ok(Value::Null)
                } else { session.pull().await }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_online_peers_and_known_signals() {
        let peers = participants(&json!([{"sessionId":"a","userId":"me"},{"sessionId":"b","userId":"bob"}]), "me", "a");
        let rows = ["a","b","unknown"].map(|s| json!({"type":"message","data":json!({"type":"startedTyping","from":s}).to_string()}));
        let events = updates(&rows, &peers, &Peers::new());
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["name"], "bob");
        assert_ne!(events[0]["key"], "b");
    }
}
