// Архивные карточки доски Deck: API отдаёт их по колонкам отдельным списком.
import { useEffect, useState } from 'react'
import { ArchiveRestore, X } from 'lucide-react'
import { api, errorText } from './api'
import type { DeckCard, DeckStack } from './types'

export default function DeckArchiveDialog({ boardId, onClose, onOpen }: {
  boardId: number
  onClose: () => void
  onOpen: (card: DeckCard) => void
}) {
  const [stacks, setStacks] = useState<DeckStack[] | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    let live = true
    api.deckArchivedStacks(boardId).then((list) => { if (live) setStacks(list) }).catch((e) => { if (live) setError(errorText(e)) })
    return () => { live = false }
  }, [boardId])

  return (
    <div className="modal-backdrop nested" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose() }}>
      <div className="settings-modal confirm-modal deck-ask deck-archive-modal" role="dialog" aria-label="Архивные карточки">
        <div className="compose-header"><div><strong>Архивные карточки</strong></div></div>
        {error && <div className="inline-warning" role="alert">{error}</div>}
        {stacks === null && !error && <div className="muted">Загрузка…</div>}
        {stacks?.length === 0 && <div className="muted">Архивных карточек нет.</div>}
        <div className="deck-archive-list">
          {stacks?.map((s) => (
            <div key={s.id} className="deck-archive-stack">
              <div className="deck-archive-head"><ArchiveRestore size={14} /> {s.title} <span className="muted">{s.cards.length}</span></div>
              {s.cards.map((c) => (
                <button type="button" key={c.id} className="deck-archive-card" onClick={() => { onClose(); onOpen(c) }}>
                  <span>{c.title}</span>{c.labels.map((l) => <i key={l.id} style={{ background: `#${l.color}` }} title={l.title} />)}
                </button>
              ))}
            </div>
          ))}
        </div>
        <div className="settings-actions">
          <button type="button" className="secondary-button" onClick={onClose}><X size={14} /> Закрыть</button>
        </div>
      </div>
    </div>
  )
}
