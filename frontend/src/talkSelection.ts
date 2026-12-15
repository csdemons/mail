import type { TalkMessage } from './types'

export const MAX_PICK = 50
export const MAX_TARGETS = 10
export const MAX_POSTS = 100

export const selectable = (m: TalkMessage) => m.id > 0 && !m.deleted && !m.system && (!m.expires || m.expires > Date.now() / 1000)
export function toggleIds(old: number[], id: number, anchor: number | null, list: TalkMessage[]) {
  const valid = list.filter(selectable).map((m) => m.id)
  const a = anchor === null ? -1 : valid.indexOf(anchor)
  const b = valid.indexOf(id)
  if (b < 0) return old
  if (a < 0 && old.includes(id)) return old.filter((n) => n !== id)
  const next = new Set(old)
  for (const n of a < 0 ? [id] : valid.slice(Math.min(a, b), Math.max(a, b) + 1)) next.add(n)
  return valid.filter((n) => next.has(n))
}

export function asText(m: TalkMessage) {
  return [m.author, m.text, m.poll?.question, ...m.files.map((f) => '📎 ' + f.name)].filter(Boolean).join('\n')
}

export function quote(text: string, author: string) {
  const block = author.replace(/[\r\n]/g, ' ') + ':\n' + text.trim()
  return block.replace(/@/g, '@\u200b').split(/\r?\n/).map((line) => '> ' + line).join('\n') + '\n\n'
}

/** Оба конца выделения должны быть в одном текстовом блоке того же сообщения. */
export function fragment(id: number, selection = window.getSelection()): string {
  if (!selection || selection.rangeCount !== 1 || selection.isCollapsed) return ''
  const range = selection.getRangeAt(0)
  const node = range.startContainer
  const block = (node.nodeType === 1 ? node as Element : node.parentElement)?.closest('.talk-text')
  if (!block || block.closest('.talk-msg')?.getAttribute('data-id') !== String(id)
    || !block.contains(range.endContainer)) return ''
  return selection.toString().trim()
}

export type ForwardSource = { token: string; id: number; authorId: string; text: string; files: string[]; part: number }
export type ForwardAction = { kind: 'forward'; target: string; source: ForwardSource | null; comment: string }

export function forwardPlan(token: string, messages: TalkMessage[], targets: string[], comment: string): ForwardAction[] {
  const steps: ForwardAction[] = []
  const unique = [...new Set(targets)]
  if (!messages.length || messages.length > MAX_PICK || !unique.length || unique.length > MAX_TARGETS) throw Error('Проверьте выбор сообщений и бесед.')
  for (const target of unique) {
    for (const m of messages) {
      if (!selectable(m) || m.expires) throw Error('Удалённые и исчезающие сообщения переслать нельзя.')
      if (m.poll) throw Error('Опрос нельзя переслать. Снимите его выделение.')
      if (!m.text && !m.files.length) throw Error('В сообщении нет доступного текста или файлов.')
      if (m.files.some((f) => !f.id || !f.path)) throw Error('Нет доступа к вложению. Выберите другое сообщение.')
      const files = m.files.map((f) => f.id)
      for (let part = 0; part < Math.max(1, files.length); part++) {
        steps.push({ kind: 'forward', target, source: { token, id: m.id, authorId: m.authorId, text: m.text, files, part }, comment: '' })
        if (steps.length > MAX_POSTS) throw Error('Сократите выбор до 100 отправлений.')
      }
    }
    if (comment.trim()) steps.push({ kind: 'forward', target, source: null, comment: comment.trim() })
  }
  if (steps.length > MAX_POSTS) throw Error('Сократите выбор до 100 отправлений.')
  return steps
}

// Подтверждённые операции не повторяем. При ошибке останавливаемся, чтобы пользователь проверил доставку.
export async function forwardSteps(steps: ForwardAction[], post: (step: ForwardAction) => Promise<void>,
  progress: (done: number) => void, cancelled: () => boolean) {
  for (const [i, step] of steps.entries()) {
    if (cancelled()) return
    await post(step)
    progress(i + 1)
  }
}
