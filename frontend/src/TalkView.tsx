import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { MessageCircle, Sparkles, X } from 'lucide-react'

import { api, errorText, TYPING_PAUSE_MS } from './api'
import AttachmentViewer from './AttachmentViewer'
import type { TalkSearchHit } from './types'
import type { AttachmentInfo, NcUser, TalkFeatures, TalkFile, TalkMention, TalkMessage, TalkRoom } from './types'
import Splitter from './Splitter'
import { useTalkTyping } from './useTalkTyping'
import { quote } from './talkSelection'
import { BatchBar, ForwardDialog, useBatch } from './TalkBatch'
import { RoomPeople, RoomSettings } from './TalkRoomPanel'
import WallpaperDialog from './WallpaperDialog'
import { useDarkTheme, useWallpaperVersion, wallpaperFor, wallpaperStyle } from './wallpaper'
import { MediaPanel, PollDialog } from './TalkExtras'
import { PinDialog, ProfileDialog, ReminderDialog, type PersonActions } from './TalkPeople'

import { CardFromMessage, NewChat } from './TalkDialogs'
import { useTalkAttachments } from './useTalkAttachments'
import { patchRooms, refreshRooms, setRoomRead, useTalkRooms } from './talkRoomsStore'
import { useTalkReadMarker, type TalkReadCursor } from './useTalkReadMarker'
import { messageMenu as messageMenuFor, roomMenu as roomMenuFor } from './talkMenus'
import { cached, contents, merge, NO_TALK_FEATURES, sortRooms, TalkThumb, viewable } from './talkUtils'
import TalkThreadPanel from './TalkThreadPanel'
import TalkScheduledBar from './TalkScheduledBar'
import { BreakoutDialog, MeetingDialog, PeerInfo, RemindersDialog, SummaryDialog, TranslateDialog } from './TalkTools'
import TalkCompose from './TalkCompose'
import TalkMessageList from './TalkMessageList'
import TalkChatHeader from './TalkChatHeader'
import TalkRoomList from './TalkRoomList'
import TalkSearchBar from './TalkSearchBar'
import TalkPinnedBar from './TalkPinnedBar'

import { canStore, type ChatDelivery } from './chatDelivery'
import { TalkDelivery } from './TalkDelivery'
import { chatHistory } from './chatHistory'

/** Последний выполненный переход из общего поиска. */
let talkFocusSeen = 0

export default function TalkView({ model, onUnread, onNotice, focus, onWrite }: { model: ChatDelivery; onUnread: (n: number) => void; onNotice?: (t: string) => void; focus?: { token: string; messageId: number | null; n: number } | null; onWrite?: (address: string) => void }) {
  // Беседы — общий список программы (его же читает фоновая проверка): без своего опроса сервера.
  const serverRooms = useTalkRooms()
  const [savedRooms, setSavedRooms] = useState<TalkRoom[] | null>(null)
  const rooms = serverRooms ?? savedRooms
  const drafts = model.drafts
  const setRooms = patchRooms
  /** Беседа, история которой уже загружена (для перехода к сообщению из поиска). */
  const historyFor = useRef<string | null>(null)
  const [token, setToken] = useState<string | null>(() => model.lastRoom)
  const [messages, setMessages] = useState<TalkMessage[]>([])
  const [readCursor, setReadCursor] = useState<TalkReadCursor | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [draft, setDraft] = useState('')
  const [replyTo, setReplyTo] = useState<TalkMessage | null>(null)
  const [editing, setEditing] = useState<TalkMessage | null>(null)
  const [query, setQuery] = useState('')
  const [sending, setSending] = useState(false)
  const sendingRef = useRef(false)
  const [pinFor, setPinFor] = useState<TalkMessage | null>(null)
  const [remindFor, setRemindFor] = useState<TalkMessage | null>(null)
  const [profileFor, setProfileFor] = useState<{ id: string; name: string; busy: boolean } | null>(null)
  const [pinned, setPinned] = useState<TalkMessage[]>([])
  const [emojiOpen, setEmojiOpen] = useState(false)
  const [reactFor, setReactFor] = useState<number | null>(null)
  // Полный выбор эмодзи для реакции (после «＋» в быстрых реакциях).
  const [reactFull, setReactFull] = useState(false)
  useEffect(() => { if (reactFor === null) setReactFull(false) }, [reactFor])
  // Выбор эмодзи и реакции закрываются щелчком мимо (в ленте, списке бесед — где угодно) и Esc.
  useEffect(() => {
    if (!emojiOpen && reactFor === null) return
    const onDown = (e: MouseEvent) => {
      const t = e.target as Element | null
      if (t?.closest('.emoji-picker, .talk-emoji, .talk-react-picker, .talk-actions')) return
      setEmojiOpen(false)
      setReactFor(null)
    }
    const onKey = (e: KeyboardEvent) => { if (e.key === 'Escape') { setEmojiOpen(false); setReactFor(null) } }
    document.addEventListener('mousedown', onDown, true)
    document.addEventListener('keydown', onKey)
    return () => { document.removeEventListener('mousedown', onDown, true); document.removeEventListener('keydown', onKey) }
  }, [emojiOpen, reactFor])
  const [mentions, setMentions] = useState<TalkMention[]>([])
  const [mentionSel, setMentionSel] = useState(0)
  const [cardFrom, setCardFrom] = useState<TalkMessage | null>(null)
  const [newChat, setNewChat] = useState(false)
  // До какого сообщения беседу прочитали все: свои сообщения до него — «✓✓».
  const [readUpTo, setReadUpTo] = useState(0)
  // История приходит порциями по 100: более ранние — по кнопке вверху ленты.
  const [hasOlder, setHasOlder] = useState(false)
  const [olderBusy, setOlderBusy] = useState(false)
  // Панель участников (как в Talk) — открыта или нет, запоминается на этом компьютере.
  const [showPeople, setShowPeople] = useState(() => { try { return localStorage.getItem('atom.talk.people') === '1' } catch { return false } })
  useEffect(() => { try { localStorage.setItem('atom.talk.people', showPeople ? '1' : '0') } catch { /* без хранилища */ } }, [showPeople])
  const [settingsFor, setSettingsFor] = useState<TalkRoom | null>(null)
  const [showMedia, setShowMedia] = useState(false)
  // Обои: undefined — окно закрыто; иначе для какой беседы (null — для всех).
  const [wallpaperRoom, setWallpaperRoom] = useState<TalkRoom | null | undefined>(undefined)
  const dark = useDarkTheme()
  useWallpaperVersion()
  const [pollOpen, setPollOpen] = useState(false)
  const [silent, setSilent] = useState(false)
  // Возможности сервера Talk; новая ветка (название); панель веток (null — список, число — ветка).
  const [features, setFeatures] = useState<TalkFeatures>(NO_TALK_FEATURES)
  useEffect(() => { api.talkFeatures().then(setFeatures).catch(() => undefined) }, [])
  const [threadTitle, setThreadTitle] = useState<string | null>(null)
  const [threadView, setThreadView] = useState<number | null | undefined>(undefined)
  const [scheduledVer, setScheduledVer] = useState(0)
  // Окна инструментов: встреча, все напоминания, сводка, перевод, комнаты для групп.
  const [tool, setTool] = useState<{ kind: 'meeting' | 'reminders' | 'breakout'; room?: TalkRoom } | { kind: 'summary'; room: TalkRoom; from: number; count: number } | { kind: 'translate'; m: TalkMessage } | null>(null)
  // Пропущено много сообщений (на момент открытия беседы) — предложить сводку.
  const [missed, setMissed] = useState<{ token: string; from: number; count: number } | null>(null)
  const [mediaView, setMediaView] = useState<{ files: TalkFile[]; index: number } | null>(null)
  // Поиск по сообщениям беседы (на сервере, после паузы в наборе).
  const [searchOpen, setSearchOpen] = useState(false)
  const [searchQ, setSearchQ] = useState('')
  const [hits, setHits] = useState<TalkSearchHit[] | null>(null)
  const [searchBusy, setSearchBusy] = useState(false)
  const [flash, setFlash] = useState<number | null>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const inputRef = useRef<HTMLTextAreaElement>(null)
  // Показанное в поле «@Имя» → что отправить в Talk («@"id"»).
  const mentionMap = useRef(new Map<string, string>())
  // Номер «сессии» опроса: при смене беседы старый цикл останавливается.
  const pollSession = useRef(0)
  const stickToBottom = useRef(true)
  const autoReadSuspended = useRef<string | null>(null)
  // Куда поставить курсор после программной правки текста (упоминание, эмодзи).
  const pendingCaret = useRef<number | null>(null)
  useLayoutEffect(() => {
    const el = inputRef.current
    if (el && pendingCaret.current !== null) {
      el.focus()
      el.setSelectionRange(pendingCaret.current, pendingCaret.current)
      pendingCaret.current = null
    }
  })

  // Чей черновик сейчас в поле ввода: сохраняем при каждом изменении (не во время правки сообщения).
  const draftOwner = useRef<string | null>(null)
  useEffect(() => {
    const owner = draftOwner.current
    if (!owner || owner !== token || editing || draft === (drafts.get(owner)?.text ?? '')) return
    const next = { text: draft, mentions: [...mentionMap.current.entries()] }
    if (canStore(rooms?.find((r) => r.token === owner))) model.save(owner, next)
    else drafts.set(owner, next)
  }, [draft, editing, token, model, drafts, rooms])
  function cancelEdit() {
    setEditing(null)
    const saved = token ? drafts.get(token) : undefined
    setDraft(saved?.text ?? '')
  }

  const notify = useCallback((t: string) => { if (onNotice) onNotice(t); else setError(t) }, [onNotice])
  const { files, setFiles, previews, pickFiles, dropFile, onPaste, dropping, setDropping, dropFiles } = useTalkAttachments(editing !== null, notify, setError)

  // Просмотр файлов беседы: стрелками листаются все фото и документы беседы по порядку.
  const viewFiles = useMemo(() => messages.filter((m) => !m.deleted).flatMap((m) => m.files.filter(viewable)), [messages])
  const viewItems = useMemo<AttachmentInfo[]>(() => viewFiles.map((f, i) => ({ index: i, name: f.name, contentType: f.mimetype, size: f.size })), [viewFiles])
  const [viewing, setViewing] = useState<number | null>(null)
  useEffect(() => { setViewing(null); setThreadTitle(null); setThreadView(undefined) }, [token])
  const roomsRef = useRef(rooms)
  roomsRef.current = rooms
  useEffect(() => {
    const r = roomsRef.current?.find((x) => x.token === token)
    setMissed(r && features.summary && r.unread >= features.summaryThreshold ? { token: r.token, from: r.lastRead, count: r.unread } : null)
  }, [token, features.summary, features.summaryThreshold])
  const viewLoad = useCallback((a: AttachmentInfo) => {
    const f = viewFiles[a.index]
    return f?.path ? cached(contents, f.path, 20, () => api.talkFileData(f.path as string)) : Promise.reject(new Error('Файл недоступен'))
  }, [viewFiles])

  function openFile(f: TalkFile) {
    const i = viewFiles.indexOf(f)
    if (i >= 0) setViewing(i)
    else void api.ncOpen(`f/${f.id}`).catch((e) => notify(errorText(e)))
  }

  async function saveFile(f: TalkFile) {
    if (!f.path) return
    try {
      const saved = await api.ncFilesDownload(f.path)
      if (saved) notify(`Сохранено: ${saved}`)
    } catch (e) {
      notify(errorText(e))
    }
  }

  const loadRooms = useCallback(async () => {
    try {
      const list = await refreshRooms()
      setToken((t) => t ?? list[0]?.token ?? null)
    } catch (e) {
      setError(errorText(e))
    }
  }, [])

  useEffect(() => {
    let alive = true
    void model.rooms().then((list) => { if (alive && list?.length) setSavedRooms(list) }).catch((e) => { if (alive) setError(errorText(e)) })
    void refreshRooms(5000).catch((e) => { if (alive) setSyncError(errorText(e)) })
    return () => { alive = false }
  }, [model])
  const initialRoom = useRef(true)
  useEffect(() => {
    if (initialRoom.current && rooms?.length) { initialRoom.current = false; setToken((t) => t ?? rooms[0].token) }
    if (serverRooms && !focus) setToken((t) =>
      t && !serverRooms.some((r) => r.token === t) ? serverRooms[0]?.token ?? null : t)
  }, [rooms, serverRooms, focus])

  const [syncError, setSyncError] = useState('')
  useEffect(() => {
    if (!token) { draftOwner.current = null; return }
    const session = ++pollSession.current
    setSyncError('')
    setMessages([])
    setReadCursor(null)
    autoReadSuspended.current = null
    setReadUpTo(0)
    setHasOlder(false)
    setReplyTo(null)
    setEditing(null)
    model.lastRoom = token
    draftOwner.current = token
    const saved = drafts.get(token)
    mentionMap.current = new Map(saved?.mentions ?? [])
    setDraft(saved?.text ?? '')
    setFiles((list) => { list.forEach((f) => void api.forgetAttachment(f.id)); return [] })
    setLoading(true)
    historyFor.current = null
    stickToBottom.current = true
    void chatHistory(model, token, {
      live: () => pollSession.current === session,
      restore: (d) => {
        if (drafts.has(token) || inputRef.current?.value || !canStore(roomsRef.current?.find((r) => r.token === token)) && roomsRef.current) return
        drafts.set(token, d)
        mentionMap.current = new Map(d.mentions)
        setDraft(d.text)
      },
      show: (page, replace, more) => {
        setMessages((list) => merge(replace ? [] : list, page))
        historyFor.current = token
        if (replace) setHasOlder(more)
      },
      cursor: (lastId, read) => {
        setReadUpTo((r) => Math.max(r, read))
        setReadCursor({ token, session, lastId })
      },
      warning: setSyncError, ready: () => setLoading(false),
    })
    return () => { pollSession.current += 1; model.saveNow(token) }
  }, [token, model, drafts])

  useEffect(() => {
    if (stickToBottom.current) listRef.current?.scrollTo({ top: listRef.current.scrollHeight })
  }, [messages])

  // Картинки и вложения догружаются после первой отрисовки и удлиняют ленту. Если она была
  // прижата к низу, держим её там: иначе лента «уезжает», отметка «прочитано» не ставится
  // и бейдж непрочитанного в рейле не гаснет.
  useEffect(() => {
    const el = listRef.current
    if (!el || typeof ResizeObserver === 'undefined') return
    const keepBottom = () => { if (stickToBottom.current) el.scrollTo({ top: el.scrollHeight }) }
    const observer = new ResizeObserver(keepBottom)
    observer.observe(el)
    if (el.firstElementChild) observer.observe(el.firstElementChild)
    el.addEventListener('load', keepBottom, true)
    return () => {
      observer.disconnect()
      el.removeEventListener('load', keepBottom, true)
    }
  }, [])

  useTalkReadMarker(token, readCursor, !loading && Boolean(rooms?.some((r) => r.token === token)), listRef, pollSession, stickToBottom, autoReadSuspended)

  // Открытая беседа тоже может содержать ещё не просмотренные сообщения.
  useEffect(() => {
    onUnread((rooms ?? []).reduce((n, r) => n + r.unread, 0))
  }, [rooms, onUnread])

  // Подсказка упоминаний: «@текст» перед курсором.
  // Запрос к серверу — только когда человек перестал печатать; устаревшие ответы отбрасываются.
  const mentionQuery = useRef<string | null>(null)
  const mentionTimer = useRef<number | undefined>(undefined)
  useEffect(() => () => window.clearTimeout(mentionTimer.current), [])
  const batch = useBatch(token, messages, notify)
  const typing = useTalkTyping(model, serverRooms?.some((r) => r.token === token && r.kind !== 6) ? token : null)
  function onDraftChange(value: string, caret: number) {
    typing.input.current(Boolean(value.trim()) && !editing)
    setDraft(value)
    const before = value.slice(0, caret)
    const m = /(^|\s)@([^\s@"]{0,30})$/.exec(before)
    mentionQuery.current = m ? m[2] : null
    window.clearTimeout(mentionTimer.current)
    if (!m || !token) { setMentions([]); return }
    const q = m[2]
    const room = token
    mentionTimer.current = window.setTimeout(() => {
      api.talkMentions(room, q)
        .then((list) => { if (mentionQuery.current === q) { setMentions(list); setMentionSel(0) } })
        .catch(() => setMentions([]))
    }, TYPING_PAUSE_MS)
  }

  function pickMention(mn: TalkMention) {
    const el = inputRef.current
    const caret = el?.selectionStart ?? draft.length
    const before = draft.slice(0, caret).replace(/@([^\s@"]{0,30})$/, '')
    const label = mn.source === 'calls' ? 'all' : mn.label
    const shown = `@${label} `
    mentionMap.current.set(`@${label}`, mn.insert)
    const next = before + shown + draft.slice(caret)
    pendingCaret.current = before.length + shown.length
    setDraft(next)
    setMentions([])
  }

  /** «@Имя» из подсказок → «@"id"» для Talk. */
  function withMentions(text: string) {
    let out = text
    for (const [shown, insert] of [...mentionMap.current.entries()].sort((a, b) => b[0].length - a[0].length)) {
      out = out.split(shown).join(insert)
    }
    return out
  }

  function insertEmoji(e: string) {
    const el = inputRef.current
    const start = el?.selectionStart ?? draft.length
    const end = el?.selectionEnd ?? draft.length
    const next = draft.slice(0, start) + e + draft.slice(end)
    pendingCaret.current = start + e.length
    setDraft(next)
  }


  /** Отправить (или, с `at`, отложить до этого времени — только текст). */
  async function send(at?: Date) {
    if (!token || (!draft.trim() && files.length === 0) || sendingRef.current) return
    if (threadTitle !== null && !threadTitle.trim() && !editing && !replyTo) { notify('Введите название ветки'); return }
    typing.input.current(false)
    sendingRef.current = true
    setSending(true)
    setError('')
    setEmojiOpen(false)
    stickToBottom.current = true
    // Беседа и текст на момент отправки: пока сервер отвечает, можно уйти в другую беседу
    // или раздел — черновик очищается именно у этой беседы и только если текст не меняли.
    const room = token
    const sentDraft = draft
    const original = drafts.get(room)
    const text = withMentions(draft)
    // Поле очищаем сразу; исходный черновик остаётся в памяти до подтверждения,
    // чтобы ошибка не потеряла текст, а новый ввод не перетёрся.
    if (!editing && draftOwner.current === room) setDraft((d) => (d === sentDraft ? '' : d))
    let queued = false
    try {
      const wasEditing = Boolean(editing)
      if (editing) {
        await api.talkEdit(token, editing.id, text)
        setEditing(null)
      } else if (files.length > 0) {
        // Текст уходит подписью к первому файлу — как в веб-интерфейсе Talk.
        let caption = text
        for (const f of files) {
          await api.talkSendFile(token, f.id, caption, replyTo?.id ?? null, { silent })
          caption = ''
          setFiles((list) => list.filter((x) => x.id !== f.id))
        }
      } else {
        const thread = threadTitle?.trim() && !replyTo ? { threadTitle } : null
        if (at) {
          const s = await api.talkSchedule(token, text, Math.floor(at.getTime() / 1000), replyTo?.id ?? null, silent, thread)
          notify(`Сообщение уйдёт ${new Date(s.sendAt * 1000).toLocaleString('ru-RU', { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })}`)
          setScheduledVer((v) => v + 1)
        } else {
          if (!thread && canStore(rooms?.find((r) => r.token === token))) {
            queued = await model.submit(token, text, replyTo?.id ?? null, silent)
          }
          if (!queued) await api.talkSend(token, text, replyTo?.id ?? null, silent, thread)
        }
      }
      const here = draftOwner.current === room
      if (wasEditing) {
        // После правки — обратно недописанное сообщение, если оно было.
        const saved = drafts.get(room)
        if (here) {
          mentionMap.current = new Map(saved?.mentions ?? [])
          setDraft(saved?.text ?? '')
        }
      } else {
        const clearDisk = !queued && canStore(rooms?.find((r) => r.token === room))
        model.finishDraft(room, original, clearDisk)
        if (here && !drafts.get(room)?.text) {
          mentionMap.current.clear()
          setDraft((d) => (d === sentDraft ? '' : d))
        }
      }
      if (here && !drafts.get(room)?.text) { setReplyTo(null); setSilent(false); setThreadTitle(null) }
    } catch (e) {
      if (!editing && sentDraft && draftOwner.current === room) setDraft((d) => d || sentDraft)
      setError(errorText(e))
    } finally {
      sendingRef.current = false
      setSending(false)
    }
  }

  async function react(m: TalkMessage, emoji: string) {
    if (!token) return
    setReactFor(null)
    const mine = m.reactions.find((r) => r.emoji === emoji)?.own ?? false
    // Сразу показываем, сервер подтвердит обновлением через опрос.
    setMessages((list) => list.map((x) => {
      if (x.id !== m.id) return x
      const has = x.reactions.find((r) => r.emoji === emoji)
      const reactions = has
        ? x.reactions.map((r) => (r.emoji === emoji ? { ...r, own: !mine, count: r.count + (mine ? -1 : 1) } : r)).filter((r) => r.count > 0)
        : [...x.reactions, { emoji, count: 1, own: true }]
      return { ...x, reactions }
    }))
    try {
      await api.talkReact(token, m.id, emoji, !mine)
    } catch (e) {
      notify(`Реакция не поставлена: ${errorText(e)}`)
    }
  }

  async function remove(m: TalkMessage) {
    if (!token || !window.confirm('Удалить сообщение? Его удалят у всех участников.')) return
    try {
      await api.talkDelete(token, m.id)
      setMessages((list) => list.map((x) => (x.id === m.id ? { ...x, deleted: true, text: 'Сообщение удалено', reactions: [], editText: null, files: [] } : x)))
    } catch (e) {
      notify(`Не удалось удалить: ${errorText(e)}`)
    }
  }

  function startEdit(m: TalkMessage) {
    setEditing(m)
    setReplyTo(null)
    setDraft(m.editText ?? m.text)
    requestAnimationFrame(() => inputRef.current?.focus())
  }

  async function loadOlder() {
    const first = messages[0]
    const el = listRef.current
    if (!token || !first || olderBusy) return
    setOlderBusy(true)
    stickToBottom.current = false
    const fromBottom = el ? el.scrollHeight - el.scrollTop : 0
    try {
      const chunk = await api.talkHistory(token, first.id)
      setMessages((list) => merge(list, chunk.messages))
      setHasOlder(chunk.more && chunk.messages.length > 0)
      // Лента остаётся на том же месте, ранние сообщения появляются выше.
      requestAnimationFrame(() => { if (el) el.scrollTop = el.scrollHeight - fromBottom })
    } catch (e) {
      notify(`Не удалось загрузить ранние сообщения: ${errorText(e)}`)
    } finally {
      setOlderBusy(false)
    }
  }

  useEffect(() => { setSearchOpen(false); setSearchQ(''); setHits(null) }, [token])
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'f' && token) { e.preventDefault(); setSearchOpen(true) }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [token])
  useEffect(() => {
    const q = searchQ.trim()
    if (!token || !searchOpen || q.length < 2) { setHits(null); setSearchBusy(false); return }
    let cancelled = false
    setSearchBusy(true)
    const t = window.setTimeout(() => {
      api.talkSearch(token, q)
        .then((list) => { if (!cancelled) setHits(list) })
        .catch(() => {
          // Сервер не умеет искать — ищем в загруженных сообщениях.
          if (cancelled) return
          const low = q.toLowerCase()
          setHits(messages.filter((m) => !m.system && !m.deleted && m.text.toLowerCase().includes(low)).reverse()
            .map((m) => ({ messageId: m.id, author: m.author, text: m.text, timestamp: m.timestamp })))
        })
        .finally(() => { if (!cancelled) setSearchBusy(false) })
    }, TYPING_PAUSE_MS)
    return () => { cancelled = true; window.clearTimeout(t) }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchQ, searchOpen, token])

  // Переход из общего поиска: открыть беседу и, когда история загрузится, — сообщение.
  const pendingJump = useRef<{ token: string; id: number | null } | null>(null)
  useEffect(() => {
    // Каждый переход — один раз: при повторном открытии раздела он не повторяется.
    if (!focus || focus.n <= talkFocusSeen) return
    talkFocusSeen = focus.n
    pendingJump.current = { token: focus.token, id: focus.messageId }
    setToken(focus.token)
  }, [focus])
  useEffect(() => {
    const p = pendingJump.current
    if (!p || p.token !== token || loading || historyFor.current !== token) return
    pendingJump.current = null
    if (p.id) void jumpTo(p.id)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [token, loading, messages, focus])

  /** Перейти к сообщению: догрузить историю до него, прокрутить и подсветить. */
  async function jumpTo(id: number) {
    if (!token) return
    stickToBottom.current = false
    let list = messages
    for (let i = 0; i < 30 && !list.some((m) => m.id === id) && list.length > 0 && list[0].id > id; i++) {
      const chunk = await api.talkHistory(token, list[0].id).catch(() => null)
      if (!chunk || chunk.messages.length === 0) break
      list = merge(list, chunk.messages)
      setHasOlder(chunk.more)
    }
    setMessages(list)
    setFlash(id)
    requestAnimationFrame(() => requestAnimationFrame(() => {
      const el = listRef.current?.querySelector(`.talk-msg[data-id="${id}"]`)
      if (el) el.scrollIntoView({ block: 'center' })
      else notify('Сообщение не найдено в истории беседы')
    }))
    window.setTimeout(() => setFlash((f) => (f === id ? null : f)), 2500)
  }

  /** Готовая запись с микрофона — голосовым сообщением (как в Talk). */
  async function sendVoice(blob: Blob, ext: string) {
    if (!token || sendingRef.current) return
    const room = token
    sendingRef.current = true
    setSending(true)
    try {
      const buf = new Uint8Array(await blob.arrayBuffer())
      let bin = ''
      for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000))
      const stamp = new Date().toLocaleString('ru-RU').replace(/[^\d]+/g, '-').replace(/-$/, '')
      const picked = await api.attachData(`Голосовое ${stamp}.${ext}`, btoa(bin))
      await api.talkSendFile(room, picked.id, '', replyTo?.id ?? null, { voice: true, silent })
      setReplyTo(null)
      setSilent(false)
    } catch (e) {
      notify(`Голосовое не отправлено: ${errorText(e)}`)
    } finally {
      sendingRef.current = false
      setSending(false)
    }
  }

  async function startCall(r: TalkRoom, browser = false) {
    try {
      if (browser) await api.ncOpen(`call/${r.token}`)
      else await api.talkCallWindow(r.token)
    } catch (e) {
      notify(`Звонок не открыт: ${errorText(e)}`)
    }
  }

  function copyText(text: string, what = 'Текст скопирован') {
    navigator.clipboard.writeText(text).then(() => notify(what)).catch((e) => notify(`Не удалось скопировать: ${errorText(e)}`))
  }

  // --- сотрудник: личный чат, профиль, доступность, письмо
  const person: PersonActions = {
    chat: (userId) => {
      api.talkCreate([userId], null).then(async (t) => { await loadRooms(); setToken(t); setProfileFor(null) }).catch((e) => notify(`Не удалось открыть чат: ${errorText(e)}`))
    },
    profile: (id, name, busy = false) => setProfileFor({ id, name, busy }),
    write: (userId) => {
      api.ncUserProfile(userId).then((p) => {
        if (p.email && onWrite) onWrite(p.name && p.name !== p.email ? `${p.name} <${p.email}>` : p.email)
        else notify('В профиле сотрудника не открыт адрес почты')
      }).catch((e) => notify(`Не удалось узнать адрес: ${errorText(e)}`))
    } }

  // --- закреплённые сообщения беседы (полоска вверху, как в Talk)
  const roomNow = rooms?.find((r) => r.token === token)
  const pinKey = roomNow ? `${roomNow.token}:${roomNow.lastPinnedId}` : ''
  useEffect(() => {
    if (!roomNow || !roomNow.lastPinnedId) { setPinned([]); return }
    let alive = true
    api.talkShared(roomNow.token, 'pinned').then((l) => { if (alive) setPinned(l) }).catch(() => { if (alive) setPinned([]) })
    return () => { alive = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pinKey])

  async function pin(m: TalkMessage, until: number) {
    if (!token) return
    await api.talkPin(token, m.id, until)
    notify(until ? `Сообщение закреплено до ${new Date(until * 1000).toLocaleString('ru-RU', { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' })}.` : 'Сообщение закреплено.')
    await loadRooms()
  }
  async function unpin(m: TalkMessage, onlyMe: boolean) {
    if (!token) return
    try {
      await api.talkUnpin(token, m.id, onlyMe)
      notify(onlyMe ? 'Закреплённое скрыто у вас.' : 'Сообщение откреплено.')
      await loadRooms()
    } catch (e) { notify(`Не удалось: ${errorText(e)}`) }
  }

  const messageMenu = (m: TalkMessage, r: TalkRoom) => messageMenuFor(m, r, {
    react, setReactFor, setReactFull, setReplyTo, setEditing, inputRef, copyText, setForwarding: batch.forward, toggle: batch.toggle, setCardFrom, pinned, setPinFor, unpin, setRemindFor, person, openFile, saveFile, startEdit, remove,
    quote: editing ? undefined : (text, author) => { const next = quote(text, author) + draft; pendingCaret.current = next.length; setDraft(next); setReplyTo(null); setMentions([]) },
    openThread: features.threads ? (id: number) => { setThreadView(id); setShowMedia(false); setShowPeople(false) } : undefined,
    translate: features.translation ? (msg: TalkMessage) => setTool({ kind: 'translate', m: msg }) : undefined })
  const roomMenu = (r: TalkRoom) => roomMenuFor(r, {
    toggleFavorite, manageRoom, setToken, setShowPeople, setSettingsFor, setWallpaperRoom, notify, roomGone, features,
    openTool: (kind, r) => setTool(kind === 'summary' ? { kind, room: r, from: r.lastRead, count: r.unread } : { kind, room: r }) })

  async function manageRoom(r: TalkRoom, action: string, value: Record<string, unknown>, done: string) {
    const closeUnread = action === 'unread' && token === r.token
    if (closeUnread) autoReadSuspended.current = r.token
    try {
      if (action === 'read' || action === 'unread') {
        await setRoomRead(r.token, action === 'read')
        if (closeUnread) {
          if (model.lastRoom === r.token) model.lastRoom = null
          setToken((current) => current === r.token ? null : current)
        }
      } else {
        await api.talkManage(r.token, action, value)
        await loadRooms()
      }
      notify(done)
    } catch (e) {
      if (closeUnread && autoReadSuspended.current === r.token) autoReadSuspended.current = null
      notify(`Не удалось: ${errorText(e)}`)
    }
  }

  function roomGone(r: TalkRoom) {
    drafts.delete(r.token)
    if (canStore(r)) { model.save(r.token, { text: '', mentions: [] }); model.saveNow(r.token) }
    if (token === r.token) { model.lastRoom = null; setToken(null) }
    void loadRooms()
  }



  const room = rooms?.find((r) => r.token === token)
  const wpChoice = room ? wallpaperFor(room.token) : null
  const wp = wallpaperStyle(wpChoice, dark)
  const wpData = wpChoice ? (wpChoice.kind === 'preset' ? wpChoice.id : 'image') : undefined
  const readMark = Math.max(readUpTo, room?.lastCommonRead ?? 0)

  async function toggleFavorite(r: TalkRoom) {
    const on = !r.favorite
    // Сразу наверх (или обратно), сервер подтвердит при следующем обновлении списка.
    setRooms((list) => list && sortRooms(list.map((x) => (x.token === r.token ? { ...x, favorite: on } : x))))
    try {
      await api.talkFavorite(r.token, on)
    } catch (e) {
      setRooms((list) => list && sortRooms(list.map((x) => (x.token === r.token ? { ...x, favorite: !on } : x))))
      notify(`Не удалось ${on ? 'добавить в избранное' : 'убрать из избранного'}: ${errorText(e)}`)
    }
  }
  const visibleRooms = useMemo(() => {
    const q = query.trim().toLowerCase()
    // Комнаты для групп — в окне «Комнаты для групп» основной беседы, а не в общем списке.
    return (rooms ?? []).filter((r) => (q ? r.name.toLowerCase().includes(q) : !r.breakoutParent || r.token === token))
  }, [rooms, query, token])

  // Поиск сотрудников Nextcloud прямо из списка бесед — не только тех, с кем уже переписывались.
  const [people, setPeople] = useState<NcUser[]>([])
  const [peopleBusy, setPeopleBusy] = useState(false)
  useEffect(() => {
    const q = query.trim()
    if (q.length < 2) { setPeople([]); return }
    let cancelled = false
    const t = setTimeout(() => {
      setPeopleBusy(true)
      api.ncSearchUsers(q)
        .then((list) => { if (!cancelled) setPeople(list) })
        .catch(() => { if (!cancelled) setPeople([]) })
        .finally(() => { if (!cancelled) setPeopleBusy(false) })
    }, TYPING_PAUSE_MS)
    return () => { cancelled = true; clearTimeout(t) }
  }, [query])
  const peers = new Set((rooms ?? []).filter((r) => r.kind === 1 && r.peer).map((r) => r.peer))
  async function chatWith(u: NcUser) {
    try {
      const tok = await api.talkCreate([u.id], null)
      setQuery('')
      await loadRooms()
      setToken(tok)
    } catch (e) {
      setError(errorText(e))
    }
  }

  /** «Заметки для себя»: сервер создаёт беседу при первом обращении. */
  async function openNotes() {
    try {
      const tok = await api.talkNoteToSelf()
      await loadRooms()
      setToken(tok)
    } catch (e) { notify(`Заметки не открыты: ${errorText(e)}`) }
  }

  return (
    <div className="module-view talk-view">
      <TalkRoomList {...{
        query, setQuery, setNewChat, loadRooms, rooms, error: error || (!room ? syncError : ''), visibleRooms, token, setToken, roomMenu, peopleBusy,
        people, chatWith, peers,
      }} onNoteToSelf={features.noteToSelf ? () => void openNotes() : undefined} onReminders={features.upcomingReminders ? () => setTool({ kind: 'reminders' }) : undefined} />
      <Splitter id="talk-rooms" min={220} max={640} label="Ширина списка бесед" />

      <main className={`talk-main ${wp ? 'has-wallpaper' : ''}`} data-wallpaper={wpData}>
        {wp && <div className="talk-wallpaper" style={wp.layer} aria-hidden="true" />}
        {wp?.shade && <div className="talk-wallpaper-shade" style={wp.shade} aria-hidden="true" />}
        {!room && <TalkDelivery model={model} rooms={rooms} token={null} />}
        {room ? (
          <>
            <TalkChatHeader {...{
              room, toggleFavorite, startCall, showMedia, setShowMedia, setShowPeople, searchOpen, setSearchOpen, person,
              showPeople, roomMenu,
            }} threads={features.threads ? () => { setThreadView(threadView === undefined ? null : undefined); setShowMedia(false); setShowPeople(false) } : undefined} threadsOpen={threadView !== undefined} />
            {searchOpen && (
              <TalkSearchBar {...{ searchQ, setSearchQ, setSearchOpen, hits, jumpTo, searchBusy }} />
            )}
            {error && <div className="inline-warning" role="alert">Talk: {error}</div>}
            {syncError && <div className="inline-warning" role="status">{syncError}</div>}
            <PeerInfo room={room} features={features} />
            {missed?.token === room.token && <div className="talk-missed" role="status"><Sparkles size={14} /> Пропущено сообщений: {missed.count}
              <button type="button" className="text-button" onClick={() => setTool({ kind: 'summary', room, from: missed.from, count: missed.count })}>Кратко о непрочитанном</button>
              <button type="button" className="icon-button soft" aria-label="Скрыть" onClick={() => setMissed(null)}><X size={14} /></button></div>}
            {pinned.length > 0 && room.lastPinnedId > 0 && room.hiddenPinnedId !== room.lastPinnedId && (
              <TalkPinnedBar {...{ jumpTo, pinned, room, unpin }} />
            )}
            <BatchBar batch={batch} copy={copyText} />
            <TalkMessageList selected={batch.selected} toggle={batch.toggle} {...{
              listRef, stickToBottom, loading, messages, hasOlder, olderBusy, loadOlder, flash, messageMenu, room, person,
              notify, openFile, saveFile, react, readMark, setReactFor, reactFor, setReplyTo, setEditing, inputRef,
              setCardFrom, startEdit, remove, reactFull, setReactFull,
            }} openThread={features.threads ? (id) => { setThreadView(id); setShowMedia(false); setShowPeople(false) } : undefined} />
            {typing.text && <div role="status" className="talk-typing">{typing.text}</div>}
            <TalkDelivery model={model} rooms={rooms} token={token} />
            {features.scheduled && !room.readOnly && <TalkScheduledBar token={room.token} version={scheduledVer} notify={notify} />}
            {room.readOnly ? <div className="muted talk-readonly">Беседа только для чтения</div> : (
              <TalkCompose {...{
                send, files, previews, sending, dropFile, replyTo, setReplyTo, editing, cancelEdit, pickFiles, mentions,
                mentionSel, pickMention, emojiOpen, insertEmoji, inputRef, draft, onDraftChange, onPaste, setMentionSel,
                setMentions, setEmojiOpen, setPollOpen, silent, setSilent, notify, sendVoice, dropping, setDropping, dropFiles,
              }} features={features} threadTitle={threadTitle} setThreadTitle={setThreadTitle} onSchedule={(at) => void send(at)} />
            )}
          </>
        ) : (
          <div className="empty-reader">{error ? <><strong>Talk недоступен</strong><span>{error}</span></> : <><MessageCircle size={42} /><strong>Выберите беседу</strong></>}</div>
        )}
      </main>
      {room && threadView !== undefined && <Splitter id="talk-people" side="next" min={220} max={520} label="Ширина панели веток" />}
      {room && threadView !== undefined && <TalkThreadPanel token={room.token} threadId={threadView} readOnly={room.readOnly} onOpen={setThreadView} onClose={() => setThreadView(undefined)} notify={notify} />}
      {room && showMedia && <Splitter id="talk-people" side="next" min={220} max={520} label="Ширина панели медиа и файлов" />}
      {room && showMedia && <MediaPanel token={room.token} messages={messages} onClose={() => setShowMedia(false)} thumb={(f) => <TalkThumb file={f} />}
        loadVoice={(f) => api.talkFileData(f.path as string)}
        onOpen={(f, list) => { const v = list.filter(viewable); const i = v.indexOf(f); if (i >= 0) setMediaView({ files: v, index: i }); else void api.ncOpen(`f/${f.id}`) }} />}
      {wallpaperRoom !== undefined && <WallpaperDialog room={wallpaperRoom} dark={dark} onClose={() => setWallpaperRoom(undefined)} />}
      {pollOpen && room && <PollDialog token={room.token} notify={notify} onClose={() => setPollOpen(false)} />}
      {mediaView && mediaView.files[mediaView.index] && (
        <AttachmentViewer folder="" uid={0} items={mediaView.files.map((f, i) => ({ index: i, name: f.name, contentType: f.mimetype, size: f.size }))} index={mediaView.index}
          onIndex={(i) => setMediaView((v) => v && { ...v, index: i })} onClose={() => setMediaView(null)}
          load={(a) => { const f = mediaView.files[a.index]; return f?.path ? cached(contents, f.path, 20, () => api.talkFileData(f.path as string)) : Promise.reject(new Error('Файл недоступен')) }}
          onSave={(i) => { const f = mediaView.files[i]; if (f) void saveFile(f) }} />
      )}
      {room && showPeople && <Splitter id="talk-people" side="next" min={220} max={520} label="Ширина списка участников" />}
      {room && showPeople && <RoomPeople ban={features.ban} room={room} notify={notify} person={person} onClose={() => setShowPeople(false)} onRoomChanged={() => void loadRooms()} onSettings={() => setSettingsFor(room)} />}
      {pinFor && <PinDialog message={pinFor} onPin={(u) => pin(pinFor, u)} onClose={() => setPinFor(null)} />}
      {remindFor && token && <ReminderDialog token={token} message={remindFor} notify={notify} onClose={() => setRemindFor(null)} />}
      {profileFor && <ProfileDialog userId={profileFor.id} name={profileFor.name} showBusy={profileFor.busy} onChat={() => person.chat(profileFor.id)}
        onWrite={(email, name) => { setProfileFor(null); onWrite?.(name && name !== email ? `${name} <${email}>` : email) }} onClose={() => setProfileFor(null)} />}

      {tool?.kind === 'meeting' && tool.room && <MeetingDialog room={tool.room} notify={notify} onClose={() => setTool(null)} />}
      {tool?.kind === 'reminders' && <RemindersDialog rooms={rooms ?? []} notify={notify} onClose={() => setTool(null)}
        onOpen={(t, id) => { if (t === token) void jumpTo(id); else { pendingJump.current = { token: t, id }; setToken(t) } }} />}
      {tool?.kind === 'summary' && <SummaryDialog room={tool.room} from={tool.from} count={tool.count} onClose={() => setTool(null)} />}
      {tool?.kind === 'translate' && <TranslateDialog text={tool.m.text} author={tool.m.author} mode={features.translation} onClose={() => setTool(null)} />}
      {tool?.kind === 'breakout' && tool.room && <BreakoutDialog room={rooms?.find((r) => r.token === tool.room?.token) ?? tool.room} rooms={rooms ?? []} notify={notify} onChanged={loadRooms} onOpen={setToken} onClose={() => setTool(null)} />}
      {settingsFor && <RoomSettings features={features} room={rooms?.find((r) => r.token === settingsFor.token) ?? settingsFor} notify={notify} onClose={() => setSettingsFor(null)} onChanged={() => void loadRooms()} onGone={() => roomGone(settingsFor)} />}
      {batch.count > 0 && rooms && room && <ForwardDialog key={room.token} rooms={rooms} room={room} batch={batch} model={model} notify={notify} />}
      {cardFrom && room && <CardFromMessage message={cardFrom} room={room} onClose={() => setCardFrom(null)} onDone={(t) => { setCardFrom(null); notify(t) }} />}
      {newChat && <NewChat onClose={() => setNewChat(false)} onCreated={(t) => { setNewChat(false); void loadRooms().then(() => setToken(t)) }} />}
      {viewing !== null && viewItems[viewing] && (
        <AttachmentViewer folder="" uid={0} items={viewItems} index={viewing} onIndex={setViewing} onClose={() => setViewing(null)}
          load={viewLoad} onSave={(i) => { const f = viewFiles[i]; if (f) void saveFile(f) }} />
      )}
    </div>
  )
}
