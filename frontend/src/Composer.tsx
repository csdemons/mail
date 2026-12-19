import { useEffect, useMemo, useRef, useState } from 'react'
import { DateTimeField } from './DateField'
import { AlertTriangle, CalendarClock, Check, ChevronDown, Cloud, CloudOff, FileText, Loader2, MailCheck, Maximize2, Minus, Paperclip, PenLine, Send, Trash2, X } from 'lucide-react'

import { api, errorText, formatSize, TYPING_PAUSE_MS } from './api'
import RichEditor, { type RichEditorHandle } from './RichEditor'
import NcFilePicker from './NcFilePicker'
import type { Contact, Draft, Identity, MailTemplate, PickedFile, SignatureSet } from './types'
import { composeWrap } from './appearance'
import { loadTrusted, trustAddresses } from './trustedRecipients'
import { checkRecipients, fillTemplate, newDraftKey, signatureById, signatureHtml, TEMPLATE_VARS, templateValues, type ExternalCheck } from './drafting'
import { formatWhen, loadSendPrefs, localInputValue, schedulePresets } from './sending'
import { fileToBase64 } from './mailTools'
import { attachmentsFromPaste } from './pasteAttachments'
import { isFilePaste } from './pasteClipboard'
import { newCid, outboundInline, restoreInline, type InlineImage } from './inlineImages'
import { useAutoGrow } from './useAutoGrow'

interface Props {
  from: string
  draft: Draft
  contacts: Contact[]
  /** Nextcloud подключён — можно вставлять ссылки на файлы вместо вложений. */
  ncConnected?: boolean
  onClose: () => void
  onSent: (notice: string) => void
  /** Письмо ушло в «окно отмены»: родитель показывает отсчёт и может вернуть его в редактор. */
  onQueued?: (id: number, snapshot: Draft, delaySecs: number) => void
  /** Подписи учётной записи (выбор подписи в окне письма). */
  signatures?: SignatureSet | null
  /** Копия несохранённого письма на компьютере на случай сбоя (только главное окно). */
  recovery?: boolean
  /** Проверка адресатов перед отправкой (политика администратора). */
  recipientPolicy?: { internalDomains: string[]; mode: 'smart' | 'always' | 'off' }
  /** Окно письма свёрнуто в полоску внизу — можно работать с почтой, письмо не теряется. */
  minimized?: boolean
  onMinimize?: (min: boolean) => void
}

/** Автосохранение в «Черновики» — не чаще раза в полминуты, пока письмо меняется. */
const AUTOSAVE_MS = 30_000
/** Копия на компьютере — через пару секунд после изменения. */
const RECOVERY_MS = 2_000

/** Домены, с которыми уже переписывались (для проверки адресатов), — один раз за сеанс. */
let knownDomainsCache: Promise<Set<string>> | null = null
function knownDomains(): Promise<Set<string>> {
  knownDomainsCache ??= api.counterparties()
    .then((list) => new Set(list.map((c) => c.domain.toLowerCase())))
    .catch(() => { knownDomainsCache = null; return new Set<string>() })
  return knownDomainsCache
}

const TITLES: Record<Draft['mode'], string> = {
  new: 'Новое сообщение',
  reply: 'Ответить на письмо',
  replyAll: 'Ответить всем',
  forward: 'Переслать письмо',
}

/** Последний (редактируемый) адрес в строке «a@b.ru, Иван» → «Иван». */
function currentToken(value: string): string {
  const parts = value.split(/[,;]/)
  return parts[parts.length - 1].trim()
}

function replaceToken(value: string, replacement: string): string {
  const idx = Math.max(value.lastIndexOf(','), value.lastIndexOf(';'))
  const head = idx >= 0 ? `${value.slice(0, idx + 1)} ` : ''
  return `${head}${replacement}, `
}

/** Предел высоты поля адресатов: около пяти строк, дальше список прокручивается. */
const ADDRESSES_MAX_PX = 110

function RecipientField({ label, value, onChange, contacts, autoFocus, className }: {
  label: string
  value: string
  onChange: (v: string) => void
  contacts: Contact[]
  autoFocus?: boolean
  className?: string
}) {
  const [focused, setFocused] = useState(false)
  const [remote, setRemote] = useState<{ q: string; list: Contact[] }>({ q: '', list: [] })
  const [searching, setSearching] = useState(false)
  // Список адресатов виден целиком: поле растёт до пяти строк, дальше прокручивается.
  const fieldRef = useRef<HTMLTextAreaElement>(null)
  useAutoGrow(fieldRef, value, ADDRESSES_MAX_PX)
  const token = currentToken(value).toLowerCase()

  // Поиск на сервере (корпоративная книга не отдаёт список целиком), с паузой после ввода.
  useEffect(() => {
    if (!focused || token.length < 2 || token.includes('@') && token.includes('>')) return
    let cancelled = false
    const t = setTimeout(() => {
      setSearching(true)
      api.searchContacts(token)
        .then((list) => { if (!cancelled) setRemote({ q: token, list }) })
        .catch(() => { if (!cancelled) setRemote({ q: token, list: [] }) })
        .finally(() => { if (!cancelled) setSearching(false) })
    }, TYPING_PAUSE_MS)
    return () => { cancelled = true; clearTimeout(t) }
  }, [token, focused])

  const suggestions = useMemo(() => {
    if (token.length < 2) return []
    const out: { label: string; value: string; hint: string }[] = []
    const seen = new Set<string>()
    const pool = [...contacts, ...(remote.q && token.startsWith(remote.q) || remote.q === token ? remote.list : [])]
    for (const c of pool) {
      for (const email of c.emails) {
        const key = email.toLowerCase()
        if (seen.has(key)) continue
        const hay = [c.fullName, email, c.org ?? '', c.title ?? ''].join(' ').toLowerCase()
        if (!hay.includes(token)) continue
        seen.add(key)
        const name = c.fullName && c.fullName !== email ? c.fullName : ''
        out.push({ label: name ? `${name} <${email}>` : email, value: name ? `${name} <${email}>` : email, hint: [c.title, c.org].filter(Boolean).join(' · ') })
        if (out.length >= 10) return out
      }
    }
    return out
  }, [contacts, remote, token])

  return (
    <label className={`compose-field recipient-field ${className ?? ''}`}>
      <span>{label}</span>
      <textarea
        ref={fieldRef}
        rows={1}
        autoFocus={autoFocus}
        value={value}
        onChange={(e) => onChange(e.target.value.replace(/[\r\n]+/g, ', '))}
        onKeyDown={(e) => {
          if (e.key !== 'Enter') return
          // Адреса разделяются запятой: Enter переносит к следующему, а не вставляет
          // перевод строки — такой список разбор адресов не принял бы.
          e.preventDefault()
          const at = e.currentTarget.selectionStart ?? value.length
          onChange(`${value.slice(0, at)}, ${value.slice(e.currentTarget.selectionEnd ?? at)}`)
        }}
        onFocus={() => setFocused(true)}
        onBlur={() => setTimeout(() => setFocused(false), 150)}
        placeholder="user@организация.ru, Иванов Иван <ivanov@организация.ru>"
      />
      {focused && token.length >= 2 && (suggestions.length > 0 || searching) && (
        <div className="suggestions popover">
          {suggestions.map((s) => (
            <button type="button" key={s.label} onMouseDown={(e) => { e.preventDefault(); onChange(replaceToken(value, s.value)) }}>
              <span>{s.label}</span>{s.hint && <small>{s.hint}</small>}
            </button>
          ))}
          {searching && <div className="suggestions-status">Поиск в адресных книгах…</div>}
        </div>
      )}
    </label>
  )
}

export default function Composer({ from, draft, contacts, ncConnected, onClose, onSent, onQueued, signatures, recovery = false, recipientPolicy, minimized = false, onMinimize }: Props) {
  // --- окно письма можно перетаскивать за заголовок (двойной щелчок — на место)
  const [pos, setPos] = useState({ x: 0, y: 0 })
  const formRef = useRef<HTMLFormElement>(null)
  function startMove(e: React.MouseEvent<HTMLDivElement>) {
    if (e.button !== 0 || (e.target as HTMLElement).closest('button, select, input, a, label')) return
    const form = formRef.current
    if (!form) return
    e.preventDefault()
    const rect = form.getBoundingClientRect()
    const start = { mx: e.clientX, my: e.clientY, ...pos }
    // окно не уезжает за край: заголовок всегда виден
    const keep = 120
    const lim = {
      minX: start.x - (rect.left + rect.width - keep), maxX: start.x + (window.innerWidth - rect.left - keep),
      minY: start.y - rect.top, maxY: start.y + (window.innerHeight - rect.top - 60),
    }
    const move = (ev: MouseEvent) => setPos({
      x: Math.min(lim.maxX, Math.max(lim.minX, start.x + ev.clientX - start.mx)),
      y: Math.min(lim.maxY, Math.max(lim.minY, start.y + ev.clientY - start.my)),
    })
    const up = () => { window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up); document.body.classList.remove('moving-window') }
    document.body.classList.add('moving-window')
    window.addEventListener('mousemove', move)
    window.addEventListener('mouseup', up)
  }
  const [ncPicker, setNcPicker] = useState(false)
  // --- черновик: ключ версий, состояние сохранения, «изменено после открытия/сохранения»
  const key = useRef(draft.key ?? newDraftKey())
  const replace = useRef(draft.replace ?? null)
  const changed = useRef(false)
  const everSaved = useRef(Boolean(draft.replace))
  const [save, setSave] = useState<{ state: 'idle' | 'saving' | 'saved' | 'local' | 'error'; at?: Date; text?: string }>({ state: 'idle' })
  const [askClose, setAskClose] = useState(false)
  const [sigId, setSigId] = useState<string | null>(draft.signatureId ?? null)
  const [extWarn, setExtWarn] = useState<{ check: ExternalCheck; sendAt: Date | null } | null>(null)
  // «Больше не предупреждать»: адреса из этого письма попадут в доверенные.
  const [rememberExternal, setRememberExternal] = useState(false)
  const [tplQuery, setTplQuery] = useState('')
  // Отправитель: свой адрес или подключённый ящик («Отправить как» / «от имени» — права даёт сервер).
  const [identities, setIdentities] = useState<Identity[]>([])
  const [sender, setSender] = useState<string | null>(draft.from ?? null)
  const [senderListError, setSenderListError] = useState("")
  useEffect(() => {
    api.sendIdentities().then(setIdentities).catch((err) => setSenderListError(errorText(err)))
  }, [])
  const senderOf = (i: Identity) => (i.name && i.name !== i.address ? `${i.name} <${i.address}>` : i.address)
  const [to, setTo] = useState(draft.to)
  const [cc, setCc] = useState(draft.cc)
  const [showCc, setShowCc] = useState(Boolean(draft.cc))
  const [bcc, setBcc] = useState(draft.bcc ?? '')
  const [showBcc, setShowBcc] = useState(Boolean(draft.bcc))
  const [subject, setSubject] = useState(draft.subject)
  const editor = useRef<RichEditorHandle>(null)
  const [files, setFiles] = useState<PickedFile[]>(draft.files ?? [])
  const [receipt, setReceipt] = useState(draft.readReceipt ?? loadSendPrefs().receiptDefault)
  const [schedOpen, setSchedOpen] = useState(false)
  const [dropping, setDropping] = useState(false)
  // Картинки внутри текста письма: файл, data:-адрес для редактора и Content-ID для письма.
  // Из снимка отмены приходят готовыми (иначе повторная отправка теряла картинку).
  const [inline, setInline] = useState<InlineImage[]>(draft.inline ?? [])

  // Текст в редакторе: снимок отмены может прийти в транспортном виде (cid:) — показываем
  // картинки снова как data:, чтобы их было видно и они ушли со следующей отправкой.
  const initialHtml = useMemo(() => (draft.html ? restoreInline(draft.html, draft.inline ?? []) : draft.html), [])

  // Черновик с встроенными картинками: в HTML они приходят как data:-адреса (бэкенд
  // разворачивает cid из related-частей). Прикрепляем их файлами заново, иначе при
  // следующей отправке картинка не уйдёт — внешние data:-ссылки вырезаются санитайзером.
  useEffect(() => {
    const html = initialHtml
    if (!html || !html.includes('src="data:image/')) return
    void (async () => {
      const known = new Set(inline.map((i) => i.url))
      const found: InlineImage[] = []
      const re = /src="(data:image\/([a-z0-9.+-]+);base64,([^"]+))"/gi
      for (const m of html.matchAll(re)) {
        if (known.has(m[1])) continue
        try {
          const ext = m[2].replace('jpeg', 'jpg').replace(/[^a-z0-9]/gi, '') || 'png'
          const picked = await api.attachData(`Встроенная картинка.${ext}`, m[3])
          known.add(m[1])
          found.push({ id: picked.id, cid: newCid(), url: m[1] })
        } catch { /* картинку не удалось сохранить — при отправке её не будет */ }
      }
      if (found.length) setInline((prev) => [...prev, ...found])
    })()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  /** Вставить картинки в текст письма (как в Outlook): они уходят внутрь письма,
   *  а не отдельными вложениями. */
  /** Открыть приложенный файл до отправки: проверить, что приложен нужный документ. */
  async function openPicked(f: PickedFile) {
    try {
      await api.pickedOpen(f.id)
    } catch (e) {
      const text = errorText(e)
      // Документ с макросами (в том числе старый .doc/.xls/.ppt) открываем только после явного подтверждения —
      // так же, как при открытии вложения из письма.
      if (!/макрос/i.test(text) || !window.confirm(`«${f.name}» может содержать макросы. Открыть только если доверяете файлу?`)) {
        setError(`Не удалось открыть файл: ${text}`)
        return
      }
      try {
        await api.pickedOpen(f.id, true)
      } catch (e2) {
        setError(`Не удалось открыть файл: ${errorText(e2)}`)
      }
    }
  }

  async function insertImages(list: PickedFile[]) {
    if (!list.length) return
    const items = list.map((f) => ({ file: f, cid: newCid(), alt: f.name.replace(/["<>]/g, '') }))
    // Сразу все картинки одной вставкой, пока курсор на месте: адрес подставим, когда
    // бэкенд сохранит файл (он нужен для показа в редакторе).
    editor.current?.insertHtml(items.map((it) => `<img data-cid="${it.cid}" alt="${it.alt}">`).join(' '))
    const added: InlineImage[] = []
    for (const it of items) {
      const url = await api.pickedPreview(it.file.id).catch(() => null)
      if (!url) continue
      editor.current?.setImageSrc(it.cid, url)
      added.push({ id: it.file.id, cid: it.cid, url })
    }
    if (!added.length) return
    setInline((prev) => [...prev, ...added])
    markChanged()
  }

  /** HTML письма для отправки и черновика: то, что видно в редакторе (data:), заменяется
   *  на cid: — содержимое картинок уходит в related-части письма. */
  function outboundHtml(): { html: string | null; inline: { id: string; cid: string }[] } {
    const html = editor.current?.html() ?? null
    if (!html) return { html, inline: [] }
    return outboundInline(html, inline)
  }

  /** Файлы, перетащенные в окно письма (из проводника или с рабочего стола), — во вложения. */
  async function dropFiles(list: FileList) {
    setDropping(false)
    for (const file of Array.from(list)) {
      try {
        const picked = await api.attachData(file.name, await fileToBase64(file))
        setFiles((l) => [...l, picked])
      } catch (e) {
        setError(`${file.name}: ${errorText(e)}`)
      }
    }
  }

  /** Ctrl+V: картинки вставляются в текст письма (как в Outlook), остальные файлы —
   *  вложениями. Обычный текст вставляется в письмо как есть. */
  async function pasteFiles(e: React.ClipboardEvent<HTMLDivElement>) {
    const dt = e.clipboardData
    const data = { files: [...dt.files], types: [...dt.types], text: dt.getData('text/plain'), uris: dt.getData('text/uri-list') }
    if (!isFilePaste(data)) return
    e.preventDefault()
    try {
      const picked = await attachmentsFromPaste(data)
      if (picked.length === 0) { setError('В буфере обмена нет файла — приложите его кнопкой «Вложить файл».'); return }
      const images = picked.filter((f) => /\.(png|jpe?g|gif|webp|bmp)$/i.test(f.name))
      const rest = picked.filter((f) => !images.includes(f))
      await insertImages(images)
      if (rest.length) setFiles((list) => [...list, ...rest])
      setError('')
    } catch (err) { setError(errorText(err)) }
  }

  const [tplOpen, setTplOpen] = useState(false)
  const [templates, setTemplates] = useState<MailTemplate[] | null>(null)
  const [tplName, setTplName] = useState('')

  function openTemplates() {
    setTplOpen((o) => !o)
    setTplQuery('')
    setSchedOpen(false)
    api.templatesList().then(setTemplates).catch((e) => { setTemplates([]); setError(errorText(e)) })
  }

  function applyTemplate(t: MailTemplate) {
    setTplOpen(false)
    if (!subject.trim()) setSubject(t.name)
    const raw = t.html ?? t.text.split('\n').map((l) => `<div>${l.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;') || '<br>'}</div>`).join('')
    // Переменные: {имя}, {получатель}, {организация}, {тема}, {дата}, {моё имя}.
    editor.current?.insertHtml(fillTemplate(raw, templateValues({ to, subject: subject.trim() || t.name, from, contacts })))
    markChanged()
  }

  async function saveTemplate() {
    const name = tplName.trim() || subject.trim()
    if (!name) { setError('Укажите название шаблона'); return }
    try {
      await api.templateSave(name, editor.current?.text() ?? '', editor.current?.html() ?? null)
      setTplName('')
      setTemplates(await api.templatesList())
      setError('')
    } catch (e) {
      setError(errorText(e))
    }
  }

  async function deleteTemplate(t: MailTemplate) {
    try {
      await api.templateDelete(t.folder, t.uid)
      setTemplates((l) => (l ?? []).filter((x) => x.uid !== t.uid))
    } catch (e) {
      setError(errorText(e))
    }
  }
  const [schedAt, setSchedAt] = useState(() => localInputValue(schedulePresets()[0].at))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [tick, setTick] = useState(0)
  const markChanged = () => { changed.current = true; setTick((n) => n + 1) }
  const first = useRef(true)
  useEffect(() => {
    if (first.current) { first.current = false; return }
    markChanged()
  }, [to, cc, bcc, subject, files, receipt])

  const snapshot = (): Draft => ({
    ...draft, to, cc, bcc, subject, body: editor.current?.text() ?? draft.body, html: editor.current?.html() ?? draft.html,
    files, readReceipt: receipt, key: key.current, replace: replace.current, signatureId: sigId, from: sender,
  })
  const meaningful = () => Boolean(to.trim() || cc.trim() || bcc.trim() || subject.trim() || (editor.current?.text() ?? '').replace(/-- [\s\S]*$/, '').trim() || files.length || inline.length)

  async function saveDraft(): Promise<boolean> {
    if (!meaningful()) return true
    setSave({ state: 'saving' })
    changed.current = false
    const out = outboundHtml()
    try {
      await api.draftSave({
        key: key.current, to, cc, bcc, subject, body: editor.current?.text() ?? '', html: out.html,
        inReplyTo: draft.inReplyTo, references: draft.references, attachments: files.map((f) => f.id), inline: out.inline, readReceipt: receipt,
        replaceFolder: replace.current?.folder ?? null, replaceUid: replace.current?.uid ?? null, from: sender,
      })
      // Исходный черновик заменён новой версией — дальше заменяются версии по ключу.
      replace.current = null
      everSaved.current = true
      setSave({ state: 'saved', at: new Date() })
      return true
    } catch (e) {
      changed.current = true
      setSave(recovery ? { state: 'local', text: errorText(e) } : { state: 'error', text: errorText(e) })
      return false
    }
  }

  // Автосохранение в «Черновики» раз в полминуты, пока письмо меняется.
  useEffect(() => {
    const t = window.setInterval(() => { if (changed.current && !busy) void saveDraft() }, AUTOSAVE_MS)
    return () => window.clearInterval(t)
  })
  // Копия на компьютере (зашифрованное хранилище) — на случай сбоя или закрытия программы.
  useEffect(() => {
    if (!recovery || tick === 0) return
    const t = window.setTimeout(() => {
      const d = snapshot()
      void api.draftRecoverySet(JSON.stringify({ ...d, files: d.files?.map((f) => ({ name: f.name, size: f.size })), savedAt: new Date().toISOString() })).catch(() => undefined)
    }, RECOVERY_MS)
    return () => window.clearTimeout(t)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tick])

  function forgetLocal() {
    if (recovery) void api.draftRecoverySet(null).catch(() => undefined)
  }
  /** Закрыть окно: без изменений — сразу; иначе спросить, сохранить ли черновик. */
  function requestClose() {
    if (busy) return
    // Ничего не меняли с открытия или с последнего сохранения — закрыть (сохранённый черновик остаётся).
    if (!changed.current || !meaningful()) { forgetLocal(); onClose(); return }
    setAskClose(true)
  }
  async function closeSaving() {
    if (await saveDraft()) { forgetLocal(); setAskClose(false); onClose() }
  }
  function closeDiscarding() {
    if (everSaved.current || replace.current) void api.draftDiscard(key.current, replace.current).catch(() => undefined)
    forgetLocal()
    setAskClose(false)
    onClose()
  }
  /** Закрыть, не сохраняя: выход из окна не должен зависеть от ответа сервера.
   *  Версия, уже сохранённая в «Черновики», остаётся там нетронутой. */
  function closeWithoutSaving() {
    forgetLocal()
    setAskClose(false)
    onClose()
  }
  // Esc — то же, что «Закрыть».
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (minimized) return
      if (e.key === 'Escape' && askClose) { e.preventDefault(); setAskClose(false); return }
      if (e.key === 'Escape' && !e.defaultPrevented && !askClose && !extWarn && !tplOpen && !schedOpen && !ncPicker) { e.preventDefault(); requestClose() }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); openTemplates() }
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 's') { e.preventDefault(); void saveDraft() }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  function chooseSignature(id: string | null) {
    setSigId(id)
    const sig = signatureById(signatures?.items ?? [], id)
    editor.current?.setSignature(sig ? signatureHtml(sig.text) : '')
  }

  async function attach() {
    try {
      const picked = await api.pickAttachments()
      setFiles((list) => [...list, ...picked])
    } catch (err) {
      setError(errorText(err))
    }
  }

  const sending = useRef(false)

  async function submit(event: React.FormEvent<HTMLFormElement> | null, sendAt: Date | null = null, checked = false) {
    if (sending.current) return
    sending.current = true
    try {
      await doSubmit(event, sendAt, checked)
    } finally {
      sending.current = false
      setBusy(false)
    }
  }

  async function doSubmit(event: React.FormEvent<HTMLFormElement> | null, sendAt: Date | null = null, checked = false) {
    event?.preventDefault()
    if (!to.trim() && !cc.trim() && !bcc.trim()) {
      setError('Укажите получателя')
      return
    }
    if (!subject.trim() && !window.confirm('Отправить письмо без темы?')) return
    // Внешние получатели: предупредить (вложения, смешанный список, незнакомый домен).
    if (!checked && recipientPolicy) {
      const ownAddress = (/<([^>]+)>/.exec(from)?.[1] ?? from).trim()
      const check = checkRecipients({ to, cc, bcc, ownAddress, internalDomains: recipientPolicy.internalDomains, mode: recipientPolicy.mode, hasAttachments: files.length > 0, knownDomains: await knownDomains(), trusted: loadTrusted() })
      if (check) { setExtWarn({ check, sendAt }); return }
    }
    setBusy(true)
    setError('')
    try {
      const out = outboundHtml()
      const html = out.html
      const body = editor.current?.text() ?? ''
      const delaySecs = onQueued && !sendAt ? loadSendPrefs().undoSecs : 0
      const ticket = await api.sendMessage({
        to, cc, bcc, subject, body, html: html ? composeWrap(html) : html,
        inReplyTo: draft.inReplyTo,
        references: draft.references,
        attachments: files.map((f) => f.id),
        inline: out.inline,
        readReceipt: receipt,
        delaySecs,
        sendAt: sendAt ? sendAt.toISOString() : null,
        from: sender,
      })
      // Письмо ушло (или ждёт отправки) — черновики этого письма больше не нужны.
      if (everSaved.current || replace.current) void api.draftDiscard(key.current, replace.current).catch(() => undefined)
      forgetLocal()
      if (ticket.id !== null && onQueued) {
        // Снимок для «Отменить» и повторной отправки: редактируемый HTML и картинки рядом,
      // иначе после отмены картинка терялась (в HTML оставались ссылки cid: без частей).
      onQueued(ticket.id, { ...draft, to, cc, bcc, subject, body, html: editor.current?.html() ?? draft.html, inline, files, readReceipt: receipt, key: newDraftKey(), replace: null, signatureId: sigId, from: sender }, delaySecs)
      } else if (ticket.scheduledAt) {
        onSent(`Письмо будет отправлено ${formatWhen(ticket.scheduledAt)}. Оно ждёт в «Черновиках».`)
      } else {
        onSent(ticket.result?.warning ?? 'Письмо отправлено.')
      }
    } catch (err) {
      setError(errorText(err))
    } finally {
      setBusy(false)
    }
  }

  const totalSize = files.reduce((sum, f) => sum + f.size, 0)

  return (
    <div className={`modal-backdrop compose-backdrop ${minimized ? 'minimized' : ''}`} onMouseDown={(e) => { if (e.target === e.currentTarget && !minimized) requestClose() }}>
      {minimized && (
        <div className="compose-mini" role="region" aria-label="Свёрнутое письмо">
          <button type="button" className="compose-mini-title" onClick={() => onMinimize?.(false)} title="Развернуть письмо">
            <PenLine size={15} /><span>{subject.trim() || TITLES[draft.mode]}</span>
          </button>
          <button type="button" className="icon-button soft" aria-label="Развернуть" title="Развернуть" onClick={() => onMinimize?.(false)}><Maximize2 size={15} /></button>
          <button type="button" className="icon-button soft" aria-label="Закрыть письмо" title="Закрыть" onClick={() => { onMinimize?.(false); requestClose() }}><X size={15} /></button>
        </div>
      )}
      <form
        ref={formRef}
        className={`compose-modal ${dropping ? 'dropping' : ''}`}
        style={pos.x || pos.y ? { transform: `translate(${pos.x}px, ${pos.y}px)` } : undefined}
        hidden={minimized}
        onSubmit={submit}
        onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; setDropping(true) } }}
        onDragLeave={(e) => { if (e.currentTarget === e.target) setDropping(false) }}
        onDrop={(e) => { if (e.dataTransfer.files.length > 0) { e.preventDefault(); e.stopPropagation(); void dropFiles(e.dataTransfer.files) } }}
      >
        {dropping && <div className="drop-overlay"><Paperclip size={22} /> Отпустите, чтобы вложить файлы</div>}
        <div className="compose-header movable" onMouseDown={startMove} onDoubleClick={(e) => { if (!(e.target as HTMLElement).closest('button, select, input')) setPos({ x: 0, y: 0 }) }} title="Перетащите, чтобы подвинуть окно; двойной щелчок — на место">
          <div><strong>{TITLES[draft.mode]}</strong>
            {sender || identities.length > 1 ? (
              <small className="from-pick">От:{' '}
                <select aria-label="От кого" value={sender ?? ''} onChange={(e) => { setSender(e.target.value || null); changed.current = true }}>
                  {sender && !identities.some((i) => i.address.toLowerCase() === sender.toLowerCase()) && <option value={sender}>{sender}</option>}
                  <option value="">{from}</option>
                  {identities.filter((i) => !i.own).map((i) => <option key={i.address} value={i.address}>{senderOf(i)}</option>)}
                </select>
              </small>
            ) : <small>От: {from}</small>}
            {senderListError && <small role="status">Не удалось загрузить список отправителей: {senderListError}</small>}
          </div>
          <span className={`draft-status ${save.state}`} aria-live="polite" title={save.text ?? ''}>
            {save.state === 'saving' && <><Loader2 size={13} className="spin" /> Сохраняю черновик…</>}
            {save.state === 'saved' && save.at && <><Check size={13} /> Черновик сохранён в {save.at.toLocaleTimeString('ru-RU', { hour: '2-digit', minute: '2-digit' })}</>}
            {save.state === 'local' && <><CloudOff size={13} /> Сохранено только на этом компьютере</>}
            {save.state === 'error' && <><AlertTriangle size={13} /> Черновик не сохранён</>}
          </span>
          {onMinimize && <button type="button" className="icon-button" disabled={busy} onClick={() => onMinimize(true)} aria-label="Свернуть" title="Свернуть — письмо останется внизу окна"><Minus size={18} /></button>}
          <button type="button" className="icon-button" disabled={busy} onClick={requestClose} aria-label="Закрыть"><X size={18} /></button>
        </div>
        <RecipientField label="Кому" value={to} onChange={setTo} contacts={contacts} autoFocus={draft.mode !== 'reply' && draft.mode !== 'replyAll'} />
        {showCc
          ? <RecipientField label="Копия" value={cc} onChange={setCc} contacts={contacts} />
          : <button type="button" className="text-button add-cc" onClick={() => setShowCc(true)}>+ Копия</button>}
        {showBcc
          ? <RecipientField label="Скрытая" className="bcc-field" value={bcc} onChange={setBcc} contacts={contacts} />
          : <button type="button" className="text-button add-cc" onClick={() => setShowBcc(true)}>+ Скрытая копия</button>}
        <label className="compose-field"><span>Тема</span><input value={subject} spellCheck lang="ru" onChange={(e) => setSubject(e.target.value)} placeholder="Тема письма" /></label>
        <RichEditor ref={editor} initialText={draft.body} initialHtml={initialHtml} autoFocus={draft.mode === 'reply' || draft.mode === 'replyAll'} onNotice={setError} onChange={markChanged} onPasteFiles={(e) => void pasteFiles(e)} />
        {files.length > 0 && (
          <div className="compose-files">
            {files.map((f) => (
              <span key={f.id} className="file-chip">
                <Paperclip size={13} />{' '}
                <button type="button" className="file-chip-name" title={`Открыть «${f.name}» — проверить документ до отправки`} onClick={() => void openPicked(f)}>
                  {f.name}
                </button>{' '}
                <small>{formatSize(f.size)}</small>
                <button type="button" aria-label={`Убрать ${f.name}`} onClick={() => setFiles((l) => l.filter((x) => x.id !== f.id))}><X size={12} /></button>
              </span>
            ))}
          </div>
        )}
        {error && <div className="login-error compose-error" role="alert">{error}</div>}
        <div className="compose-footer">
          <button type="button" className="text-button attach-button" disabled={busy} onClick={() => void attach()}>
            <Paperclip size={15} /> Вложить файл{files.length > 0 ? ` (${files.length}, ${formatSize(totalSize)})` : ''}
          </button>
          {ncConnected && <button type="button" className="text-button nc-link-button" disabled={busy} onClick={() => setNcPicker(true)} title="Вставить ссылку на файл из Nextcloud или загрузить большой файл в облако"><Cloud size={15} /> Ссылка Nextcloud</button>}
          <div className="tpl-wrap">
            <button type="button" className="text-button" disabled={busy} aria-label="Шаблоны" onClick={openTemplates}><FileText size={15} /> Шаблоны</button>
            {tplOpen && <div className="schedule-pop tpl-pop popover" role="dialog" aria-label="Шаблоны писем">
              <strong><FileText size={15} /> Шаблоны <small className="muted">Ctrl+Shift+T</small></strong>
              {templates && templates.length > 3 && <input autoFocus className="tpl-search" aria-label="Найти шаблон" placeholder="Найти шаблон…" value={tplQuery}
                onChange={(e) => setTplQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') { e.preventDefault(); const t = templates.find((x) => x.name.toLowerCase().includes(tplQuery.trim().toLowerCase())); if (t) applyTemplate(t) }
                  if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setTplOpen(false) }
                }} />}
              {templates === null && <small className="settings-hint">Загрузка…</small>}
              {templates?.length === 0 && <small className="settings-hint">Шаблонов пока нет — сохраните текущее письмо как шаблон.</small>}
              {templates?.filter((t) => t.name.toLowerCase().includes(tplQuery.trim().toLowerCase())).map((t) => (
                <div key={`${t.folder}/${t.uid}`} className="tpl-item">
                  <button type="button" className="schedule-preset" onClick={() => applyTemplate(t)}><span>{t.name}</span></button>
                  <button type="button" className="icon-button" aria-label={`Удалить шаблон ${t.name}`} onClick={() => void deleteTemplate(t)}><Trash2 size={14} /></button>
                </div>
              ))}
              <label className="schedule-custom">
                <input aria-label="Название шаблона" placeholder={subject || 'Название шаблона'} value={tplName} onChange={(e) => setTplName(e.target.value)} />
                <button type="button" className="secondary-button" onClick={() => void saveTemplate()}>Сохранить текущее</button>
              </label>
              <small className="settings-hint">В тексте шаблона можно писать переменные — они заполнятся сами: {TEMPLATE_VARS.map((v) => <span key={v.key} className="tpl-var" title={v.hint}>{`{${v.key}}`}</span>)}</small>
              <small className="settings-hint">Шаблоны хранятся в папке «Templates» на сервере, как в Thunderbird.</small>
            </div>}
          </div>
          {signatures && signatures.items.length > 0 && (
            <label className="text-button signature-pick" title="Подпись этого письма">
              <PenLine size={15} />
              <select aria-label="Подпись" value={sigId ?? ''} onChange={(e) => chooseSignature(e.target.value || null)}>
                <option value="">Без подписи</option>
                {signatures.items.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
              </select>
            </label>
          )}
          <label className="text-button receipt-toggle" title="Попросить получателя подтвердить, что письмо прочитано">
            <input type="checkbox" checked={receipt} onChange={(e) => setReceipt(e.target.checked)} /> <MailCheck size={15} /> Уведомить о прочтении
          </label>
          <div className="reader-toolbar-spacer" />
          <div className="send-split">
            <button className="primary-button" type="submit" disabled={busy}>
              <Send size={16} /> {busy ? 'Отправка…' : 'Отправить'}
            </button>
            <button type="button" className="primary-button send-more" disabled={busy} aria-label="Отправить позже" title="Отправить позже" onClick={() => { setTplOpen(false); setSchedOpen((o) => !o) }}><ChevronDown size={16} /></button>
            {schedOpen && <div className="schedule-pop popover" role="dialog" aria-label="Отправить позже">
              <strong><CalendarClock size={15} /> Отправить позже</strong>
              {schedulePresets().map((p) => (
                <button type="button" key={p.label} className="schedule-preset" onClick={() => { setSchedOpen(false); void submit(null, p.at) }}>
                  <span>{p.label}</span><small>{formatWhen(p.at.toISOString())}</small>
                </button>
              ))}
              <div className="schedule-custom">
                <DateTimeField label="Дата и время отправки" value={schedAt} min={localInputValue(new Date())} onChange={setSchedAt} />
                <button type="button" className="secondary-button" disabled={!schedAt} onClick={() => { setSchedOpen(false); void submit(null, new Date(schedAt)) }}>Запланировать</button>
              </div>
              <small className="settings-hint">Письмо ждёт в «Черновиках» и уходит в срок, пока Atom Workspace запущен (можно свернуть в трей); если программа была закрыта — при следующем запуске.</small>
            </div>}
          </div>
        </div>
      </form>
      {ncPicker && <NcFilePicker onClose={() => setNcPicker(false)} onPick={(links) => { setNcPicker(false); editor.current?.insertLinks(links); markChanged() }} />}
      {askClose && (
        <div className="modal-backdrop nested" onMouseDown={(e) => { if (e.target === e.currentTarget) setAskClose(false) }}>
          <div className="settings-modal confirm-modal" role="alertdialog" aria-label="Сохранить черновик?">
            <div className="compose-header"><div><strong>Сохранить черновик?</strong><small>{subject.trim() || 'Письмо без темы'}</small></div></div>
            <p className="confirm-text">Письмо не отправлено. Его можно сохранить в «Черновики» и дописать позже — в программе или в веб-почте.</p>
            {save.state === 'error' && <div className="login-error" role="alert">Не удалось сохранить: {save.text}</div>}
            <div className="settings-actions">
              <button className="text-button danger-text" onClick={closeDiscarding}><Trash2 size={14} /> Удалить черновик</button>
              <div className="reader-toolbar-spacer" />
              <button className="secondary-button" onClick={closeWithoutSaving}>Закрыть без сохранения</button>
              <button className="secondary-button" onClick={() => setAskClose(false)}>Вернуться к письму</button>
              <button className="primary-button" autoFocus disabled={save.state === 'saving'} onClick={() => void closeSaving()}>Сохранить в черновики</button>
            </div>
          </div>
        </div>
      )}
      {extWarn && (
        <div className="modal-backdrop nested" onMouseDown={(e) => { if (e.target === e.currentTarget) setExtWarn(null) }}>
          <div className="settings-modal confirm-modal external-warning" role="alertdialog" aria-label="Внешние получатели">
            <div className="compose-header"><div><strong><AlertTriangle size={16} /> Письмо уходит за пределы организации</strong><small>Проверьте получателей перед отправкой</small></div></div>
            <ul className="external-list">
              {extWarn.check.external.map((e) => <li key={e.address}><b>{e.address}</b>{e.isNew && <span className="new-domain">новый домен</span>}</li>)}
            </ul>
            {extWarn.check.reasons.map((r) => <p key={r} className="confirm-text">{r}</p>)}
            <label className="remember-external">
              <input type="checkbox" checked={rememberExternal} onChange={(e) => setRememberExternal(e.target.checked)} />
              <span>Больше не предупреждать о письмах на эти адреса</span>
            </label>
            <div className="settings-actions">
              <div className="reader-toolbar-spacer" />
              <button className="secondary-button" autoFocus onClick={() => setExtWarn(null)}>Вернуться к письму</button>
              <button className="primary-button" onClick={() => {
                const w = extWarn
                if (rememberExternal) trustAddresses(w.check.external.map((e) => e.address))
                setExtWarn(null)
                void submit(null, w.sendAt, true)
              }}>Отправить</button>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
