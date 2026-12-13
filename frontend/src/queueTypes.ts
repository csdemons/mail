/** Работа без сети: связь и очередь действий (см. offline.rs). */
export interface QueueItem { id: number; created: string; what: string; send: boolean; inFlight: boolean; error: string | null }
export interface QueueConflict { id: number; when: string; what: string; reason: string; canRetry: boolean }
export interface ConnectionStatus {
  online: boolean
  syncing: boolean
  available: boolean
  offlineSince: string | null
  lastError: string | null
  queueError: string | null
  items: QueueItem[]
  conflicts: QueueConflict[]
}
