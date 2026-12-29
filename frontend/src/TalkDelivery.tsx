import { useEffect, useMemo, useSyncExternalStore } from 'react'
import { api } from './api'
import { ChatDelivery, type Pending } from './chatDelivery'
import type { MailScope } from './mailDelete'
import type { NcStatus, TalkRoom } from './types'
import './talkDelivery.css'

export function useChatDelivery(scope: MailScope, nc: NcStatus | null) {
  const id = nc?.connected ? nc.chatId : ''
  const model = useMemo(() => new ChatDelivery(scope.session + '/' + id, (action) =>
    api.talkLocal(scope, id, action)), [scope.key, scope.session, id])
  useEffect(() => {
    if (!id) return
    const stop = model.start()
    const reload = () => model.resync()
    window.addEventListener('offline-store-changed', reload)
    return () => { window.removeEventListener('offline-store-changed', reload); stop() }
  }, [model, id])
  return model
}

const title = {
  waiting: 'В очереди', sending: 'Отправляется', uncertain: 'Проверьте доставку',
  blocked: 'Отправка недоступна. Проверьте права и настройки беседы.',
}

export function TalkDelivery({ model, token, rooms }: { model: ChatDelivery; token: string | null; rooms: TalkRoom[] | null }) {
  const { items, busy, error, failed } = useSyncExternalStore(model.subscribe, model.snapshot)
  const here = items.filter((m) => m.token === token)
  const elsewhere = items.filter((m) => m.token !== token)
  const copies = failed.filter((m) => m.token === token)
  if (!items.length && !error && !copies.length) return null
  const row = (m: Pending) => (
    <div key={m.id} className="talk-out-row">
      <span>{m.token !== token && <strong>{rooms?.find((r) => r.token === m.token)?.name ?? 'Недоступная беседа'} · </strong>}{m.text}</span>
      <small>{title[m.phase]}</small>
      {m.token === token && (m.phase === 'uncertain' || m.phase === 'blocked') &&
        <button className="text-button" onClick={() => {
          if (window.confirm('Проверьте ленту. Если сообщение уже дошло, повтор создаст копию. Отправить ещё раз?')) void model.resolve(m.id, true)
        }}>Повторить</button>}
      {m.phase !== 'sending' && <button className="text-button" onClick={() => {
        if (window.confirm('Удалить локальную запись? Это не удалит уже доставленное сообщение.')) void model.resolve(m.id, false)
      }}>Убрать</button>}
    </div>
  )
  return <section className="talk-outgoing" aria-label="Исходящие сообщения">
    <div className="talk-out-row" role="status">
      <b>Исходящие · {items.length}</b>
      {error && <span>{error}</span>}
      <button className="text-button" disabled={busy} onClick={() => void model.flush()}>{busy ? 'Синхронизация…' : 'Проверить связь'}</button>
    </div>
    {copies.map((item, index) => <div key={index} className="talk-out-row">
      <small>Проверьте доставку · копия до выхода</small>
      <textarea aria-label="Текст без подтверждения" readOnly value={item.text} onFocus={(e) => e.currentTarget.select()} />
      <button type="button" className="text-button" onClick={() => model.dismissFailed(item)}>Убрать копию</button>
    </div>)}
    {here.map(row)}
    {!!elsewhere.length && <details><summary>Другие беседы · {elsewhere.length}</summary>{elsewhere.map(row)}</details>}
  </section>
}
