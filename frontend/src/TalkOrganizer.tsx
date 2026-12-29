import { useEffect, useState } from 'react'
import { canStore, type ChatDelivery } from './chatDelivery'
import type { TalkRoom, TalkMessage } from './types'
import type { MenuItem } from './PopupMenu'

export function useOrganizer(model: ChatDelivery, rooms: TalkRoom[] | null, token: string | null,
  jump: (id: number) => Promise<void>, notify: (message: string) => void) {
  const [filter, select] = useState('')
  const [ready, setReady] = useState(false)
  const [busy, setBusy] = useState(false)
  const [name, setName] = useState('')
  const [edit, setEdit] = useState(false)
  const [retry, setRetry] = useState(0)
  const [error, setError] = useState(false)
  useEffect(() => {
    let live = true
    model.loadOrganizer().then(() => { if (live) setReady(true) })
      .catch(() => { if (live) setError(true) })
    return () => { live = false }
  }, [model, retry])
  useEffect(() => { setEdit(false) }, [token])
  const room = rooms?.find((r) => r.token === token)
  const [folder, marks] = token && canStore(room) ? model.organizer.get(token) ?? ['', []] : ['', []]
  const folders = Array.from(new Set((rooms ?? []).filter(canStore)
    .map((r) => model.organizer.get(r.token)?.[0]).filter((s): s is string => !!s))).sort()
  const matches = (r: TalkRoom) => {
    if (!filter) return true
    if (filter === 'unread') return r.unread > 0
    if (filter === 'mention') return r.unreadMention
    if (filter === 'draft') return !!model.drafts.get(r.token)?.text
    if (!canStore(r)) return false
    const data = model.organizer.get(r.token)
    return filter === 'saved' ? !!data?.[1].length : data?.[0] === filter.slice(2)
  }
  async function save(next: string, ids: number[]) {
    if (!token || !canStore(room) || busy || !ready) return
    if (ids.length > 100) { notify('В беседе уже 100 закладок'); return }
    setBusy(true)
    try {
      await model.organize(token, next.trim(), ids)
      setEdit(false)
      if (next.trim() !== folder) select('')
    } catch { notify('Не удалось сохранить папку или закладки. Обновите список бесед.') }
    finally { setBusy(false) }
  }
  const actions = (r: TalkRoom, m: TalkMessage): MenuItem[] => {
    if (r.token !== token || !ready || !canStore(r) || m.deleted || m.expires || m.id <= 0) return []
    const has = marks.includes(m.id)
    return [{ label: has ? 'Убрать закладку' : 'Добавить в закладки', disabled: busy,
      onClick: () => void save(folder, has ? marks.filter((id) => id !== m.id) : [m.id, ...marks]) }]
  }
  const panel = <div style={{display:'grid',gap:5,padding:'4px 10px', maxHeight:'40%',overflow:'auto'}}>
    <select aria-label="Фильтр бесед" value={filter} onChange={(e) => select(e.target.value)}>
      <option value="">Все беседы</option><option value="unread">Непрочитанные</option>
      <option value="mention">Упоминания</option><option value="draft">Черновики сеанса</option>
      <option value="saved">С закладками</option>
      {folders.map((f) => <option key={f} value={'f:' + f}>Папка · {f}</option>)}
    </select>
    {error && <button onClick={() => { setError(false); setRetry(retry + 1) }}>Повторить загрузку папок</button>}
    {ready && canStore(room) && <>
      <button className="text-button" onClick={() => { setName(folder); setEdit(!edit) }}>
        {folder ? 'Папка · ' + folder : 'В папку…'}{model.persistent ? '' : ' (на сеанс)'}
      </button>
      {edit && <form onSubmit={(e) => { e.preventDefault(); void save(name, marks) }}>
        <input aria-label="Папка текущей беседы" list="chat-folders" maxLength={48} placeholder="Название папки"
          value={name} onChange={(e) => setName(e.target.value)} />
        <datalist id="chat-folders">{folders.map((f) => <option key={f} value={f} />)}</datalist>
        <button disabled={busy}>Сохранить</button>
        <button type="button" disabled={busy} onClick={() => void save('', marks)}>Без папки</button>
      </form>}
      {marks.length > 0 && <details><summary>Закладки беседы · {marks.length}</summary>
        {marks.map((id) => <div key={id}>
          <button className="text-button" onClick={() => void jump(id)}>К сообщению №{id}</button>
          <button disabled={busy} aria-label={'Убрать закладку ' + id} onClick={() => void save(folder, marks.filter((x) => x !== id))}>×</button>
        </div>)}
      </details>}
    </>}
  </div>
  return {panel, matches, actions}
}
