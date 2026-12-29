//! Доверие к сертификатам серверов: системное хранилище плюс корни, вшитые в программу
//! (УЦ Минцифры), плюс файл, который администратор может положить рядом с политикой.
//!
//! Корни добавляются только клиентам, которые ходят на серверы из настроек: IMAP, SMTP,
//! CalDAV/CardDAV, EWS, SOGo, Nextcloud и автообнаружение. Проверка обновлений и загрузка
//! картинок или ссылок из писем остаются на системном хранилище: вшитый УЦ не должен
//! давать возможности подменить обновление программы или запрос к произвольному адресу.
//! На Windows 8/8.1 встроенные публичные сертификаты при запуске также добавляются
//! в доверенные хранилища текущего пользователя — старый Schannel не принимает их из памяти.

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

/// Windows 8/8.1: Schannel не принимает корни, добавленные только в память
/// TLS-соединения. Один раз при запуске переносим встроенные публичные корни
/// Минцифры в доверенные хранилища текущего пользователя (то же, что ручная
/// установка сертификатов). На Windows 10/11 это не нужно и не выполняется.
#[cfg(windows)]
pub fn prepare_windows_roots() {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    let legacy_windows = unsafe {
        let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let handle = GetModuleHandleW(ntdll.as_ptr());
        if handle.is_null() {
            return;
        }
        let Some(ver) = GetProcAddress(handle, c"RtlGetVersion".as_ptr().cast()) else { return };
        let f: unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32 = std::mem::transmute(ver);
        let mut info: OSVERSIONINFOW = std::mem::zeroed();
        info.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        f(&mut info) == 0 && info.dwMajorVersion == 6 && matches!(info.dwMinorVersion, 2 | 3)
    };
    if !legacy_windows {
        return;
    }
    let mut added = 0usize;
    let mut failed = 0usize;
    for der in bundled_der() {
        let store = if is_self_issued(der) { "Root" } else { "CA" };
        if add_to_user_store(store, der) {
            added += 1;
        } else {
            failed += 1;
        }
    }
    log::info!("Windows 8/8.1: корни УЦ Минцифры в хранилище пользователя: добавлено {added}, не удалось {failed}");
}

/// Корневой сертификат отличается от выпускающего тем, что подписан сам собой.
#[cfg(any(windows, test))]
fn is_self_issued(der: &[u8]) -> bool {
    x509_parser::parse_x509_certificate(der).is_ok_and(|(_, cert)| {
        cert.subject().as_raw() == cert.issuer().as_raw()
    })
}

#[cfg(windows)]
fn add_to_user_store(store_name: &str, der: &[u8]) -> bool {
    use windows_sys::Win32::Security::Cryptography::{
        CertAddEncodedCertificateToStore, CertCloseStore, CertOpenStore, CERT_OPEN_STORE_FLAGS, CERT_STORE_ADD_USE_EXISTING,
        CERT_STORE_OPEN_EXISTING_FLAG, CERT_STORE_PROV_SYSTEM_W, CERT_SYSTEM_STORE_CURRENT_USER, PKCS_7_ASN_ENCODING,
        X509_ASN_ENCODING,
    };
    let name: Vec<u16> = store_name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let store = CertOpenStore(
            CERT_STORE_PROV_SYSTEM_W,
            0,
            0,
            (CERT_SYSTEM_STORE_CURRENT_USER | CERT_STORE_OPEN_EXISTING_FLAG) as CERT_OPEN_STORE_FLAGS,
            name.as_ptr().cast(),
        );
        if store.is_null() {
            log::warn!("Не удалось открыть хранилище сертификатов Windows «{store_name}»: {}", std::io::Error::last_os_error());
            return false;
        }
        let ok = CertAddEncodedCertificateToStore(
            store,
            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
            der.as_ptr(),
            der.len() as u32,
            CERT_STORE_ADD_USE_EXISTING,
            std::ptr::null_mut(),
        );
        if ok == 0 {
            log::warn!("Не удалось добавить корневой сертификат в Windows «{store_name}»: {}", std::io::Error::last_os_error());
        }
        CertCloseStore(store, 0);
        ok != 0
    }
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

    // Рукопожатие с локальным сервером: на Linux и macOS. Сертификаты выпускает системный
    // openssl (RSA): native_tls на macOS не импортирует ECDSA-ключ rcgen, а на Windows
    // schannel требует RSA. Windows пропускаем — там openssl может отсутствовать.
    /// Тестовый УЦ и сертификат localhost на 30 дней, выпущенные системным openssl (RSA):
    /// на macOS native_tls не импортирует ECDSA-ключ rcgen, а на Windows schannel требует RSA.
    /// Если openssl нет — тест пропускается (не падает).
    #[cfg(unix)]
    fn test_certs() -> Option<(String, String, String)> {
        use std::process::Command;

        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("rrcki-tls-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(dir.join("ca.cnf"),
            "[req]\ndistinguished_name=dn\nx509_extensions=v3_ca\nprompt=no\n[dn]\nCN=Atom Workspace Test CA\n[v3_ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n").ok()?;
        std::fs::write(dir.join("srv.cnf"),
            "[req]\ndistinguished_name=dn\nprompt=no\n[dn]\nCN=localhost\n[v3_srv]\nsubjectAltName=DNS:localhost,IP:127.0.0.1\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n").ok()?;
        let run = |args: &[&str]| -> bool {
            Command::new("openssl")
                .args(args)
                .current_dir(&dir)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        let ok = run(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30", "-config", "ca.cnf", "-keyout", "ca.key", "-out", "ca.pem"])
            && run(&["req", "-newkey", "rsa:2048", "-nodes", "-config", "srv.cnf", "-keyout", "srv.key", "-out", "srv.csr"])
            && run(&["x509", "-req", "-in", "srv.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-days", "30", "-extfile", "srv.cnf", "-extensions", "v3_srv", "-out", "srv.pem"])
            && run(&["pkcs8", "-topk8", "-nocrypt", "-in", "srv.key", "-out", "srv8.key"]);
        let out = if ok {
            let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
            match (read("ca.pem"), read("srv.pem"), read("srv8.key")) {
                (Some(ca), Some(srv), Some(key)) => Some((ca, srv, key)),
                _ => None,
            }
        } else {
            eprintln!("openssl недоступен — тест с локальным TLS пропущен");
            None
        };
        std::fs::remove_dir_all(&dir).ok();
        out
    }

    /// Локальный TLS-сервер с тестовым сертификатом на localhost: проверяет настоящую
    /// рукопожатую проверку цепочки, без сети и без внешних серверов.
    /// На macOS импорт ключа в связку ключей не переносит параллельных вызовов:
    /// два TLS-теста одновременно получают errSecItemNotFound. Выполняем их по очереди.
    #[cfg(unix)]
    fn handshake_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(unix)]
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
    fn bundled_set_has_one_root_and_two_intermediates() {
        let ders = bundled_der();
        assert_eq!(ders.len(), 3);
        assert_eq!(ders.iter().filter(|der| is_self_issued(der)).count(), 1);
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
    #[cfg(unix)]
    fn trusts_local_server_with_added_root() {
        let _guard = handshake_lock();
        // Тест без сети: локальный TLS-сервер с сертификатом от тестового УЦ.
        // Так проверяется, что add_root_certificate действительно даёт доверие,
        // а не только что вызов не падает.
        let Some((ca_pem, server_pem, key_pem)) = test_certs() else { return };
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
    #[cfg(unix)]
    fn rejects_local_server_without_root() {
        let _guard = handshake_lock();
        // Тот же сервер без добавленного корня: проверка цепочки обязана отказать.
        let Some((_ca_pem, server_pem, key_pem)) = test_certs() else { return };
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

    #[test]
    #[cfg(target_os = "macos")]
    #[ignore = "нужен сетевой доступ; запускается отдельным шагом в macOS CI"]
    fn system_roots_trust_public_host_without_disabling_checks() {
        // Системный путь macOS (SecureTransport) с включённой проверкой доверия:
        // никаких danger_accept_invalid_certs и отключения встроенных корней.
        let connector = native_tls::TlsConnector::builder().build().expect("connector");
        let tcp = std::net::TcpStream::connect(("github.com", 443)).expect("TCP");
        tcp.set_read_timeout(Some(Duration::from_secs(20))).ok();
        connector.connect("github.com", tcp).expect("системное доверие macOS к публичному корню");
    }
}
