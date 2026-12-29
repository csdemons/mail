import { useEffect, useState } from 'react'
import { ClipboardCopy, X } from 'lucide-react'
import { api, errorText, formatSize } from './api'
import type { MessageSource } from './messageSource'

/** Модальный просмотр исходника письма: все заголовки и MIME-части как текст. */
export default function MessageSourceDialog({ folder, uid, onClose }: { folder: string; uid: number; onClose: () => void }) {
  const [source, setSource] = useState<MessageSource | null>(null)
  const [error, setError] = useState('')
  const [retry, setRetry] = useState(0)
  const [copied, setCopied] = useState(false)

  useEffect(() => {
    let live = true
    setSource(null)
    setError('')
    setCopied(false)
    api.messageSource(folder, uid).then((value) => { if (live) setSource(value) })
      .catch((e) => { if (live) setError(errorText(e)) })
    return () => { live = false }
  }, [folder, uid, retry])

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key !== 'Escape') return
      e.preventDefault()
      e.stopImmediatePropagation()
      onClose()
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [onClose])

  function copy() {
    if (!source) return
    navigator.clipboard.writeText(source.text).then(() => setCopied(true)).catch(() => setCopied(false))
  }

  return (
    <div className="modal-backdrop message-source-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="settings-modal message-source-modal" role="dialog" aria-modal="true" aria-label="Исходник письма">
        <div className="message-source-head">
          <div>
            <h2>Исходник письма</h2>
            <small>Все заголовки и MIME-части в том виде, как их получила программа</small>
          </div>
          <button className="icon-button soft" aria-label="Закрыть исходник" title="Закрыть (Esc)" onClick={onClose}><X size={18} /></button>
        </div>
        {error ? <div className="error-text message-source-error">
          <span>{error}</span>
          <button className="secondary-button" onClick={() => setRetry((n) => n + 1)}>Повторить</button>
        </div> : !source ? <div className="message-source-loading">Загрузка исходника…</div> : <>
          {source.truncated && <p className="message-source-note">
            Письмо большое ({formatSize(source.size)}), показаны первые 512 тысяч символов исходника.
          </p>}
          <pre className="message-source-text" tabIndex={0}>{source.text}</pre>
          <div className="message-source-actions">
            <button className="secondary-button" onClick={copy}><ClipboardCopy size={15} /> {copied ? 'Скопировано' : 'Скопировать'}</button>
            <button className="secondary-button" onClick={onClose}>Закрыть</button>
          </div>
        </>}
      </div>
    </div>
  )
}
