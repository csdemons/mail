import type { TalkChunk, TalkMessage } from './types'

/** Обновляем только отсутствующую историю. Новые сообщения и правки из long-poll
 *  за время ожидания важнее загруженной страницы. */
export function addOlder(current: TalkMessage[], older: TalkMessage[]): TalkMessage[] {
  const byId = new Map(current.map((m) => [m.id, m]))
  for (const m of older) {
    if (!m.update && !byId.has(m.id)) byId.set(m.id, m)
  }
  if (byId.size === current.length) return current
  return [...byId.values()].sort((a, b) => a.id - b.id)
}

/** Один владелец прокрутки. Индивидуальный номер запроса нужен и для A → Б → A. */
export class TalkPaging {
  private sequence = 0
  private active = true
  activate() { this.active = true }
  cancel() { this.active = false; this.sequence++ }
  begin() {
    const id = ++this.sequence
    return () => this.active && this.sequence === id
  }
}

/** Одна страница по кнопке, до 30 страниц при переходе из поиска. */
export async function collectOlder(
  before: number, target: number | null, live: () => boolean,
  fetchPage: (before: number) => Promise<TalkChunk>,
) {
  const rows: TalkMessage[] = []
  let more = false
  for (let i = 0; i < (target === null ? 1 : 30); i++) {
    if (!live()) return null
    const page = await fetchPage(before)
    if (!live()) return null
    const next = page.messages.reduce((id, m) => m.update ? id : Math.min(id, m.id), before)
    if (next >= before) { more = false; break }
    rows.push(...page.messages)
    more = page.more
    if (!more || target === null || next <= target) break
    before = next
  }
  return { rows, more }
}
