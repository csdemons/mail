//! Доверие к сертификатам серверов: системное хранилище плюс корни, вшитые в программу
//! (УЦ Минцифры), плюс файл, который администратор может положить рядом с политикой.
//!
//! Корни добавляются только клиентам, которые ходят на серверы из настроек: IMAP, SMTP,
//! CalDAV/CardDAV, EWS, SOGo, Nextcloud и автообнаружение. Проверка обновлений и загрузка
//! картинок или ссылок из писем остаются на системном хранилище: вшитый УЦ не должен
//! давать возможности подменить обновление программы или запрос к произвольному адресу.

use std::path::PathBuf;

use base64::Engine as _;

use crate::error::{AppError, Result};

/// Вшитые корни. Файл может быть пустым или содержать только комментарии — тогда
/// программа доверяет только системному хранилищу.
const EXTRA_CA: &str = include_str!("../certs/extra-ca.pem");

/// Разобрать PEM: в одном файле может быть несколько сертификатов. Комментарии, пустые
/// строки и блоки, которые не декодируются, пропускаются — файл не должен ломать запуск.
pub fn parse_pem(pem: &str) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut body = String::new();
    let mut inside = false;
    for line in pem.lines() {
        let line = line.trim();
        if line.starts_with("-----BEGIN") {
            inside = true;
            body.clear();
        } else if line.starts_with("-----END") {
            if inside {
                let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
                match base64::engine::general_purpose::STANDARD.decode(compact) {
                    Ok(der) if !der.is_empty() => out.push(der),
                    _ => log::warn!("certs/extra-ca.pem: блок сертификата пропущен — не читается"),
                }
            }
            inside = false;
            body.clear();
        } else if inside && !line.is_empty() && !line.starts_with('#') {
            body.push_str(line);
        }
    }
    out
}

/// Откуда администратор может добавить свой корневой сертификат без пересборки программы.
/// Файл читается при запуске; после замены нужен перезапуск.
fn external_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Some(dir) = std::env::var_os("ProgramData") {
            out.push(PathBuf::from(dir).join("RRCKI Mail").join("extra-ca.pem"));
        }
    } else if cfg!(target_os = "macos") {
        out.push(PathBuf::from("/Library/Application Support/ru.rrcki.mail/extra-ca.pem"));
    } else {
        out.push(PathBuf::from("/etc/rrcki-mail/extra-ca.pem"));
    }
    out
}

/// Корни из файлов администратора: нечитаемые и битые блоки пропускаются.
fn der_from_paths(paths: &[PathBuf]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let parsed = parse_pem(&text);
        if parsed.is_empty() {
            log::warn!("{}: корневые сертификаты не найдены", path.display());
            continue;
        }
        log::info!("{}: добавлено корневых сертификатов {}", path.display(), parsed.len());
        out.extend(parsed);
    }
    out
}

/// DER вшитых корней: разбираются один раз на процесс.
fn bundled_der() -> &'static [Vec<u8>] {
    static DER: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    DER.get_or_init(|| parse_pem(EXTRA_CA))
}

/// DER корней из файла администратора: тоже один раз на процесс (перезапуск — перечитать).
fn external_der() -> &'static [Vec<u8>] {
    static DER: std::sync::OnceLock<Vec<Vec<u8>>> = std::sync::OnceLock::new();
    DER.get_or_init(|| der_from_paths(&external_paths()))
}

/// Все дополнительные корни: вшитые плюс файл администратора, без повторов.
fn all_der() -> Vec<Vec<u8>> {
    let mut out = bundled_der().to_vec();
    for der in external_der() {
        if !out.contains(der) {
            out.push(der.clone());
        }
    }
    out
}

/// Строка для диагностики: сколько корней вшито и добавлено из файла.
pub fn roots_info() -> String {
    let bundled = bundled_der().len();
    let external = external_der().len();
    let files: Vec<String> = external_paths()
        .into_iter()
        .filter(|p| p.exists())
        .map(|p| p.display().to_string())
        .collect();
    let mut s = format!("вшитых {bundled}");
    if external > 0 {
        s.push_str(&format!("; из файла {external}"));
    }
    if let Some(path) = files.first() {
        s.push_str(&format!(" ({path})"));
    } else if external == 0 {
        s.push_str(&format!("; файла {} нет", external_paths()[0].display()));
    }
    s
}

fn native_roots() -> Result<Vec<native_tls::Certificate>> {
    certs_from(&all_der())
}

/// Сертификаты только вшитых корней — для диагностики «подписан ли сервер нашим УЦ».
fn bundled_roots() -> Result<Vec<native_tls::Certificate>> {
    certs_from(bundled_der())
}

fn certs_from(ders: &[Vec<u8>]) -> Result<Vec<native_tls::Certificate>> {
    ders
        .iter()
        .map(|der| {
            native_tls::Certificate::from_der(der)
                .map_err(|e| AppError::Tls(format!("Дополнительный корневой сертификат не читается: {e}")))
        })
        .collect()
}

/// Соединение, доверяющее ТОЛЬКО вшитым корням: системные отключены. Только диагностика.
pub fn connector_bundled_only() -> Result<native_tls::TlsConnector> {
    build_connector(bundled_roots()?, true)
}

/// TLS-соединение для IMAP, EWS и проверки серверов: системные корни плюс дополнительные, TLS 1.2+.
pub fn connector() -> Result<native_tls::TlsConnector> {
    build_connector(native_roots()?, false)
}

fn build_connector(roots: Vec<native_tls::Certificate>, disable_builtin: bool) -> Result<native_tls::TlsConnector> {
    let mut builder = native_tls::TlsConnector::builder();
    builder.min_protocol_version(Some(native_tls::Protocol::Tlsv12));
    builder.disable_built_in_roots(disable_builtin);
    for cert in roots {
        builder.add_root_certificate(cert);
    }
    builder.build().map_err(|e| AppError::Tls(e.to_string()))
}

/// HTTP-клиент для серверов из настроек (DAV, Nextcloud, SOGo, автообнаружение).
pub fn client_builder() -> Result<reqwest::ClientBuilder> {
    let mut builder = reqwest::Client::builder();
    for der in all_der() {
        let cert = reqwest::Certificate::from_der(&der)
            .map_err(|e| AppError::Other(format!("Дополнительный корневой сертификат не читается: {e}")))?;
        builder = builder.add_root_certificate(cert);
    }
    Ok(builder)
}

/// Параметры TLS для SMTP: тот же набор корней, что и у остальных серверных клиентов.
pub fn smtp_tls(host: &str) -> Result<lettre::transport::smtp::client::TlsParameters> {
    let mut builder = lettre::transport::smtp::client::TlsParameters::builder(host.to_string());
    for der in all_der() {
        let cert = lettre::transport::smtp::client::Certificate::from_der(der)
            .map_err(|e| AppError::Other(format!("Дополнительный корневой сертификат не читается: {e}")))?;
        builder = builder.add_root_certificate(cert);
    }
    builder.build().map_err(|e| AppError::Tls(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const ONE: &str = "-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\n";
    const TWO: &str = "# комментарий\n\
        -----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\n\
        \n\
        -----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----\n";

    // Локальный сервер проверяется только на Linux: на Windows schannel принимает identity
    // только с RSA-ключом, на macOS Identity::from_pkcs8 не принимает ECDSA-ключ rcgen.
    // macOS проверяется живым тестом с сервером УЦ Минцифры (запускается в CI отдельно).
    #[cfg(target_os = "linux")]
    /// Тестовый УЦ и сертификат localhost, выпущенные во время теста на 30 дней.
    /// Статичные сертификаты не годятся: macOS отвергает слишком долгий срок действия
    /// («The validity period in the certificate exceeds the maximum allowed»), а короткие
    /// статичные истекли бы и уронили тест через год.
    fn test_certs() -> (String, String, String) {
        use rcgen::{BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SanType};
        let now = time::OffsetDateTime::now_utc();
        let mut ca = CertificateParams::new(Vec::new()).expect("ca params");
        ca.distinguished_name.push(DnType::CommonName, "Atom Workspace Test CA");
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        ca.not_before = now - time::Duration::days(1);
        ca.not_after = now + time::Duration::days(30);
        let ca_key = KeyPair::generate().expect("ca key");
        let ca_cert = ca.self_signed(&ca_key).expect("ca cert");

        let mut server = CertificateParams::new(vec!["localhost".to_string()]).expect("srv params");
        server.distinguished_name.push(DnType::CommonName, "localhost");
        server.subject_alt_names = vec![
            SanType::DnsName("localhost".try_into().expect("dns")),
            SanType::IpAddress(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)),
        ];
        server.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
        server.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        server.not_before = now - time::Duration::days(1);
        server.not_after = now + time::Duration::days(30);
        let server_key = KeyPair::generate().expect("srv key");
        let server_cert = server.signed_by(&server_key, &ca_cert, &ca_key).expect("srv cert");
        (ca_cert.pem(), server_cert.pem(), server_key.serialize_pem())
    }

    /// Локальный TLS-сервер с тестовым сертификатом на localhost: проверяет настоящую
    /// рукопожатую проверку цепочки, без сети и без внешних серверов.
    #[cfg(target_os = "linux")]
    fn start_test_server(server_pem: &str, key_pem: &str) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
        let identity = native_tls::Identity::from_pkcs8(server_pem.as_bytes(), key_pem.as_bytes()).expect("identity");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let acceptor = native_tls::TlsAcceptor::new(identity).expect("acceptor");
        let handle = std::thread::spawn(move || {
            if let Ok((socket, _)) = listener.accept() {
                let _ = acceptor.accept(socket);
            }
        });
        (addr, handle)
    }

    #[test]
    fn empty_file_means_system_roots_only() {
        assert!(parse_pem("").is_empty());
        assert!(parse_pem("# только комментарии\n\n").is_empty());
    }

    #[test]
    fn several_certificates_in_one_file() {
        assert_eq!(parse_pem(ONE), vec![b"ABC".to_vec()]);
        assert_eq!(parse_pem(TWO), vec![b"ABC".to_vec(), b"DEF".to_vec()]);
    }

    #[test]
    fn broken_block_is_skipped_without_failing() {
        let broken = "-----BEGIN CERTIFICATE-----\n***\n-----END CERTIFICATE-----\n";
        assert!(parse_pem(broken).is_empty());
        // Хороший блок рядом с битым остаётся.
        assert_eq!(parse_pem(&format!("{broken}{ONE}")), vec![b"ABC".to_vec()]);
    }

    #[test]
    fn connectors_and_clients_are_built() {
        assert!(connector().is_ok());
        assert!(client_builder().is_ok());
        assert!(smtp_tls("mail.example.test").is_ok());
    }

    #[test]
    fn bundled_roots_are_valid_certificates() {
        // Дополнительные сертификаты должны читаться как X.509 на всех платформах:
        // испорченный PEM ловится здесь, а не у пользователя при подключении к серверу.
        assert!(!bundled_der().is_empty(), "certs/extra-ca.pem пуст — сертификаты УЦ не вшиты");
        for der in all_der() {
            native_tls::Certificate::from_der(&der).expect("корневой сертификат не читается как X.509");
        }
        assert!(roots_info().contains("вшитых"));
    }

    #[test]
    fn external_file_roots_are_read() {
        let dir = std::env::temp_dir().join(format!("rrcki-ca-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("tmp");
        let file = dir.join("extra-ca.pem");
        std::fs::write(&file, TWO).expect("write");
        let loaded = der_from_paths(std::slice::from_ref(&file));
        assert_eq!(loaded.len(), 2, "корни из файла администратора не прочитаны");
        assert!(der_from_paths(&[dir.join("нет-такого.pem")]).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn trusts_local_server_with_added_root() {
        // Тест без сети: локальный TLS-сервер с сертификатом от тестового УЦ.
        // Так проверяется, что add_root_certificate действительно даёт доверие,
        // а не только что вызов не падает.
        let (ca_pem, server_pem, key_pem) = test_certs();
        let ca = parse_pem(&ca_pem);
        for disable_builtin in [false, true] {
            // Один и тот же УЦ на весь тест: сервер и клиент должны видеть одну пару.
            let (addr, handle) = start_test_server(&server_pem, &key_pem);
            let stream = std::net::TcpStream::connect(addr).expect("tcp");
            stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
            let roots = ca
                .iter()
                .map(|der| native_tls::Certificate::from_der(der).expect("ca"))
                .collect();
            let connector = build_connector(roots, disable_builtin).expect("connector");
            connector
                .connect("localhost", stream)
                .expect("TLS по добавленному корню должен пройти");
            handle.join().expect("server");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn rejects_local_server_without_root() {
        // Тот же сервер без добавленного корня: проверка цепочки обязана отказать.
        let (_ca_pem, server_pem, key_pem) = test_certs();
        let (addr, handle) = start_test_server(&server_pem, &key_pem);
        let stream = std::net::TcpStream::connect(addr).expect("tcp");
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let connector = native_tls::TlsConnector::builder().build().expect("connector");
        assert!(connector.connect("localhost", stream).is_err(), "неизвестный корень не должен доверяться");
        handle.join().expect("server");
    }

    #[test]
    #[ignore = "нужен доступ в сеть к серверу с сертификатом УЦ Минцифры"]
    fn extra_roots_alone_trust_russian_ca_site() {
        // Доверяем ТОЛЬКО вшитым корням. zakupki.gov.ru выбран потому, что системное
        // хранилище его не доверяет (проверено: SELF_SIGNED_CERT_IN_CHAIN), а сертификат
        // выпущен УЦ Минцифры — значит успех соединения доказывает работу вшитых корней.
        let mut builder = native_tls::TlsConnector::builder();
        builder.disable_built_in_roots(true);
        for der in bundled_der() {
            builder.add_root_certificate(native_tls::Certificate::from_der(der).expect("X.509"));
        }
        let connector = builder.build().expect("connector");
        let host = "zakupki.gov.ru";
        let tcp = std::net::TcpStream::connect((host, 443)).expect("TCP");
        tcp.set_read_timeout(Some(Duration::from_secs(20))).ok();
        connector.connect(host, tcp).expect("TLS по вшитым корням");
    }
}
