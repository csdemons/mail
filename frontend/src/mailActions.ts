import { api, errorText, formatFullDate } from './api'
import { sharedMailboxOf } from './FolderPicker'
import type { Draft, Folder, MessageDetail, MessageSummary } from './types'

export function senderLabel(m: Pick<MessageSummary, 'fromName' | 'fromAddress'>): string {
  return m.fromName || m.fromAddress || '(без отправителя)'
}

export function initials(value: string) {
  return value.trim().slice(0, 1).toUpperCase() || '?'
}

/** Адрес из строки «Имя <a@b.ru>» или «a@b.ru». */
export function addressOf(entry: string): string {
  const m = entry.match(/<([^>]+)>/)
  return (m ? m[1] : entry).trim().toLowerCase()
}

/** Черновик пересылки вместе с вложениями исходного письма. Если вложения
 *  приложить не удалось, черновик всё равно открывается — с объяснением в `error`. */
export async function forwardDraft(m: MessageDetail, me: string, signature = ''): Promise<{ draft: Draft; error: string | null }> {
  const draft = buildDraft('forward', m, me, signature)
  if (!m.attachments || m.attachments.length === 0) return { draft, error: null }
  try {
    return { draft: { ...draft, files: await api.forwardAttachments(m.folder, m.uid) }, error: null }
  } catch (e) {
    return { draft, error: `Вложения исходного письма не приложены: ${errorText(e)}` }
  }
}

const withPrefix = (prefix: string, subj: string) =>
  new RegExp(`^${prefix}:`, 'i').test(subj.trim()) ? subj.trim() : `${prefix}: ${subj.trim()}`

const escapeHtml = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
const textHtml = (text: string) => text.split('\n').map((line) => `<div>${escapeHtml(line) || '<br>'}</div>`).join('')

/** Черновик ответа, ответа всем или пересылки. `me` — свой адрес (исключается из «Ответить всем»). */
/** Подпись — над цитатой (как в Outlook), отделена стандартной строкой «-- ». */
export function withSignature(body: string, signature: string): string {
  const sig = signature.trim()
  return sig ? `\n\n-- \n${sig}${body}` : body
}

export function buildDraft(mode: 'reply' | 'replyAll' | 'forward', m: MessageDetail, me: string, signature = ''): Draft {
  const sender = m.fromName ? `${m.fromName} <${m.fromAddress}>` : m.fromAddress
  const header = `${formatFullDate(m.date)}, ${senderLabel(m)} пишет:`
  if (mode === 'forward') {
    const forwarded = `---------- Пересланное сообщение ----------\nОт: ${sender}\nДата: ${formatFullDate(m.date)}\nТема: ${m.subject}\nКому: ${m.to.join(', ')}${m.cc.length ? `\nКопия: ${m.cc.join(', ')}` : ''}`
    const prefix = withSignature('', signature) + `\n\n${forwarded}\n\n`
    return {
      mode,
      to: '',
      cc: '',
      bcc: '',
      subject: withPrefix('Fwd', m.subject),
      body: prefix + m.bodyText,
      // HTML сохраняет встроенные картинки (data:-адреса); Composer заново приложит их
      // к письму как inline-части. Без этого при пересылке оставался только текст.
      html: m.bodyHtml ? textHtml(prefix) + m.bodyHtml : undefined,
      inReplyTo: null,
      references: null,
    }
  }
  const primary = m.replyTo ?? sender
  let to = primary
  let cc = ''
  if (mode === 'replyAll') {
    // `me` — свой адрес и (через запятую) адрес подключённого ящика, из которого отвечают.
    const seen = new Set([...me.split(',').map((x) => x.trim().toLowerCase()).filter(Boolean), ...primary.split(',').map(addressOf)])
    const pick = (list: string[]) => list.filter((e) => {
      const a = addressOf(e)
      if (!a || seen.has(a)) return false
      seen.add(a)
      return true
    })
    const others = pick(m.to)
    to = [primary, ...others].join(', ')
    cc = pick(m.cc).join(', ')
  }
  return {
    mode,
    to: to ? `${to}, ` : '',
    cc: cc ? `${cc}, ` : '',
    bcc: '',
    subject: withPrefix('Re', m.subject),
    body: withSignature('', signature) + `\n\n${header}\n${m.bodyText.split('\n').map((l) => `> ${l}`).join('\n')}`,
    inReplyTo: m.messageId,
    references: [m.references, m.messageId].filter(Boolean).join(' ') || null,
  }
}

const ARCHIVE_NAMES = ['archive', 'archives', 'архив']

/** Папка «Архив» того же ящика; если её нет — создаётся («Archive» в корне ящика). */
export async function ensureArchive(scope: import('./mailDelete').MailScope, folders: Folder[], folderId: string): Promise<{ id: string; created: boolean }> {
  const folder = folders.find((f) => f.id === folderId)
  const box = folder ? sharedMailboxOf(folders, folder) : null
  const same = folders.filter((f) => f.selectable && sharedMailboxOf(folders, f) === box)
  const found = same.find((f) => f.role === 'archive')
    ?? same.find((f) => ARCHIVE_NAMES.includes(f.name.toLowerCase()) && f.depth === (box ? 2 : 0))
  if (found) return { id: found.id, created: false }
  const id = box ? `${box}/Archive` : 'Archive'
  await api.createFolder(scope, id)
  return { id, created: true }
}
