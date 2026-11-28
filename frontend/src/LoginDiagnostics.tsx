// Диагностика до входа: проверяет сервер без пароля и показывает, что именно не так.
// Нужна, когда войти не удаётся и до «Настройки → Диагностика» не добраться.
import { useState } from 'react'

import { api, errorText } from './api'

const MODES = [
  { id: 'imap' as const, title: 'IMAP (почта)', port: '993' },
  { id: 'smtp' as const, title: 'SMTP (отправка)', port: '465' },
  { id: 'https' as const, title: 'HTTPS (календарь, Nextcloud, Exchange)', port: '443' },
]

export default function LoginDiagnostics({ host, port, onClose }: { host: string; port: string; onClose: () => void }) {
  const [mode, setMode] = useState<'imap' | 'smtp' | 'https'>('imap')
  const [server, setServer] = useState(host)
  const [serverPort, setServerPort] = useState(port)
  const [busy, setBusy] = useState(false)
  const [report, setReport] = useState('')
  const [error, setError] = useState('')

  function pickMode(next: 'imap' | 'smtp' | 'https') {
    const prev = MODES.find((m) => m.id === mode)?.port
    const spec = MODES.find((m) => m.id === next)
    setMode(next)
    // Порт меняем только если он остался прежним по умолчанию.
    if (!serverPort || serverPort === prev) setServerPort(spec?.port ?? serverPort)
  }

  async function run() {
    setError('')
    const p = Number(serverPort)
    if (!server.trim()) { setError('Укажите сервер'); return }
    if (!Number.isInteger(p) || p < 1 || p > 65535) { setError('Порт — число от 1 до 65535'); return }
    setBusy(true)
    setReport('Проверка…')
    try {
      setReport(await api.loginProbe(server.trim(), p, mode))
    } catch (e) {
      setReport(`Проверка не выполнена: ${errorText(e)}`)
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="modal-backdrop">
      <div className="settings-modal login-diag-modal" role="dialog" aria-modal="true" aria-label="Диагностика подключения">
        <div className="compose-header">
          <div>
            <strong>Диагностика подключения</strong>
            <small>Пароль не нужен и не запрашивается. Проверяются DNS, порт, TLS и сертификат сервера.</small>
          </div>
        </div>
        <div className="login-diag-fields">
          <label>
            <span>Проверка</span>
            <select value={mode} onChange={(e) => pickMode(e.target.value as 'imap' | 'smtp' | 'https')} disabled={busy}>
              {MODES.map((m) => <option key={m.id} value={m.id}>{m.title}</option>)}
            </select>
          </label>
          <label>
            <span>Сервер</span>
            <input value={server} onChange={(e) => setServer(e.target.value)} placeholder="mail.организация.ru" disabled={busy} />
          </label>
          <label>
            <span>Порт</span>
            <input value={serverPort} onChange={(e) => setServerPort(e.target.value.replace(/\D/g, ''))} inputMode="numeric" disabled={busy} />
          </label>
          <button className="primary-button" type="button" onClick={() => void run()} disabled={busy}>
            {busy ? 'Проверка…' : 'Проверить'}
          </button>
        </div>
        {error && <div className="login-error" role="alert">{error}</div>}
        {report && (
          <div className="diag-block">
            <textarea className="diag-text" readOnly value={report} aria-label="Отчёт диагностики" />
            <div className="login-diag-actions">
              <button type="button" className="text-button" onClick={() => void navigator.clipboard.writeText(report).catch(() => undefined)}>
                Копировать отчёт
              </button>
              <span>Серверу не отправляется ни логин, ни пароль.</span>
            </div>
          </div>
        )}
        <div className="settings-actions">
          <button className="secondary-button" type="button" onClick={onClose}>Закрыть</button>
        </div>
      </div>
    </div>
  )
}
