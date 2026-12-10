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
