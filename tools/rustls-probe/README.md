# rustls-probe

Отдельный тестер: может ли `rustls` прочитать сертификат сервера и пройти TLS-handshake с теми же корнями, что у приложения. Он не связан с Tauri и не используется в сборке приложения.

Запускать из корня репозитория. Нужны macOS и Rust:

```sh
# Вшитые корни из src-tauri/certs/extra-ca.pem
cargo run --manifest-path tools/rustls-probe/Cargo.toml -- \
  --host rp.nrcki.ru --port 993 --mode bundled

# Системные корни macOS (Keychain) + вшитые — как у основного коннектора приложения
cargo run --manifest-path tools/rustls-probe/Cargo.toml -- \
  --host rp.nrcki.ru --port 993 --mode all

# Контроль: публичный хост должен проходить через системные корни
cargo run --manifest-path tools/rustls-probe/Cargo.toml -- \
  --host github.com --port 443 --mode system
```

По умолчанию тестер идёт на `next.nrcki.ru:443`: это тот же лист сертификата, что у `rp.nrcki.ru`, но он доступен с GitHub-раннеров. `--mode bundled` использует только три вшитых корня; `--mode system` — только системные; `--mode all` — оба набора, как в приложении. Успех означает, что rustls проверил сертификат и завершил handshake; ошибка печатается и возвращается ненулевой код.

Файл корней можно переопределить: `--ca путь/к/файлу.pem`. Таймаут по умолчанию 15 секунд, меняется `--timeout 30`.
