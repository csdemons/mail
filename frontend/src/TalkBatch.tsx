import { useEffect, useRef, useState } from 'react'
import { Check, Copy, Forward, Search, X } from 'lucide-react'
import Avatar from './Avatar'
import type { TalkRoom, TalkMessage } from './types'
import type { ChatDelivery } from './chatDelivery'
import { asText, forwardPlan, forwardSteps, MAX_PICK, MAX_TARGETS, selectable, toggleIds } from './talkSelection'
import './talkBatch.css'

export function useBatch(token: string | null, messages: TalkMessage[], notify: (s: string) => void) {
  const [picked, pick] = useState<number[]>([])
  const [sending, setSending] = useState<number[]>([])
  const anchor = useRef<number | null>(null)
  function clear() { pick([]); setSending([]); anchor.current = null }
  useEffect(() => { clear() }, [token])
  const selected = messages.filter((m) => selectable(m) && picked.includes(m.id))
  const forwarding = messages.filter((m) => sending.includes(m.id))
  function toggle(id: number, range = false) {
    const next = toggleIds(selected.map((m) => m.id), id, range ? anchor.current : null, messages)
    if (next.length > MAX_PICK) { notify('Выберите не более 50 сообщений.'); return }
    pick(next)
    if (!range) anchor.current = id
  }
  function forward(m?: TalkMessage) { setSending(m ? [m.id] : selected.map((x) => x.id)) }
  const cancel = () => setSending([])
  return { selected, toggle, clear, forward, cancel, forwarding, count: sending.length }
}
type Batch = ReturnType<typeof useBatch>

export function BatchBar({ batch, copy }: { batch: Batch; copy: (s: string) => void }) {
  if (!batch.selected.length) return null
  return <div className="talk-batch" role="toolbar" aria-label="Выбранные сообщения">
    <strong>Выбрано {batch.selected.length}</strong>
    <button className="text-button" onClick={() => copy(batch.selected.map(asText).join('\n\n'))}><Copy size={15} /> Копировать</button>
    <button className="text-button" onClick={() => batch.forward()}><Forward size={15} /> Переслать</button>
    <button className="icon-button" aria-label="Снять выделение" onClick={batch.clear}><X size={16} /></button>
  </div>
}

export function ForwardDialog({ rooms, room, batch, model, notify }: {
  rooms: TalkRoom[]; room: TalkRoom; batch: Batch; model: ChatDelivery; notify: (t: string) => void
}) {
  const [q, search] = useState('')
  const [targets, choose] = useState<string[]>([])
  const [comment, setComment] = useState('')
  const [status, report] = useState('')
  const [busy, setBusy] = useState(false)
  const [locked, lock] = useState(false)
  const cancelled = useRef(false)
  const inFlight = useRef(false)
  const messages = batch.forwarding
  const hasFiles = messages.some((m) => m.files.length)
  const list = rooms.filter((r) => !r.readOnly && r.name.toLowerCase().includes(q.trim().toLowerCase()))
  useEffect(() => { cancelled.current = false; return () => { cancelled.current = true } }, [])
  function close() { if (!inFlight.current) batch.cancel() }
  async function send() {
    if (inFlight.current || locked) return
    let done = 0
    let total = 0
    let destination: TalkRoom | undefined
    try {
      if (messages.length !== batch.count || targets.some((t) => !rooms.some((r) => r.token === t && !r.readOnly))) {
        throw Error('Список изменился. Проверьте сообщения и беседы.')
      }
      const steps = forwardPlan(room.token, messages, targets, comment)
      total = steps.length
      inFlight.current = true
      setBusy(true)
      report('Отправка…')
      await forwardSteps(steps, (step) => {
        destination = rooms.find((r) => r.token === step.target)
        return model.forward(step)
      }, (n) => {
        done = n
        if (!cancelled.current) report('Отправлено ' + n + ' из ' + total)
      }, () => cancelled.current)
      if (!cancelled.current) {
        batch.clear()
        notify('Пересылка завершена. Бесед — ' + targets.length)
      }
    } catch (e) {
      if (cancelled.current) return
      const failed = total > 0
      const detail = e instanceof Error ? e.message : String(e)
      if (failed) lock(true)
      report(failed ? 'Подтверждено ' + done + ' из ' + total + '. Проверьте «' + destination?.name + '» перед повтором. ' + detail : detail)
    } finally {
      inFlight.current = false
      if (!cancelled.current) setBusy(false)
    }
  }
  return <div className="modal-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) close() }}>
    <div className="settings-modal talk-new-modal talk-forward" role="dialog" aria-modal="true" aria-label="Переслать сообщение"
      onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); close() } }}>
      <div className="compose-header"><div><strong>Переслать сообщения</strong>
        <small>Сообщений — {batch.count} · Бесед — {targets.length}</small></div>
        <button className="icon-button" disabled={busy} onClick={close} aria-label="Закрыть"><X size={18} /></button></div>
      <div className="talk-forward-preview">{messages.map((m) => <div key={m.id}>{asText(m).slice(0, 170)}</div>)}</div>
      {hasFiles && <small>Получатели получат доступ к исходным файлам в Nextcloud.</small>}
      {room.sensitive && <strong>Конфиденциальная беседа. Проверьте получателей.</strong>}
      <label className="search-box"><Search size={16} /><input autoFocus aria-label="Найти беседу" value={q} onChange={(e) => search(e.target.value)} placeholder="Найти беседу" /></label>
      <div className="talk-user-list">
        {list.map((r) => {
          const on = targets.includes(r.token)
          return <button key={r.token} className="message-row" aria-pressed={on} disabled={busy || locked || (!on && targets.length >= MAX_TARGETS)}
            onClick={() => choose(on ? targets.filter((v) => v !== r.token) : [...targets, r.token])}>
            <Avatar kind={r.kind === 1 ? undefined : 'room'} id={r.peer || r.token} name={r.name} />
            <span className="sender-name">{r.name}</span>{on && <Check size={18} />}</button>
        })}
        {!list.length && <span className="muted">Нет доступных бесед</span>}
      </div>
      <small>{targets.map((t) => rooms.find((r) => r.token === t)?.name).join(' · ')}</small>
      <input placeholder="Добавить комментарий" aria-label="Комментарий" value={comment} disabled={busy || locked}
        maxLength={1000} onChange={(e) => setComment(e.target.value)} />
      {status && <small role="status">{status}</small>}
      <div className="settings-actions">
        <button className="secondary-button" disabled={busy} onClick={close}>{locked ? 'Закрыть' : 'Отмена'}</button>
        <button className="primary-button" disabled={busy || locked || !targets.length} onClick={() => void send()}>Переслать</button>
      </div>
    </div>
  </div>
}
