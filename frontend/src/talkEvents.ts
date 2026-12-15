import type { ChatDelivery } from './chatDelivery'

export type EventRequest =
  | { op: 'join'; token: string }
  | { op: 'typing'; active: boolean }
  | { op: 'leave' | 'pull' | 'watch' | 'stop' }

export type TypingPage = {
  online: string[]
  events: { key: string; name: string; active: boolean }[]
}
export type Writers = Map<string, { name: string; until: number }>

export function updateWriters(old: Writers, now: number, page?: TypingPage): Writers {
  const online = page && new Set(page.online)
  const next = new Map([...old].filter(([key, w]) => now < w.until && (!online || online.has(key))))
  for (const event of page?.events ?? []) {
    if (event.active && online?.has(event.key)) next.set(event.key, { name: event.name, until: now + 12000 })
    else next.delete(event.key)
  }
  return next
}

export function typingLabel(writers: Writers) {
  const names = [...new Set([...writers.values()].map((x) => x.name))]
  if (names.length === 0) return ''
  if (names.length === 1) return names[0] + ' печатает…'
  return names.slice(0, 2).join(', ') + (names.length > 2 ? ' и ещё ' + (names.length - 2) : '') + ' печатают…'
}

let serial = 0
export const ownerKey = () => Date.now().toString(36) + '-' + (++serial) + '-' + Math.random().toString(36).slice(2)

// Пуш — сигнал перечитать штатные уведомления. Текст и адресаты поступают только из OCS.
export function watchPush(model: ChatDelivery, wake: () => void) {
  const owner = ownerKey()
  let stopped = false
  let timer: ReturnType<typeof setTimeout>
  let delay = 3000
  async function watch() {
    if (stopped) return
    try {
      const result = await model.live<string>(owner, { op: 'watch' })
      if (stopped) return
      delay = 3000
      if (result === 'changed') wake()
      timer = setTimeout(watch, result === 'off' ? 600000 : result === 'changed' ? 350 : 0)
    } catch {
      if (stopped) return
      timer = setTimeout(watch, delay)
      delay = Math.min(delay * 2, 120000)
    }
  }
  void watch()
  return () => {
    stopped = true
    clearTimeout(timer)
    void model.live(owner, { op: 'stop' }).catch(() => undefined)
  }
}
