import { Trash2 } from 'lucide-react'
import type { DeletePlan } from './mailDelete'

/** Подтверждение безвозвратного удаления писем. */
export interface ConfirmDeleteDialogProps {
  setConfirmDelete: React.Dispatch<React.SetStateAction<DeletePlan | null>>
  confirmDelete: DeletePlan
  deleteNow: (plan: DeletePlan) => Promise<void>
}

export default function ConfirmDeleteDialog({ setConfirmDelete, confirmDelete, deleteNow }: ConfirmDeleteDialogProps) {
  return (
    <div className="modal-backdrop" onMouseDown={(e) => { if (e.target === e.currentTarget) setConfirmDelete(null) }}>
      <div className="settings-modal confirm-modal" role="alertdialog" aria-label="Подтверждение удаления">
        <strong>Подтвердите удаление</strong>
        {confirmDelete.toTrash > 0 && <p>В корзину — {confirmDelete.toTrash}.</p>}
        <p>Безвозвратно — {confirmDelete.permanent}. Если сервер не поддерживает выборочную очистку, письма останутся помеченными к удалению.</p>
        {confirmDelete.groups.map(({ items, target }) => (
          <div key={items[0].folder}>{items[0].folder} · {items.length === 1 ? items[0].subject || '(без темы)' : items.length} — {target.permanent ? 'безвозвратно' : 'в корзину'}</div>
        ))}
        <div className="settings-actions">
          <button className="secondary-button" autoFocus onClick={() => setConfirmDelete(null)}>Отмена</button>
          <button className="primary-button danger-button" onClick={() => void deleteNow(confirmDelete)}><Trash2 size={15} /> Удалить</button>
        </div>
      </div>
    </div>
  )
}
