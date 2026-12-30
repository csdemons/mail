// Управление доступом к доске Deck: ACL-участники и их права.
import { useEffect, useState } from 'react'
import { X } from 'lucide-react'
import { api, errorText } from './api'
import type { DeckAcl, DeckBoard, DeckBoardDetails } from './types'

export default function DeckBoardAclDialog({ board, onClose, onNotice }: {
  board: DeckBoard
  onClose: () => void
  onNotice: (text: string) => void
}) {
  const [details, setDetails] = useState<DeckBoardDetails | null>(null)
  const [busy, setBusy] = useState(false)
  const [kind, setKind] = useState(0)
  const [participant, setParticipant] = useState('')
  const [edit, setEdit] = useState(true)
  const [share, setShare] = useState(false)
  const [manage, setManage] = useState(false)

  useEffect(() => {
    let live = true
    api.deckBoardDetails(board.id).then((d) => { if (live) setDetails(d) }).catch((e) => { if (live) onNotice(`Не удалось загрузить доступы: ${errorText(e)}`) })
    return () => { live = false }
  }, [board.id]) // eslint-disable-line react-hooks/exhaustive-deps

  async function refresh() {
    setDetails(await api.deckBoardDetails(board.id))
  }

  async function add() {
    if (!details || !participant.trim()) return
    setBusy(true)
    try {
      await api.deckAclAdd(board.id, kind, participant.trim(), edit, share, manage)
      setParticipant('')
      await refresh()
      onNotice('Доступ к доске добавлен.')
    } catch (e) {
      onNotice(`Не удалось добавить доступ: ${errorText(e)}`)
    } finally {
      setBusy(false)
    }
  }

  async function change(a: DeckAcl, key: 'permissionEdit' | 'permissionShare' | 'permissionManage', value: boolean) {
    if (busy || a.owner) return
    setBusy(true)
    try {
      await api.deckAclUpdate(board.id, a.id,
        key === 'permissionEdit' ? value : a.permissionEdit,
        key === 'permissionShare' ? value : a.permissionShare,
        key === 'permissionManage' ? value : a.permissionManage)
      await refresh()
    } catch (e) {
      onNotice(`Не удалось изменить доступ: ${errorText(e)}`)
    } finally {
      setBusy(false)
    }
  }

  async function remove(a: DeckAcl) {
    if (busy || a.owner || !window.confirm(`Забрать доступ у «${a.participantName || a.participantUid}»?`)) return
    setBusy(true)
    try {
      await api.deckAclDelete(board.id, a.id)
      await refresh()
      onNotice('Доступ к доске удалён.')
    } catch (e) {
      onNotice(`Не удалось удалить доступ: ${errorText(e)}`)
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="modal-backdrop nested" onMouseDown={(e) => { if (e.target === e.currentTarget && !busy) onClose() }}>
      <div className="settings-modal confirm-modal deck-ask deck-acl-modal" role="dialog" aria-label="Доступы к доске">
        <div className="compose-header"><div><strong>Доступ к доске «{board.title}»</strong></div></div>
        {details === null ? <div className="muted">Загрузка…</div> : <>
          <div className="deck-acl-list">
            {details.acl.length === 0 && <div className="muted">Отдельных доступов нет.</div>}
            {details.acl.map((a) => (
              <div key={a.id} className="deck-acl-row">
                <div className="deck-acl-name"><b>{a.participantName || a.participantUid}</b><small>{a.kind === 1 ? 'группа' : a.kind === 7 ? 'круг' : 'пользователь'}</small></div>
                {a.owner ? <span className="muted">владелец</span> : <>
                  <label><input type="checkbox" checked={a.permissionEdit} disabled={busy} onChange={(e) => void change(a, 'permissionEdit', e.target.checked)} /> Изменение</label>
                  <label><input type="checkbox" checked={a.permissionShare} disabled={busy} onChange={(e) => void change(a, 'permissionShare', e.target.checked)} /> Доступ</label>
                  <label><input type="checkbox" checked={a.permissionManage} disabled={busy} onChange={(e) => void change(a, 'permissionManage', e.target.checked)} /> Управление</label>
                  <button type="button" className="icon-button soft" aria-label={`Удалить доступ ${a.participantName || a.participantUid}`} title="Удалить доступ" disabled={busy} onClick={() => void remove(a)}><X size={13} /></button>
                </>}
              </div>
            ))}
          </div>
          <div className="deck-acl-add">
            <select aria-label="Тип участника" value={kind} onChange={(e) => setKind(Number(e.target.value))}>
              <option value={0}>Пользователь</option>
              <option value={1}>Группа</option>
            </select>
            <input aria-label="ID пользователя или группы" placeholder="ID пользователя или группы" value={participant}
              onChange={(e) => setParticipant(e.target.value)} />
            <label><input type="checkbox" checked={edit} onChange={(e) => setEdit(e.target.checked)} /> Изменение</label>
            <label><input type="checkbox" checked={share} onChange={(e) => setShare(e.target.checked)} /> Доступ</label>
            <label><input type="checkbox" checked={manage} onChange={(e) => setManage(e.target.checked)} /> Управление</label>
            <button type="button" className="primary-button small" disabled={busy || !participant.trim()} onClick={() => void add()}>Добавить</button>
          </div>
        </>}
        <div className="settings-actions">
          <button type="button" className="secondary-button" disabled={busy} onClick={onClose}>Закрыть</button>
        </div>
      </div>
    </div>
  )
}
