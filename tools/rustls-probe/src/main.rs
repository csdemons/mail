//! Отдельная проверка rustls: читает те же вшитые корни, что и приложение,
//! устанавливает TLS и печатает результат. Не используется в сборке приложения.

use std::fs::File;
use std::io::BufReader;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    System,
    Bundled,
    All,
}

impl Mode {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "system" => Ok(Self::System),
            "bundled" => Ok(Self::Bundled),
            "all" => Ok(Self::All),
            _ => Err(format!("неизвестный режим {s:?}: ожидается system, bundled или all")),
        }
    }
}

struct Options {
    host: String,
    port: u16,
    mode: Mode,
    ca: PathBuf,
    timeout: Duration,
}

fn default_ca() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/certs/extra-ca.pem")
}

fn take_value<I: Iterator<Item = String>>(args: &mut I, option: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{option}: не указано значение"))
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        host: "next.nrcki.ru".into(),
        port: 443,
        mode: Mode::Bundled,
        ca: default_ca(),
        timeout: Duration::from_secs(15),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => options.host = take_value(&mut args, &arg)?,
            "--port" => {
                options.port = take_value(&mut args, &arg)?
                    .parse()
                    .map_err(|_| "--port: ожидается число 1..65535".to_string())?
            }
            "--mode" => options.mode = Mode::parse(&take_value(&mut args, &arg)?)?,
            "--ca" => options.ca = take_value(&mut args, &arg)?.into(),
            "--timeout" => {
                let seconds: u64 = take_value(&mut args, &arg)?
                    .parse()
                    .map_err(|_| "--timeout: ожидается число секунд".to_string())?;
                if seconds == 0 {
                    return Err("--timeout: нужно положительное число секунд".to_string());
                }
                options.timeout = Duration::from_secs(seconds);
            }
            "-h" | "--help" => {
                println!("rustls-probe [--host HOST] [--port PORT] [--mode bundled|system|all] [--ca FILE] [--timeout SECONDS]");
                println!("  bundled — только вшитые корни из extra-ca.pem (по умолчанию)");
                println!("  system  — системные корни (Keychain на macOS)");
                println!("  all     — системные + вшитые (как в приложении)");
                println!("  по умолчанию: next.nrcki.ru:443 — тот же лист, что у rp.nrcki.ru");
                std::process::exit(0);
            }
            other => return Err(format!("неизвестный аргумент {other:?} (см. --help)")),
        }
    }
    Ok(options)
}

fn add_pem_file(roots: &mut RootCertStore, path: &Path) -> Result<usize, String> {
    let file = File::open(path).map_err(|e| format!("не открыть {}: {e}", path.display()))?;
    let mut added = 0;
    for cert in rustls_pemfile::certs(&mut BufReader::new(file)) {
        let cert = cert.map_err(|e| format!("ошибка PEM в {}: {e}", path.display()))?;
        roots
            .add(cert)
            .map_err(|e| format!("корневой сертификат из {} не принят: {e}", path.display()))?;
        added += 1;
    }
    if added == 0 {
        return Err(format!("в {} нет сертификатов PEM", path.display()));
    }
    Ok(added)
}

fn add_system_roots(roots: &mut RootCertStore) -> Result<usize, String> {
    let native = rustls_native_certs::load_native_certs();
    for error in &native.errors {
        eprintln!("system roots: {error}");
    }
    let mut added = 0;
    let mut skipped = 0;
    for cert in native.certs {
        match roots.add(cert) {
            Ok(()) => added += 1,
            Err(_) => skipped += 1,
        }
    }
    println!("system roots loaded: {added}, skipped: {skipped}");
    if added == 0 {
        return Err("системные корни не загружены".into());
    }
    Ok(added)
}

fn probe(options: &Options) -> Result<(), String> {
    let mut roots = RootCertStore::empty();
    if matches!(options.mode, Mode::System | Mode::All) {
        add_system_roots(&mut roots)?;
    }
    if matches!(options.mode, Mode::Bundled | Mode::All) {
        let added = add_pem_file(&mut roots, &options.ca)?;
        println!("bundled roots loaded: {added} ({})", options.ca.display());
    }
    println!(
        "connector: rustls, mode={}, host={}, port={}",
        match options.mode {
            Mode::System => "system",
            Mode::Bundled => "bundled",
            Mode::All => "all",
        },
        options.host,
        options.port
    );

    let server_name: ServerName<'static> = options
        .host
        .clone()
        .try_into()
        .map_err(|e| format!("не получается имя сервера {:?}: {e}", options.host))?;
    // ring-провайдер помечен deprecated из-за отсутствия post-quantum; на проверку
    // совместимости с сертификатом это не влияет.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("rustls protocol versions: {e}"))?
        .with_root_certificates(roots)
        .with_no_client_auth();

    let address = (options.host.as_str(), options.port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS {}: {e}", options.host))?
        .next()
        .ok_or_else(|| format!("DNS {}: нет адресов", options.host))?;
    println!("TCP: {address}");
    let mut tcp = TcpStream::connect_timeout(&address, options.timeout)
        .map_err(|e| format!("TCP {address}: {e}"))?;
    tcp.set_read_timeout(Some(options.timeout)).ok();
    tcp.set_write_timeout(Some(options.timeout)).ok();
    println!("TCP: подключено");

    let mut connection = ClientConnection::new(Arc::new(config), server_name)
        .map_err(|e| format!("rustls: {e}"))?;
    let deadline = Instant::now() + options.timeout;
    while connection.is_handshaking() {
        let (read, written) = connection
            .complete_io(&mut tcp)
            .map_err(|e| format!("TLS: {e}"))?;
        if read == 0 && written == 0 {
            return Err("TLS: соединение закрыто во время handshake".into());
        }
        if Instant::now() >= deadline {
            return Err("TLS: таймаут handshake".into());
        }
    }

    println!(
        "OK: TLS handshake завершён, protocol={:?}, cipher={:?}, peer_certificates={}",
        connection.protocol_version(),
        connection.negotiated_cipher_suite().map(|suite| suite.suite()),
        connection.peer_certificates().map(|chain| chain.len()).unwrap_or(0),
    );
    Ok(())
}

fn main() {
    if let Err(error) = parse_args().and_then(|options| probe(&options)) {
        eprintln!("ОШИБКА: {error}");
        std::process::exit(1);
    }
}
