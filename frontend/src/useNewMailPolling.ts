import { useEffect, useRef, type MutableRefObject } from 'react'

import { api } from './api'
import { sharedMailboxOf } from './FolderPicker'
import { senderLabel } from './mailLabels'
import { appInFront, notify, type NotifyPrefs } from './notifications'
import type { Folder, MessageSummary } from './types'

/** Новая почта: «Входящие» (свои и, по настройке, подключённых ящиков) проверяются по паре
 *  UIDVALIDITY + UID; остальные папки (куда раскладывают фильтры) — по росту числа непрочитанных.
 *  Заодно обновляет список папок (счётчики) и, если новое пришло в открытую папку, — список писем. */
export function useNewMailPolling(opts: {
  folders: Folder[]
  exchange: boolean
  folderIdRef: MutableRefObject<string>
  prefsRef: MutableRefObject<NotifyPrefs>
  pollSecs: MutableRefObject<number>
  setFolders: (list: Folder[]) => void
  setNotice: (text: string) => void
  loadFirstPage: (folder: string, keepSelection: boolean) => Promise<unknown>
}) {
  const { exchange, folderIdRef, prefsRef, pollSecs, setFolders, setNotice, loadFirstPage } = opts
  const folders = useRef(opts.folders)
  folders.current = opts.folders
  const onFirstList = useRef<(() => void) | null>(null)
  useEffect(() => {
    // У больших ящиков первый LIST бывает готов уже после опроса INBOX.
    // Запомним исходные UID общих ящиков, не дожидаясь следующей минуты.
    if (opts.folders.length) onFirstList.current?.()
  }, [opts.folders])
  useEffect(() => {
    const versions = new Map<string, Folder>()
    const unseenSeen = new Map<string, number>()
    const cursors = new Map<string, { uidValidity: number | null; lastUid: number }>()
    let stopped = false
    let scanning = false
    let first = true
    let timer: ReturnType<typeof setTimeout> | undefined
    const skip = new Set(['trash', 'junk', 'sent', 'drafts'])
    function announce(f: Folder | undefined, all: Folder[], items: MessageSummary[], count: number) {
      const p = prefsRef.current
      const where = !f || (f.role === 'inbox' && !sharedMailboxOf(all, f)) ? '' : ` («${f.path}»)`
      const number = !f && count === 5 ? '5+' : String(count)
      if (appInFront()) {
        const m = items[0]
        setNotice(count > 1 ? `Новых писем: ${number}${where}` : `Новое письмо от ${senderLabel(m)}${p.preview && m.subject ? `: ${m.subject}` : ''}`)
        return
      }
      if (count > 3) {
        notify(`Новых писем: ${number}${where}`, items.slice(0, 3).map((m) => senderLabel(m)).join(', '))
        return
      }
      for (const m of items.slice(0, 3)) {
        notify(`Новое письмо — ${senderLabel(m)}${where}`, p.preview ? (m.subject || '(без темы)') : 'Откройте Atom Workspace, чтобы прочитать')
      }
    }
    // Каноническая IMAP-папка известна до завершения LIST. Даже при пустом
    // ящике (начальный UID 0) второй вызов должен запросить новые письма.
    async function inbox() {
      const cursor = cursors.get('INBOX')
      const r = await api.pollNewMail('INBOX', cursor?.lastUid ?? 0, cursor ? 5 : 0, cursor?.uidValidity ?? null)
      if (stopped) return
      const sameValidity = cursor !== undefined && cursor.uidValidity === r.uidValidity
      cursors.set('INBOX', {
        uidValidity: r.uidValidity,
        lastUid: sameValidity ? Math.max(cursor.lastUid, r.lastUid) : r.lastUid,
      })
      if (!cursor || !r.items.length) return
      const open = folderIdRef.current
      if (open.toUpperCase() === 'INBOX') void loadFirstPage(open, true)
      if (prefsRef.current.mail) announce(undefined, [], r.items, r.items.length)
    }

    async function refresh(initial: boolean) {
      if (scanning) return
      scanning = true
      try {
        // При запуске useFolders уже загружает дерево. Используем его для
        // начальных значений, не ставим второй обход в очередь.
        const list = initial ? folders.current : await api.listFolders()
        if (stopped) return
        if (!initial) setFolders(list)
        for (const f of list) {
          if (stopped) return
          if (!f.selectable || skip.has(f.role) || (!exchange && f.id.toUpperCase() === 'INBOX')) continue
          const shared = sharedMailboxOf(list, f) !== null
          if (shared && !prefsRef.current.shared) { unseenSeen.set(f.id, f.unseen); continue }
          const previous = versions.get(f.id)
          const prev = unseenSeen.get(f.id)
          const known = cursors.get(f.id)
          const isInbox = f.role === 'inbox'
          const reset = !!previous?.uidValidity && !!f.uidValidity && previous.uidValidity !== f.uidValidity
          const hasCursor = !!previous?.uidNext && !!previous.uidValidity && previous.uidValidity === f.uidValidity
          const changed = !exchange && previous && (hasCursor && f.uidNext
            ? f.uidNext > previous.uidNext! : f.total > previous.total)
          if (!isInbox && (reset || prev === undefined || (!changed && f.unseen <= prev))) {
            versions.set(f.id, f)
            if (reset) cursors.delete(f.id)
            unseenSeen.set(f.id, f.unseen)
            continue
          }
          const after = !isInbox && hasCursor ? previous.uidNext! - 1 : known?.lastUid ?? 0
          const growth = prev === undefined ? 0 : Math.max(0, f.unseen - prev)
          const limit = isInbox ? (known === undefined ? 0 : 5) : (after || changed ? 5 : Math.min(growth, 5))
          try {
            const r = await api.pollNewMail(f.id, after, limit, !isInbox && hasCursor ? previous.uidValidity! : known?.uidValidity ?? null)
            versions.set(f.id, f)
            if (stopped) return
            const sameValidity = known !== undefined && known.uidValidity === r.uidValidity
            cursors.set(f.id, {
              uidValidity: r.uidValidity,
              lastUid: sameValidity ? Math.max(known.lastUid, r.lastUid) : r.lastUid,
            })
            unseenSeen.set(f.id, f.unseen)
            if (limit === 0 || !r.items.length) continue
            if (f.id === folderIdRef.current) void loadFirstPage(f.id, true)
            if (prefsRef.current.mail) announce(f, list, r.items, Math.max(r.items.length, growth))
          } catch { /* недоступная общая папка не мешает остальным */ }
        }
      } catch { /* сеть — попробуем в следующий раз */ }
      finally { scanning = false }
    }

    async function tick() {
      const start = performance.now()
      if (!exchange) {
        try { await inbox() } catch { /* не меняем UID при ошибке */ }
      }
      if (stopped) return
      onFirstList.current = null
      if (first && !exchange && !folders.current.length) {
        onFirstList.current = () => {
          onFirstList.current = null
          if (!stopped) void refresh(true)
        }
      } else if (exchange) {
        await refresh(false)
      } else {
        void refresh(first)
      }
      first = false
      // Один таймер. Медленный обход не задерживает INBOX и не дублируется.
      // При перегрузке пропускаем просроченные такты без серии повторов.
      if (stopped) return
      const period = Math.max(5, pollSecs.current) * 1000
      const elapsed = performance.now() - start
      timer = setTimeout(tick, period - (elapsed % period))
    }
    timer = setTimeout(tick, 3000)
    return () => { stopped = true; onFirstList.current = null; if (timer) clearTimeout(timer) }
  }, [exchange, loadFirstPage])
}
