import type { MessageSummary } from './types'

export type MailScope = { key: string; session: string }
export type DeleteTarget = { permanent: false; trash: string } | { permanent: true; trash: null }
// И клавиша Shift+Delete, и удаление из самой корзины требуют диалога.
export function deleteTarget(folder: string, trash: string | undefined, force: boolean): DeleteTarget {
  return !force && trash && trash !== folder
    ? { permanent: false, trash }
    : { permanent: true, trash: null }
}

export type DeletePlan = {
  scope: MailScope
  groups: { items: MessageSummary[]; target: DeleteTarget }[]
  toTrash: number
  permanent: number
}

/** Что именно произошло при удалении писем на сервере. */
export type DeleteOutcome =
  | 'noop'
  | 'movedToTrash'
  | 'copiedToTrashSourceMarked'
  | 'permanentlyDeleted'
  | 'markedForDeletion'
  | 'queued'

/** Понятное пользователю сообщение для каждого исхода удаления. */
export const deleteNotice: Record<DeleteOutcome, string> = {
  noop: 'Нет писем для удаления.',
  movedToTrash: 'Перемещено в корзину.',
  copiedToTrashSourceMarked: 'Скопировано в корзину. Оригиналы помечены к удалению.',
  permanentlyDeleted: 'Удалено безвозвратно.',
  markedForDeletion: 'Помечено к удалению на сервере.',
  queued: 'Удаление поставлено в очередь.',
}
