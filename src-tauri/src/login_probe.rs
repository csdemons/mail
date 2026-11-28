//! Проверка сервера **до входа**: DNS, TCP, TLS (обычный и только вшитыми корнями),
//! приветствие сервера и отпечаток сертификата. Пароль не нужен и не запрашивается —
//! поэтому диагностика доступна на экране входа, когда учётной записи ещё нет.
//!
//! Матрица двух рукопожатий отвечает на главный вопрос поддержки: сервер подписан
//! УЦ Минцифры (помогают вшитые корни), другим УЦ (нужен файл extra-ca.pem или установка
//! в ОС) или сертификат не принят вообще.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::error::{AppError, Result};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const READ_TIMEOUT: Duration = Duration::from_secs(8);

/// Проверка с ограничением по времени: команда не должна «висеть» на экране входа.
pub async fn probe(host: &str, port: u16, mode: &str) -> Result<String> {
    let host = clean_host(host)?;
    let mode = mode.to_string();
    let task = tokio::task::spawn_blocking(move || probe_blocking(&host, port, &mode));
    match tokio::time::timeout(Duration::from_secs(45), task).await {
        Ok(Ok(text)) => Ok(text),
        Ok(Err(e)) => Err(AppError::Other(format!("Проверка не выполнена: {e}"))),
        Err(_) => Ok("Проверка не уложилась в 45 секунд: сервер не отвечает.".into()),
    }
}

/// Имя хоста без схемы и пробелов; IPv6 приводится к виду `[::1]`.
pub(crate) fn clean_host(raw: &str) -> Result<String> {
    let host = raw.trim();
    if host.is_empty() {
        return Err(AppError::Other("Укажите сервер".into()));
    }
    if host.contains("://") || host.contains('/') || host.chars().any(char::is_whitespace) {
        return Err(AppError::Other("Нужно только имя сервера, без https:// и пути".into()));
    }
    if host.len() > 253 {
        return Err(AppError::Other("Слишком длинное имя сервера".into()));
    }
    if host.parse::<std::net::Ipv6Addr>().is_ok() && !host.starts_with('[') {
        return Ok(format!("[{host}]"));
    }
    Ok(host.to_string())
}

fn title(mode: &str) -> &'static str {
    match mode {
        "smtp" => "SMTP",
        "https" => "HTTPS",
        _ => "IMAP",
    }
}

/// Чистое объяснение по результатам двух рукопожатий — проверяется тестами.
pub(crate) fn verdict(system_ok: bool, bundled_ok: bool) -> &'static str {
    match (system_ok, bundled_ok) {
        (true, true) => "Доверие в порядке: сервер подписан УЦ из вшитого набора. Если вход не проходит — проверьте логин, пароль и имя сервера.",
        (true, false) => "Сервер подписан другим УЦ (публичным или корпоративным, установленным в системе). Вшитых корней недостаточно: если это внутренний УЦ организации, добавьте его файлом extra-ca.pem (см. руководство администратора).",
        (false, true) => "Сервер подписан УЦ Минцифры: доверие дают только вшитые корни. Значит нужна версия 0.47.0 или новее — в старых корней не было.",
        (false, false) => "Сертификат не принят ни системой, ни вшитыми корнями: неизвестный УЦ, истёкший срок или другое имя хоста. Ниже отпечаток сертификата — сверьте его с сертификатом сервера.",
    }
}

fn line(out: &mut String, text: impl AsRef<str>) {
    out.push_str(text.as_ref());
    out.push('\n');
}

fn tls_attempt(host: &str, addr: SocketAddr, connector: &native_tls::TlsConnector) -> std::result::Result<native_tls::TlsStream<TcpStream>, String> {
    let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| format!("TCP: {e}"))?;
    tcp.set_read_timeout(Some(READ_TIMEOUT)).ok();
    connector.connect(host, tcp).map_err(|e| e.to_string())
}

fn fingerprint(host: &str, addr: SocketAddr) -> Option<String> {
    // Только рукопожатие без проверки и сразу закрытие: серверу не отправляется ни одной
    // команды и ни одного байта данных. Нужно, чтобы показать отпечаток для сверки.
    let insecure = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .ok()?;
    let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    tcp.set_read_timeout(Some(READ_TIMEOUT)).ok();
    let stream = insecure.connect(host, tcp).ok()?;
    let cert = stream.peer_certificate().ok().flatten()?;
    let der = cert.to_der().ok()?;
    let digest = Sha256::digest(&der);
    let hex: String = digest.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
    Some(hex)
}

fn greeting(stream: &mut dyn Read, label: &str) -> Option<String> {
    let mut buf = [0u8; 512];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            Some(format!("{label}: {}", text.lines().next().unwrap_or("").trim()))
        }
        _ => None,
    }
}

fn probe_blocking(host: &str, port: u16, mode: &str) -> String {
    let mut out = String::new();
    line(&mut out, format!("Проверка {host}:{port} ({})", title(mode)));
    line(&mut out, format!("Вшитые корни: {}", crate::tls::roots_info()));

    // 1. DNS.
    let addrs: Vec<SocketAddr> = match (host, port).to_socket_addrs() {
        Ok(it) => it.collect(),
        Err(e) => {
            line(&mut out, format!("DNS: ошибка — {e}"));
            line(&mut out, "Вывод: имя сервера не разрешается. Проверьте адрес и сеть.");
            return out;
        }
    };
    if addrs.is_empty() {
        line(&mut out, "DNS: адреса не найдены");
        return out;
    }
    line(&mut out, format!("DNS: {} адрес(а), первый {}", addrs.len(), addrs[0]));
    let addr = addrs[0];

    // 2. TCP.
    let t0 = Instant::now();
    if let Err(e) = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
        line(&mut out, format!("TCP: не подключиться — {e}"));
        line(&mut out, "Вывод: порт закрыт или сервер недоступен. Проверьте порт и сеть/VPN.");
        return out;
    }
    line(&mut out, format!("TCP: подключено за {} мс", t0.elapsed().as_millis()));

    // 3. SMTP: 587 — STARTTLS, 465 — TLS сразу. IMAP и HTTPS — TLS сразу.
    if mode == "smtp" && port != 465 {
        match starttls(host, addr) {
            Ok(text) => line(&mut out, text),
            Err(e) => {
                line(&mut out, format!("STARTTLS: ошибка — {e}"));
                line(&mut out, "Вывод: сервер не предложил STARTTLS или прервал соединение.");
                return out;
            }
        }
    }

    // 4. Две рукопожатые проверки: системные+наши корни и только наши.
    let strict = match crate::tls::connector() {
        Ok(c) => c,
        Err(e) => {
            line(&mut out, format!("TLS: не удалось собрать проверку — {e}"));
            return out;
        }
    };
    let bundled = match crate::tls::connector_bundled_only() {
        Ok(c) => c,
        Err(e) => {
            line(&mut out, format!("TLS: не удалось собрать проверку вшитыми корнями — {e}"));
            return out;
        }
    };
    let strict_res = tls_attempt(host, addr, &strict);
    let bundled_res = tls_attempt(host, addr, &bundled);
    let system_ok = strict_res.is_ok();
    let bundled_ok = bundled_res.is_ok();
    match &strict_res {
        Ok(_) => line(&mut out, "TLS (системные + вшитые корни): ok"),
        Err(e) => line(&mut out, format!("TLS (системные + вшитые корни): ошибка — {e}")),
    }
    match &bundled_res {
        Ok(_) => line(&mut out, "TLS (только вшитые корни): ok"),
        Err(e) => line(&mut out, format!("TLS (только вшитые корни): ошибка — {e}")),
    }

    // 5. Приветствие протокола (если рукопожатие прошло).
    if let Ok(mut stream) = strict_res {
        if let Some(g) = greeting(&mut stream, "Приветствие") {
            line(&mut out, g);
        }
    }

    // 6. Отпечаток сертификата — полезен поддержке.
    if let Some(fp) = fingerprint(host, addr) {
        line(&mut out, format!("Сертификат SHA-256: {fp}"));
    }

    line(&mut out, "");
    line(&mut out, format!("Вывод: {}", verdict(system_ok, bundled_ok)));
    out
}

/// STARTTLS для SMTP (порт 587 и подобные): EHLO, STARTTLS, затем рукопожатие проверяет вызывающий.
fn starttls(host: &str, addr: SocketAddr) -> std::result::Result<String, String> {
    let mut tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(READ_TIMEOUT)).ok();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 512];
    let read_some = |tcp: &mut TcpStream, buf: &mut Vec<u8>, chunk: &mut [u8; 512]| -> std::result::Result<(), String> {
        match tcp.read(chunk) {
            Ok(n) if n > 0 => {
                buf.extend_from_slice(&chunk[..n]);
                Ok(())
            }
            Ok(_) => Err("сервер закрыл соединение".into()),
            Err(e) => Err(e.to_string()),
        }
    };
    read_some(&mut tcp, &mut buf, &mut chunk)?;
    let hello = String::from_utf8_lossy(&buf).lines().next().unwrap_or("").trim().to_string();
    tcp.write_all(format!("EHLO {host}\r\n").as_bytes()).map_err(|e| e.to_string())?;
    buf.clear();
    read_some(&mut tcp, &mut buf, &mut chunk)?;
    let ehlo = String::from_utf8_lossy(&buf).to_string();
    if !ehlo.to_ascii_uppercase().contains("STARTTLS") {
        return Err("сервер не предложил STARTTLS".into());
    }
    tcp.write_all(b"STARTTLS\r\n").map_err(|e| e.to_string())?;
    buf.clear();
    read_some(&mut tcp, &mut buf, &mut chunk)?;
    Ok(format!("STARTTLS: предложен, ответ «{hello}»"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_is_cleaned_and_validated() {
        assert_eq!(clean_host(" mail.example.ru ").unwrap(), "mail.example.ru");
        assert_eq!(clean_host("127.0.0.1").unwrap(), "127.0.0.1");
        assert_eq!(clean_host("::1").unwrap(), "[::1]");
        assert!(clean_host("").is_err());
        assert!(clean_host("https://mail.example.ru").is_err());
        assert!(clean_host("mail.example.ru/path").is_err());
        assert!(clean_host("майл пример").is_err());
        assert!(clean_host(&"a".repeat(300)).is_err());
    }

    #[test]
    fn verdicts_explain_all_four_cases() {
        assert!(verdict(true, true).contains("вшитого набора"));
        assert!(verdict(true, false).contains("extra-ca.pem"));
        assert!(verdict(false, true).contains("0.47.0"));
        assert!(verdict(false, false).contains("отпечаток"));
    }

    #[test]
    fn mode_titles() {
        assert_eq!(title("imap"), "IMAP");
        assert_eq!(title("smtp"), "SMTP");
        assert_eq!(title("https"), "HTTPS");
        assert_eq!(title("нечто"), "IMAP");
    }
}
