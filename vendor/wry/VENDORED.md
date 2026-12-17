# wry (копия)

Исходный код [wry 0.57.1](https://crates.io/crates/wry) (лицензии Apache-2.0 / MIT, см.
`LICENSE-APACHE` и `LICENSE-MIT`). Подключается через `[patch.crates-io]`.

Изменения относительно оригинала:

- Мост IPC в WebView2, WebKitGTK и WKWebView объявляется как
  `Object.defineProperty(window, 'ipc', { ..., configurable: true })`. Раньше свойство
  было непереконфигурируемым. Веб-клиенты, объявляющие собственную глобальную функцию
  `ipc` (например, 1С:Предприятие), получали `SyntaxError: Identifier 'ipc' has already
  been declared` и не запускались. Теперь такой скрипт может заменить мост; для страниц
  без прав Tauri это безопасно, а собственные окна приложения `window.ipc` не трогают.

Остальной код не менялся.
