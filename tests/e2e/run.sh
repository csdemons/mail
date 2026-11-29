#!/bin/bash
# E2E: sudo apt install xvfb webkit2gtk-driver gnome-keyring dbus-x11; cargo install tauri-driver; pip install selenium
# npx tauri build --debug --no-bundle
# dbus-run-session -- tests/e2e/run.sh tests/e2e/e2e.py /tmp/shots
# Xvfb + D-Bus + разблокированный GNOME Keyring + tauri-driver
# Свой свободный дисплей: Xvfb от прерванного прогона мог остаться на :99,
# и тогда приложение открылось бы на чужом сервере и упало, когда тот закроется.
N=99
while [ -e "/tmp/.X$N-lock" ] || [ -e "/tmp/.X11-unix/X$N" ]; do N=$((N + 1)); done
export DISPLAY=:$N
# Приложение должно проверять сертификаты по системному хранилищу, как у пользователей.
unset SSL_CERT_FILE SSL_CERT_DIR
Xvfb :$N -screen 0 1600x1000x24 >/dev/null 2>&1 &
XV=$!
for _ in $(seq 50); do [ -e "/tmp/.X11-unix/X$N" ] && break; sleep 0.1; done
kill -0 $XV || { echo "Xvfb не запустился на :$N"; exit 1; }
# Без оконного менеджера окно не получает фокус, а отметка «прочитано» в чате
# ставится только в сфокусированном окне — поднимаем openbox.
command -v openbox >/dev/null && { openbox >/dev/null 2>&1 & sleep 1; }
# Изолированный профиль: тест не трогает настройки и связку ключей пользователя.
E2E_HOME=$(mktemp -d)
export XDG_CONFIG_HOME="$E2E_HOME/config" XDG_DATA_HOME="$E2E_HOME/data" XDG_CACHE_HOME="$E2E_HOME/cache"
mkdir -p "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
eval "$(echo -n 'kr-pass' | gnome-keyring-daemon --unlock --components=secrets 2>/dev/null)"
export GNOME_KEYRING_CONTROL
# Файл, который отладочная сборка «выберет» вместо системного диалога.
printf 'test file for talk\n' > "$E2E_HOME/отчёт-e2e.txt"
export RRCKI_E2E_PICK="$E2E_HOME/отчёт-e2e.txt"
# Обновления: адрес latest.json — мок; «вариант» сборки — test (без установки).
mkdir -p "$XDG_CONFIG_HOME/ru.rrcki.mail"
echo '{"url": "https://localhost:8443/updates/latest.json"}' > "$XDG_CONFIG_HOME/ru.rrcki.mail/update.json"
export RRCKI_E2E_ALLOW_LOCAL_IMAGES=1  # картинки письма с мок-сервера на localhost
export RRCKI_E2E_NO_UIDPLUS=1  # проверяем безопасный EXPUNGE без UIDPLUS
export RRCKI_E2E_UPDATE_PUBKEY=$(openssl pkey -in "$(dirname "$0")/../servers/update-test-key.pem" -pubout -outform DER | tail -c 32 | base64)
export RRCKI_E2E_POLL_SECS=8  # фоновая проверка почты/чата для уведомлений
export RRCKI_E2E_NOTIFY_LOG="$E2E_HOME/notify.log"
export RRCKI_E2E_INLINE_COMPOSE=1  # письмо в модальном окне: тесты работают в одном окне
export RRCKI_E2E_VARIANT=test
export RRCKI_E2E_AUTOCONFIG_URL=https://localhost:8443/autoconfig/mail/config-v1.1.xml  # автоопределение серверов
export RRCKI_E2E_AUTODISCOVER_EWS=https://localhost:8445/autodiscover/autodiscover.xml  # Autodiscover Exchange
export RRCKI_E2E_INTERNAL_DOMAINS=corp.test,inst.test  # адреса коллег — свои, как internalDomains в политике
export RRCKI_E2E_EXCHANGE_HOSTS=localhost  # сервер из Autodiscover вне домена почты — разрешён, как exchangeHosts в политике
# Импорт и резервная копия: файлы, которые «выберет» отладочная сборка (их создаёт и e2e.py).
export E2E_HOME
mkdir -p "$E2E_HOME/import" "$E2E_HOME/backup" "$E2E_HOME/restore" "$E2E_HOME/tb"
gunzip -c "$(dirname "$0")/../fixtures/outlook-e2e.pst.gz" > "$E2E_HOME/import/Архив Outlook.pst"
export RRCKI_E2E_TB_PROFILES="$E2E_HOME/tb"
export RRCKI_E2E_PICK_IMPORT="$E2E_HOME/import/Архив Outlook.pst;$E2E_HOME/import/one.eml;$E2E_HOME/import/two.eml"
export RRCKI_E2E_PICK_IMPORT_DIR="$E2E_HOME/restore"
export RRCKI_E2E_PICK_DIR="$E2E_HOME/backup"
export RRCKI_E2E_PICK_CONTACTS="$E2E_HOME/import/contacts.csv"
mkdir -p "$E2E_HOME/saved"
export RRCKI_E2E_SAVE_DIR="$E2E_HOME/saved"  # «Сохранить как…» без системного диалога
export RRCKI_E2E_JOB_DELAY_MS=400  # резервная копия идёт заметно долго — проверяется её остановка
tauri-driver >/tmp/tauri-driver.log 2>&1 &
TD=$!
sleep 2
python3 "$1" "$2"; RC=$?
kill $TD $XV 2>/dev/null
rm -rf "$E2E_HOME"
exit $RC
