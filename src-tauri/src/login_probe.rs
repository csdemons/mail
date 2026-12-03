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
/// Системная TLS-библиотека не смогла разобрать сертификат сервера: обычно это
/// ГОСТ-сертификат (ГОСТ TLS) — такие ключи не поддерживают SecureTransport/Schannel/OpenSSL.
pub(crate) fn is_cert_format_error(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    ["bad certificate format", "unknown format", "unsupported certificate", "wrong certificate"]
        .iter()
        .any(|needle| m.contains(needle))
}

pub(crate) fn verdict(system_ok: bool, bundled_ok: bool, format_issue: bool) -> &'static str {
    if format_issue {
        return "Сертификат сервера не читается TLS-библиотекой системы — это не про доверие, и установка корней не поможет. Частые причины: ГОСТ-сертификат (ГОСТ TLS) либо нестандартное кодирование полей имени в сертификате. Пришлите отчёт диагностики и вывод «openssl s_client -showcerts» — по коду ошибки и цепочке видно точную причину.";
    }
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
    // Debug содержит код ошибки (на macOS — OSStatus): по нему видно, это разбор
    // сертификата, имя хоста, срок или что-то ещё.
    connector.connect(host, tcp).map_err(|e| format!("{e} [{e:?}]"))
}

/// Сведения о сертификате сервера: кому выдан, кем, на какой срок и какие имена.
/// Рукопожатие идёт без проверки и сразу закрывается: серверу не отправляется ни одной
/// команды и ни одного байта данных. Нужно, чтобы показать данные для сверки.
fn cert_report(host: &str, addr: SocketAddr) -> Option<Vec<String>> {
    let insecure = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .ok()?;
    let tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    tcp.set_read_timeout(Some(READ_TIMEOUT)).ok();
    let stream = insecure.connect(host, tcp).ok()?;
    let cert = stream.peer_certificate().ok().flatten()?;
    let der = cert.to_der().ok()?;
    let mut out = cert_lines(&der)?;
    let digest = Sha256::digest(&der);
    let hex: String = digest.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
    out.push(format!("SHA-256: {hex}"));
    Some(out)
}

/// Разбор DER сертификата: строки для отчёта. Предупреждение про срок больше 398 дней —
/// с оговоркой: Apple ограничивает так сертификаты от предустановленных корней, а корни,
/// добавленные пользователем или администратором, из этого требования исключены.
pub(crate) fn cert_lines(der: &[u8]) -> Option<Vec<String>> {
    use x509_parser::prelude::*;
    let (_, cert) = X509Certificate::from_der(der).ok()?;
    let nb = cert.validity().not_before.to_datetime();
    let na = cert.validity().not_after.to_datetime();
    let days = (na - nb).whole_days();
    let date = |t: &::time::OffsetDateTime| format!("{:04}-{:02}-{:02}", t.year(), u8::from(t.month()), t.day());
    let mut out = vec![
        format!("Сертификат: {}", cert.subject()),
        format!("Издатель: {}", cert.issuer()),
        format!("Срок: {} — {} ({} дней)", date(&nb), date(&na), days),
    ];
    let mut names = Vec::new();
    if let Ok(Some(san)) = cert.subject_alternative_name() {
        for gn in &san.value.general_names {
            match gn {
                GeneralName::DNSName(d) => names.push((*d).to_string()),
                GeneralName::IPAddress(bytes) => {
                    let ip = match bytes.len() {
                        4 => Some(std::net::IpAddr::from([bytes[0], bytes[1], bytes[2], bytes[3]])),
                        16 => {
                            let mut octets = [0u8; 16];
                            octets.copy_from_slice(bytes);
                            Some(std::net::IpAddr::from(octets))
                        }
                        _ => None,
                    };
                    if let Some(ip) = ip {
                        names.push(ip.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    if !names.is_empty() {
        out.push(format!("Имена: {}", names.join(", ")));
    }
    let now = ::time::OffsetDateTime::now_utc();
    if na < now {
        out.push("Внимание: сертификат истёк.".into());
    } else if days > 398 {
        out.push(format!(
            "Срок {} дней. Apple ограничивает 398 днями сертификаты, выпущенные предустановленными доверенными корнями; на корни, добавленные пользователем или администратором, это ограничение не распространяется (Apple Support, «Requirements for trusted certificates»). Если сервер подписан таким добавленным корнем, причина ошибки, скорее всего, другая.",
            days
        ));
    }
    Some(out)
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

    // 3. SMTP: 587 — STARTTLS на том же соединении после EHLO; 465 — TLS сразу.
    let smtp_starttls = mode == "smtp" && port != 465;
    if smtp_starttls {
        line(&mut out, "SMTP: проверяется STARTTLS — рукопожатие на том же соединении после EHLO");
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
    let attempt = |connector: &native_tls::TlsConnector| {
        if smtp_starttls {
            smtp_starttls_handshake(host, addr, connector)
        } else {
            tls_attempt(host, addr, connector)
        }
    };
    let strict_res = attempt(&strict);
    let bundled_res = attempt(&bundled);
    let system_ok = strict_res.is_ok();
    let bundled_ok = bundled_res.is_ok();
    // Обе попытки не смогли разобрать сам сертификат — это не про доверие.
    let format_issue = match (&strict_res, &bundled_res) {
        (Err(a), Err(b)) => is_cert_format_error(a) && is_cert_format_error(b),
        _ => false,
    };
    match &strict_res {
        Ok(_) => line(&mut out, "TLS (системные + вшитые корни): ok"),
        Err(e) => line(&mut out, format!("TLS (системные + вшитые корни): ошибка — {e}")),
    }
    match &bundled_res {
        Ok(_) => line(&mut out, "TLS (только вшитые корни): ok"),
        Err(e) => line(&mut out, format!("TLS (только вшитые корни): ошибка — {e}")),
    }

    if format_issue {
        line(&mut out, "Примечание: TLS-библиотека не смогла прочитать сертификат сервера. Это не про доверие к УЦ: добавление корня не помогает. Причина — формат сертификата (ГОСТ или нестандартная кодировка полей имени).");
    }

    // 5. Приветствие протокола (если рукопожатие прошло).
    if !smtp_starttls {
        if let Ok(mut stream) = strict_res {
            if let Some(g) = greeting(&mut stream, "Приветствие") {
                line(&mut out, g);
            }
        }
    }

    // 6. Отпечаток сертификата — полезен поддержке.
    match cert_report(host, addr) {
        Some(lines) => {
            for text in lines {
                line(&mut out, text);
            }
        }
        None if format_issue => line(&mut out, "Отпечаток недоступен: сертификат сервера не читается TLS-библиотекой."),
        None => {}
    }

    line(&mut out, "");
    line(&mut out, format!("Вывод: {}", verdict(system_ok, bundled_ok, format_issue)));
    out
}

/// STARTTLS для SMTP (порт 587 и подобные): EHLO, STARTTLS, затем рукопожатие проверяет вызывающий.
/// Ответ SMTP целиком: строки «250-…» до последней «250 …».
fn read_smtp_reply(tcp: &mut TcpStream) -> std::result::Result<String, String> {
    let mut all = String::new();
    loop {
        let mut line = String::new();
        let mut byte = [0u8; 1];
        loop {
            match tcp.read(&mut byte) {
                Ok(0) => return Err("сервер закрыл соединение".into()),
                Ok(_) => {
                    line.push(byte[0] as char);
                    if line.ends_with("\r\n") { break }
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        let last = line.as_bytes().get(3) == Some(&b' ');
        all.push_str(&line);
        if last { break }
    }
    Ok(all)
}

/// SMTP с STARTTLS: EHLO, STARTTLS и проверяемое TLS-рукопожатие **на том же соединении**.
/// На новом TCP-соединении сервер ждёт открытый текст и не начнёт TLS — проверка была бы ложной.
fn smtp_starttls_handshake(
    host: &str,
    addr: SocketAddr,
    connector: &native_tls::TlsConnector,
) -> std::result::Result<native_tls::TlsStream<TcpStream>, String> {
    let mut tcp = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|e| format!("TCP: {e}"))?;
    tcp.set_read_timeout(Some(READ_TIMEOUT)).ok();
    let hello = read_smtp_reply(&mut tcp)?;
    if !hello.starts_with("220") {
        return Err(format!("SMTP: сервер поздоровался «{}»", hello.lines().next().unwrap_or("").trim()));
    }
    tcp.write_all(format!("EHLO {host}\r\n").as_bytes()).map_err(|e| e.to_string())?;
    let ehlo = read_smtp_reply(&mut tcp)?;
    if !ehlo.to_ascii_uppercase().contains("STARTTLS") {
        return Err("EHLO: сервер не предложил STARTTLS".into());
    }
    tcp.write_all(b"STARTTLS\r\n").map_err(|e| e.to_string())?;
    let ready = read_smtp_reply(&mut tcp)?;
    if !ready.starts_with("220") {
        return Err(format!("STARTTLS: сервер ответил «{}»", ready.lines().next().unwrap_or("").trim()));
    }
    connector.connect(host, tcp).map_err(|e| format!("{e} [{e:?}]"))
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
        assert!(verdict(true, true, false).contains("вшитого набора"));
        assert!(verdict(true, false, false).contains("extra-ca.pem"));
        assert!(verdict(false, true, false).contains("0.47.0"));
        assert!(verdict(false, false, false).contains("отпечаток"));
    }

    #[test]
    fn unreadable_certificate_is_explained() {
        assert!(is_cert_format_error("bad certificate format"));
        assert!(is_cert_format_error("Unknown format in import."));
        assert!(!is_cert_format_error("certificate has expired"));

        let text = verdict(false, false, true);
        assert!(text.contains("не про доверие"), "{text}");
        assert!(text.contains("openssl"), "{text}");
        assert!(!text.contains("отпечаток"), "{text}");
    }

    fn make_cert(days: i64, cn: &str) -> Vec<u8> {
        use rcgen::{CertificateParams, DnType, KeyPair};
        let now = time::OffsetDateTime::now_utc();
        let mut params = CertificateParams::new(vec![cn.to_string()]).expect("params");
        params.distinguished_name.push(DnType::CommonName, cn);
        params.not_before = now - time::Duration::days(1);
        params.not_after = now + time::Duration::days(days);
        let key = KeyPair::generate().expect("key");
        params.self_signed(&key).expect("cert").der().as_ref().to_vec()
    }

    #[test]
    fn certificate_details_are_parsed() {
        let lines = cert_lines(&make_cert(90, "*.nrcki.ru")).expect("parse");
        let text = lines.join("\n");
        assert!(text.contains("Сертификат:"), "{text}");
        assert!(text.contains("Издатель:"), "{text}");
        assert!(text.contains("*.nrcki.ru"), "{text}");
        assert!(text.contains("дней"), "{text}");
    }

    #[test]
    fn long_validity_warns_about_macos() {
        let lines = cert_lines(&make_cert(800, "mail.nrcki.ru")).expect("parse");
        let text = lines.join("\n");
        assert!(text.contains("398"), "{text}");
        assert!(text.contains("предустановленными"), "{text}");
        assert!(text.contains("не распространяется"), "{text}");
        assert!(!text.contains("macOS не принимает"), "формулировка не должна быть категоричной: {text}");
        // Обычный срок — без предупреждения.
        let ok = cert_lines(&make_cert(90, "mail.nrcki.ru")).expect("parse").join("\n");
        assert!(!ok.contains("398"), "{ok}");
    }

    #[test]
    fn mode_titles() {
        assert_eq!(title("imap"), "IMAP");
        assert_eq!(title("smtp"), "SMTP");
        assert_eq!(title("https"), "HTTPS");
        assert_eq!(title("нечто"), "IMAP");
    }

    fn pem_der(pem: &[u8]) -> Vec<u8> {
        use base64::Engine as _;
        let text = String::from_utf8_lossy(pem);
        let body: String = text.lines().filter(|l| !l.starts_with("-----")).collect();
        base64::engine::general_purpose::STANDARD.decode(body).expect("PEM")
    }

    #[test]
    fn parses_certificate_with_legacy_dn_and_critical_extension() {
        // Тестовый сертификат собран с string_mask=nombstr: организация в DN записана
        // TeletexString, плюс неизвестное критическое расширение 1.2.3.4.5 — как в
        // сертификатах, на которых спотыкается строгий парсер macOS.
        let der = pem_der(include_bytes!("../certs/test/t61-server.pem"));
        let lines = cert_lines(&der).expect("сертификат с TeletexString должен разбираться");
        let text = lines.join("\n");
        assert!(text.contains("Сертификат:"), "{text}");
        assert!(text.contains("test-t61.local"), "{text}");
        assert!(text.contains("Срок:"), "{text}");
        assert!(text.contains("398"), "{text}");
        assert!(!text.contains("macOS не принимает"), "{text}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn starttls_handshake_runs_on_the_same_connection() {
        // Регрессия: раньше STARTTLS отправлялся в одном соединении, а TLS начинался
        // в новом — на реальном submission-сервере это ложная ошибка.
        use std::io::Write as _;
        use std::net::TcpListener;
        let srv = include_bytes!("../certs/test/t61-server.pem");
        let key = include_bytes!("../certs/test/t61-server-key.pem");
        let identity = native_tls::Identity::from_pkcs8(srv, key).expect("identity");
        let acceptor = native_tls::TlsAcceptor::new(identity).expect("acceptor");
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().expect("accept");
            let read_line = |sock: &mut TcpStream| {
                let mut line = String::new();
                let mut b = [0u8; 1];
                loop {
                    match sock.read(&mut b) {
                        Ok(0) => break,
                        Ok(_) => {
                            line.push(b[0] as char);
                            if line.ends_with("\r\n") { break }
                        }
                        Err(_) => break,
                    }
                }
                line
            };
            sock.write_all(b"220 test ESMTP\r\n").expect("greeting");
            let _ = read_line(&mut sock);
            sock.write_all(b"250-test\r\n250-STARTTLS\r\n250 OK\r\n").expect("ehlo");
            let _ = read_line(&mut sock);
            sock.write_all(b"220 ready\r\n").expect("starttls");
            let _ = acceptor.accept(sock).expect("TLS на том же соединении");
        });
        // Проверяется переиспользование соединения, а не доверие: у тестового
        // сертификата есть критическое неизвестное расширение, которое клиент
        // обязан отвергнуть при обычной проверке.
        let connector = native_tls::TlsConnector::builder()
            .danger_accept_invalid_certs(true)
            .build()
            .expect("connector");
        let stream = smtp_starttls_handshake("test-t61.local", addr, &connector)
            .expect("STARTTLS должен пройти на том же соединении");
        drop(stream);
        server.join().expect("server");
    }
}
