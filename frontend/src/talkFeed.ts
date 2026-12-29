// Ориентация в ленте чата: даты, группировка сообщений и граница непрочитанного.
// Чистые функции без DOM — проверяются node-тестами.
import type { TalkMessage } from './types'

/** Ключ локального дня: сообщения одного дня идут под одним разделителем. */
export function dayKey(ts: number): string {
  const d = new Date(ts * 1000)
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`
}

/** Подпись разделителя: «Сегодня», «Вчера», «5 декабря» (год — если не текущий). */
export function dayLabel(ts: number, now: number = Date.now()): string {
  const d = new Date(ts * 1000)
  const today = new Date(now)
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime()
  const diffDays = Math.round((start(today) - start(d)) / 86_400_000)
  if (diffDays === 0) return 'Сегодня'
  if (diffDays === 1) return 'Вчера'
  const opts: Intl.DateTimeFormatOptions = { day: 'numeric', month: 'long' }
  if (d.getFullYear() !== today.getFullYear()) opts.year = 'numeric'
  return d.toLocaleDateString('ru-RU', opts)
}

/** Подряд идущие сообщения одного автора в пределах пяти минут — одна группа. */
export function shouldGroup(prev: TalkMessage, cur: TalkMessage, gapSec = 300): boolean {
  if (prev.system || cur.system || prev.deleted || cur.deleted) return false
  if (prev.authorId !== cur.authorId || prev.author !== cur.author) return false
  const gap = cur.timestamp - prev.timestamp
  return gap >= 0 && gap <= gapSec && dayKey(prev.timestamp) === dayKey(cur.timestamp)
}

/** Первое непрочитанное входящее сообщение — перед ним ставим «Новые сообщения». */
export function unreadAnchorOf(messages: TalkMessage[], readMark: number): number | null {
  if (readMark <= 0) return null
  const first = messages.find((m) => !m.own && !m.system && m.id > readMark)
  return first ? first.id : null
}

/** Смещения содержат последний элемент с полной высотой ленты. */
export function windowRange(offsets: number[], scroll: number, height: number): [number, number] {
  const count = offsets.length - 1
  const pad = Math.max(900, height * 1.5)
  function locate(y: number) {
    let lo = 0, hi = count
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2)
      if (offsets[mid + 1] <= y) lo = mid + 1
      else hi = mid
    }
    return lo
  }
  return [Math.max(0, Math.min(count - 1, locate(scroll - pad))), Math.min(count, locate(scroll + height + pad) + 1)]
}
