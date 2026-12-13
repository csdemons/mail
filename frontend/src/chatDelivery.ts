import type { TalkRoom, TalkMessage } from './types'

export type Draft = { text: string; mentions: [string, string][] }
export type Pending = {
  id: string; token: string; text: string; silent: boolean; replyTo: number | null
  phase: 'waiting' | 'sending' | 'uncertain' | 'blocked'; created: number
}
export type LocalAction =
  | { kind: 'rooms' | 'list' | 'flush' }
  | { kind: 'open'; token: string }
  | { kind: 'draft'; token: string; draft: Draft }
  | { kind: 'submit'; token: string; text: string; replyTo: number | null; silent: boolean }
  | { kind: 'resolve'; id: string; retry: boolean }

type Readout = { items: Pending[]; drafts: number }
type Snapshot = { draft: Draft | null; messages: TalkMessage[] }
type Request = <T>(action: LocalAction) => Promise<T>
const message = (e: unknown) => e instanceof Error ? e.message : String(e)
export const canStore = (room?: TalkRoom) => Boolean(room && !room.sensitive && !room.messageExpiration)

export class ChatDelivery {
  drafts = new Map<string, Draft>()
  lastRoom: string | null = null
  private listeners = new Set<() => void>()
  private state = { items: [] as Pending[], error: '', busy: false }
  private version = 0
  private running = false
  private stopped = true
  private timer?: ReturnType<typeof setTimeout>
  private chain = Promise.resolve()
  private pendingDrafts = new Map<string, ReturnType<typeof setTimeout>>()
  private available: boolean | undefined
  constructor(readonly key: string, private request: Request) {}

  subscribe = (fn: () => void) => { this.listeners.add(fn); return () => { this.listeners.delete(fn) } }
  snapshot = () => this.state
  private patch(change: Partial<typeof this.state>) {
    this.state = { ...this.state, ...change }
    this.listeners.forEach((f) => f())
  }

  private serial<T>(f: () => Promise<T>): Promise<T> {
    const next = this.chain.then(f)
    this.chain = next.then(() => undefined, () => undefined)
    return next
  }

  private async refresh() {
    const v = ++this.version
    const list = await this.request<Readout | null>({ kind: 'list' })
    if (v !== this.version) return
    this.available = list !== null
    this.patch({ items: list?.items ?? [] })
  }

  resync() { void this.refresh().catch((e) => this.patch({ error: message(e) })) }

  start() {
    this.stopped = false
    void this.refresh().then(() => this.wake()).catch((e) => this.patch({ error: message(e) }))
    return () => {
      this.stopped = true
      clearTimeout(this.timer)
      for (const token of this.pendingDrafts.keys()) this.saveNow(token)
    }
  }

  private wake(ms = 0) {
    if (this.stopped || this.running) return
    clearTimeout(this.timer)
    if (this.state.items.some((m) => m.phase === 'waiting' || m.phase === 'sending')) {
      this.timer = setTimeout(() => void this.flush(), ms)
    }
  }

  flush = async () => {
    if (this.running || this.stopped) return
    this.running = true
    this.patch({ busy: true })
    let delay = 300
    let reading = false
    const timer = setInterval(() => {
      if (!reading) {
        reading = true
        void this.refresh().catch(() => undefined).finally(() => { reading = false })
      }
    }, 1000)
    try {
      await this.request({ kind: 'flush' })
      this.patch({ error: '' })
    } catch (e) {
      delay = 15_000
      this.patch({ error: message(e) })
    } finally {
      clearInterval(timer)
      try { await this.refresh() } catch (e) {
        delay = 15_000
        this.patch({ error: message(e) })
      }
      this.running = false
      this.patch({ busy: false })
      this.wake(delay)
    }
  }

  rooms = () => this.request<TalkRoom[] | null>({ kind: 'rooms' })
  open = (token: string) => this.serial(() => this.request<Snapshot | null>({ kind: 'open', token }))

  save(token: string, draft: Draft) {
    this.drafts.set(token, draft)
    clearTimeout(this.pendingDrafts.get(token))
    this.pendingDrafts.set(token, setTimeout(() => this.saveNow(token), 300))
  }
  saveNow(token: string) {
    if (!this.pendingDrafts.has(token)) return
    clearTimeout(this.pendingDrafts.get(token))
    this.pendingDrafts.delete(token)
    const draft = this.drafts.get(token)
    if (!draft || this.available === false) return
    void this.serial(async () => {
      if (this.available === undefined) await this.refresh()
      if (this.available) await this.request({ kind: 'draft', token, draft })
    }).catch((e) => this.patch({ error: message(e) }))
  }

  // Дожидаемся локального commit. Сетевой запрос не блокирует ввод следующего сообщения.
  async submit(token: string, text: string, replyTo: number | null, silent: boolean) {
    const submitted = this.drafts.get(token)
    return this.serial(async () => {
      if (this.available === undefined) await this.refresh()
      if (!this.available) return false
      if (this.drafts.get(token) === submitted) {
        clearTimeout(this.pendingDrafts.get(token))
        this.pendingDrafts.delete(token)
      }
      let items: Pending[]
      try { items = await this.request<Pending[]>({ kind: 'submit', token, text, replyTo, silent }) }
      catch (e) {
        const draft = this.drafts.get(token)
        if (draft) this.save(token, draft)
        throw e
      }
      ++this.version
      this.patch({ items })
      this.wake()
      return true
    })
  }
  resolve = async (id: string, retry: boolean) => {
    try {
      await this.serial(async () => {
        const items = await this.request<Pending[]>({ kind: 'resolve', id, retry })
        ++this.version
        this.patch({ items, error: '' })
        this.wake()
      })
    } catch (e) { this.patch({ error: message(e) }) }
  }
}
