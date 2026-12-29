#!/bin/bash
# Проверка rustls без установки Rust: бинарник и корни лежат рядом с этим файлом.

DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$DIR" || exit 1
REPORT="$HOME/Desktop/rustls-probe-report.txt"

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
