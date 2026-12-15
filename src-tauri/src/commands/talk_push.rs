//! Уведомления Nextcloud. Сокет получает только одноразовый токен, никогда не пароль.
use super::*;
use futures::{SinkExt, StreamExt};
use tokio_tungstenite::{client_async_with_config, tungstenite::{protocol::WebSocketConfig, Message}, WebSocketStream};
use url::Url;

type Socket = WebSocketStream<tokio_native_tls::TlsStream<tokio::net::TcpStream>>;
struct Channel {
    owner: String,
    stream: Mutex<Option<Socket>>,
}
#[derive(Default)]
pub(super) struct Push(Mutex<Option<Arc<Channel>>>);

fn unavailable() -> AppError { AppError::Other("Нет соединения с notify_push".into()) }

fn endpoints(base: &Url, endpoints: &serde_json::Value) -> Option<(Url, Url)> {
    let parse = |k: &str| Url::parse(endpoints[k].as_str()?).ok();
    let pre = parse("pre_auth")?;
    let ws = parse("websocket")?;
    if base.scheme() != "https" || pre.origin() != base.origin() || ws.scheme() != "wss"
        || ws.host() != base.host() || ws.port_or_known_default() != base.port_or_known_default()
        || !pre.path().ends_with("/apps/notify_push/pre_auth")
        || [&pre, &ws].iter().any(|u| !u.username().is_empty() || u.password().is_some() || u.fragment().is_some() || u.query().is_some())
    { return None; }
    Some((pre, ws))
}

async fn connect(nc: &nextcloud::Nc) -> Result<Option<Socket>> {
    let (_, _, caps) = nc.ocs(reqwest::Method::GET, "ocs/v2.php/cloud/capabilities", &[], None, "Возможности Nextcloud").await?;
    let Some((pre, ws)) = endpoints(&nc.creds.base, &caps["capabilities"]["notify_push"]["endpoints"]) else { return Ok(None) };
    let host = ws.host_str().ok_or_else(unavailable)?;
    let tcp = tokio::net::TcpStream::connect((host, ws.port_or_known_default().ok_or_else(unavailable)?)).await.map_err(|_| unavailable())?;
    let tls = tokio_native_tls::TlsConnector::from(crate::tls::connector()?).connect(host, tcp).await.map_err(|_| unavailable())?;
    let config = WebSocketConfig::default().max_frame_size(Some(65536)).max_message_size(Some(65536));
    let (mut socket, _) = client_async_with_config(ws.as_str(), tls, Some(config)).await.map_err(|_| unavailable())?;
    let response = crate::tls::client_builder()?.redirect(reqwest::redirect::Policy::none()).build()
        .map_err(|_| unavailable())?.post(pre).basic_auth(&nc.creds.login, Some(&nc.creds.app_password))
        .header("OCS-APIRequest", "true").send().await.map_err(|_| unavailable())?;
    if !response.status().is_success() { return Err(unavailable()); }
    let token = crate::netio::text_limited(response, 512).await?;
    if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_graphic()) { return Err(unavailable()); }
    for value in [String::new(), token] {
        socket.send(Message::text(value)).await.map_err(|_| unavailable())?;
    }
    match socket.next().await {
        Some(Ok(Message::Text(msg))) if msg.as_str() == "authenticated" => Ok(Some(socket)),
        _ => Err(unavailable()),
    }
}

impl Push {
    pub async fn clear(&self) { self.0.lock().await.take(); }

    pub async fn wait(&self, nc: &nextcloud::Nc, owner: String, stop: bool) -> Result<&'static str> {
        let channel = {
            let mut slot = self.0.lock().await;
            if stop {
                if slot.as_ref().is_some_and(|s| s.owner == owner) { slot.take(); }
                return Ok("off");
            }
            if slot.as_ref().is_some_and(|s| s.owner != owner) { slot.take(); }
            slot.get_or_insert_with(|| Arc::new(Channel { owner, stream: Mutex::new(None) })).clone()
        };
        let mut guard = channel.stream.try_lock().map_err(|_| unavailable())?;
        let mut stream = match guard.take() {
            Some(s) => s,
            None => match tokio::time::timeout(Duration::from_secs(16), connect(nc)).await.map_err(|_| unavailable())?? {
                Some(s) => s,
                None => return Ok("off"),
            }
        };
        // Не держим IPC бесконечно, даже если на сервере нет новых событий.
        let result = tokio::time::timeout(Duration::from_secs(25), async {
            loop {
                match stream.next().await {
                    Some(Ok(Message::Text(msg))) if msg.as_str() == "notify_notification" => return Ok("changed"),
                    Some(Ok(Message::Ping(_))) => stream.flush().await.map_err(|_| unavailable())?,
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return Err(unavailable()),
                    _ => {}
                }
            }
        }).await.unwrap_or(Ok("idle"))?;
        *guard = Some(stream);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn push_only_same_server() {
        let base = Url::parse("https://nc.example.org/cloud/").unwrap();
        let mut endpoints_json = serde_json::json!({"pre_auth":"https://nc.example.org/cloud/index.php/apps/notify_push/pre_auth","websocket":"wss://nc.example.org/push/ws"});
        assert!(endpoints(&base, &endpoints_json).is_some());
        for bad in ["ws://nc.example.org/ws", "wss://other.example.org/ws", "wss://nc.example.org:123/ws"] {
            endpoints_json["websocket"] = bad.into();
            assert!(endpoints(&base, &endpoints_json).is_none());
        }
    }
}
