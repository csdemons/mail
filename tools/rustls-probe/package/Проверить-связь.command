#!/bin/bash
# Проверка rustls без установки Rust: бинарник и корни лежат рядом с этим файлом.

DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR" || exit 1
REPORT="$HOME/Desktop/rustls-probe-report.txt"
export PATH="$HOME/.cargo/bin:$PATH"

# В архиве с готовым бинарником эта ветка не выполняется. Если бинарника нет,
# собираем из исходников: при необходимости скрипт поставит Rust в домашнюю папку.
if [ ! -x "$DIR/rustls-probe" ] && [ -f "$DIR/source/Cargo.toml" ]; then
    echo "Готовый rustls-probe не найден — собираю из исходников."
    if ! command -v cargo >/dev/null 2>&1; then
        echo "Rust не установлен — устанавливаю rustup (в домашнюю папку, без пароля администратора)."
        if ! command -v curl >/dev/null 2>&1; then
            echo "ОШИБКА: не найден curl для установки Rust."
            read -r -p "Нажмите Enter, чтобы закрыть окно..." _
            exit 1
        fi
        if ! curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o "$DIR/rustup-init.sh" ||
            ! sh "$DIR/rustup-init.sh" -y --profile minimal --default-toolchain stable; then
            echo "ОШИБКА: не удалось установить Rust. Пришлите текст этого окна."
            read -r -p "Нажмите Enter, чтобы закрыть окно..." _
            exit 1
        fi
        rm -f "$DIR/rustup-init.sh"
        export PATH="$HOME/.cargo/bin:$PATH"
    fi
    if ! (cd "$DIR/source" && cargo build --locked --release); then
        echo "ОШИБКА: не удалось собрать тестер. Пришлите текст этого окна."
        read -r -p "Нажмите Enter, чтобы закрыть окно..." _
        exit 1
    fi
    cp "$DIR/source/target/release/rustls-probe" "$DIR/rustls-probe" || exit 1
    chmod +x "$DIR/rustls-probe"
    rm -rf "$DIR/source"
fi
if [ ! -x "$DIR/rustls-probe" ]; then
    echo "ОШИБКА: рядом нет rustls-probe и исходников для сборки."
    read -r -p "Нажмите Enter, чтобы закрыть окно..." _
    exit 1
fi
if command -v xattr >/dev/null 2>&1; then
    xattr -d com.apple.quarantine "$DIR/rustls-probe" 2>/dev/null || true
fi

run_case() {
    local title="$1"
    shift
    echo "================================================================"
    echo "$title"
    echo "Команда: $*"
    echo
    "$@"
    local code=$?
    echo
    if [ "$code" -eq 0 ]; then
        echo "РЕЗУЛЬТАТ: OK (код выхода 0)"
    else
        echo "РЕЗУЛЬТАТ: ОШИБКА (код выхода $code)"
    fi
    echo
}

{
    echo "Проверка rustls на macOS"
    echo "Дата: $(date)"
    echo
    /usr/bin/sw_vers
    echo "Архитектура: $(/usr/bin/uname -m)"
    echo
    echo "Важно: строки TLS_OK/OK означают успешный TLS handshake и проверку сертификата rustls."
    echo "Ошибка TCP ... connection timed out — это сеть, а не проверка сертификата."
    echo
    run_case "1. rp.nrcki.ru:993 — только вшитые корни (главная проверка)" \
        "$DIR/rustls-probe" --host rp.nrcki.ru --port 993 --mode bundled --ca "$DIR/extra-ca.pem" --timeout 20
    run_case "2. rp.nrcki.ru:993 — системные + вшитые корни" \
        "$DIR/rustls-probe" --host rp.nrcki.ru --port 993 --mode all --ca "$DIR/extra-ca.pem" --timeout 20
    run_case "3. next.nrcki.ru:443 — только вшитые корни (тот же лист, что у rp)" \
        "$DIR/rustls-probe" --host next.nrcki.ru --port 443 --mode bundled --ca "$DIR/extra-ca.pem" --timeout 20
    run_case "4. github.com:443 — системные корни (контроль)" \
        "$DIR/rustls-probe" --host github.com --port 443 --mode system --timeout 20
} 2>&1 | tee "$REPORT"

echo
echo "Отчёт сохранён: $REPORT"
if command -v pbcopy >/dev/null 2>&1; then
    pbcopy < "$REPORT" && echo "Текст отчёта скопирован в буфер обмена."
fi
if command -v open >/dev/null 2>&1; then
    open -e "$REPORT" >/dev/null 2>&1 || true
fi
echo "Пришлите отчёт в ответ: можно просто вставить текст из буфера или приложить файл с Рабочего стола."
read -r -p "Нажмите Enter, чтобы закрыть окно..." _
