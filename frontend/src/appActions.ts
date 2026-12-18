// Действия над письмами и черновики — вынесено из App.tsx.
// Функции перенесены целиком; зависимости приходят из App явно.
import type { Dispatch, MutableRefObject, SetStateAction } from 'react'

import { api, errorText, messageKey } from './api'
import { trashFor } from './FolderPicker'
import { buildDraft, ensureArchive, forwardDraft, withSignature } from './mailActions'
import { byFolder, folderLabel } from './mailLabels'
import { deleteNotice, deleteTarget, type DeletePlan, type MailScope } from './mailDelete'
import type { Draft, Folder, MessageDetail, MessageSummary, PickedFile, SignatureSet, UnifiedItem } from './types'

export interface ActionsDeps {
  scope: MailScope
  setNotice: (text: string) => void
  folders: Folder[]
  loadFolders: () => Promise<unknown>
  setConfirmDelete: Dispatch<SetStateAction<DeletePlan | null>>
  setRowMenu: Dispatch<SetStateAction<{ x: number; y: number; items: MessageSummary[] } | null>>
  checked: Set<string>
  pool: MessageSummary[]
  selected: MessageSummary | undefined
  setChecked: Dispatch<SetStateAction<Set<string>>>
  /** Убирает письма из списка (объявлена в App: её использует и useMessageFlags). */
  dropFromList: (items: MessageSummary[], target: string | null) => void
  detail: MessageDetail | null
  windowOpened: MutableRefObject<boolean>
  profile: { displayName?: string | null } | null
  myAddress: string
  defaultSender: (folder?: string | null) => string | null
  sigs: SignatureSet | null
  signature: string
  replySignature: string
  startDraft: (draft: Draft, folder?: string | null) => void
  meFor: (folder: string | null | undefined) => string
  /** Только E2E: открывать письмо модальным окном, а не отдельным. */
  inlineCompose: boolean
}

export function createActions(deps: ActionsDeps) {
  const {
    scope, setNotice, folders, loadFolders, setConfirmDelete, setRowMenu, checked, pool, selected,
    setChecked, dropFromList, detail, windowOpened, profile, myAddress, sigs, signature,
    replySignature, startDraft, meFor, defaultSender, inlineCompose,
  } = deps

  /** Письма, над которыми выполняется действие: отмеченные, иначе открытое. */
  function actionTargets(): MessageSummary[] {
    if (checked.size > 0) return pool.filter((m) => checked.has(messageKey(m)))
    return selected ? [selected] : []
  }

  /** Письмо другой учётной записи (поиск по всем ящикам) открывается с переключением на неё. */
  function otherOf(m: MessageSummary): UnifiedItem | null {
    const u = m as UnifiedItem
    return u.account && !u.active ? u : null
  }

  function canChange(items: MessageSummary[]): boolean {
    const foreign = items.some((m) => {
      const row = m as Partial<UnifiedItem>
      return row.active === false || (row.account !== undefined && row.account !== scope.key)
    })
    if (foreign) setNotice('Выбраны письма другой учётной записи. Переключитесь на неё или измените выбор.')
    return !foreign && items.length > 0
  }

  async function moveTo(items: MessageSummary[], target: string) {
    if (!canChange(items)) return
    const groups = byFolder(items)
    if (groups.length > 1) {
      for (const g of groups) await moveTo(g, target)
      return
    }
    if (items.length === 0) return
    const source = items[0].folder
    if (target === source) return
    const dest = folders.find((f) => f.id === target)
    try {
      await api.moveMessages(scope, source, items.map((m) => m.uid), target)
      dropFromList(items, target)
      setNotice(`${items.length === 1 ? 'Письмо перемещено' : `Перемещено писем: ${items.length}`} в «${dest ? folderLabel(dest) : target}».`)
    } catch (error) {
      setNotice(`Не удалось переместить: ${errorText(error)}`)
    }
  }

  // Сначала проверяем ВСЮ выборку, затем фиксируем маршрут каждой папки.
  function requestDelete(items: MessageSummary[], force = false) {
    if (!canChange(items)) return
    const plan: DeletePlan = { scope, groups: [], toTrash: 0, permanent: 0 }
    for (const group of byFolder(items)) {
      const folder = group[0].folder
      if (!folders.some((f) => f.id === folder && f.selectable)) {
        setNotice('Исходная папка недоступна. Обновите список папок.')
        return
      }
      const target = deleteTarget(folder, trashFor(folders, folder)?.id, force)
      plan.groups.push({ items: group, target })
      if (target.permanent) plan.permanent += group.length
      else plan.toTrash += group.length
    }
    if (plan.permanent) setConfirmDelete(plan)
    else void deleteNow(plan)
  }

  async function deleteNow(plan: DeletePlan) {
    setConfirmDelete(null)
    if (plan.scope.key !== scope.key || plan.scope.session !== scope.session) {
      setNotice('Сеанс изменился. Выберите письма заново.')
      return
    }
    if (!canChange(plan.groups.flatMap((g) => g.items))) return
    const notices = new Set<string>()
    for (const { items, target } of plan.groups) {
      try {
        const outcome = await api.deleteMessages(plan.scope, items[0].folder, items.map((m) => m.uid), target)
        if (outcome !== 'noop') dropFromList(items, target.trash)
        notices.add(deleteNotice[outcome])
      } catch (error) {
        notices.add(`Не удалось удалить из «${items[0].folder}»: ${errorText(error)}`)
        break
      }
    }
    setNotice([...notices].join(' '))
  }

  async function archive(items: MessageSummary[]) {
    if (!canChange(items)) return
    const groups = byFolder(items)
    if (groups.length > 1) {
      for (const g of groups) await archive(g)
      return
    }
    if (items.length === 0) return
    try {
      const target = await ensureArchive(scope, folders, items[0].folder)
      if (target.id === items[0].folder) {
        setNotice('Письмо уже в архиве.')
        return
      }
      if (target.created) await loadFolders()
      await moveTo(items, target.id)
    } catch (error) {
      setNotice(`Не удалось архивировать: ${errorText(error)}`)
    }
  }

  function openInWindow(m: MessageSummary) {
    if (!canChange([m])) return
    api.openMessageWindow(scope, m.folder, m.uid, m.subject || '(без темы)')
      .then(() => { windowOpened.current = true })
      .catch((error) => setNotice(`Не удалось открыть окно: ${errorText(error)}`))
  }

  function openRowMenu(e: React.MouseEvent, m: MessageSummary) {
    e.preventDefault()
    const key = messageKey(m)
    // Как в Outlook: правый щелчок по отмеченным — меню для всех отмеченных, иначе — для этого письма.
    const items = checked.has(key) && checked.size > 1 ? pool.filter((x) => checked.has(messageKey(x))) : [m]
    if (!checked.has(key) && checked.size > 0) setChecked(new Set())
    if (!canChange(items)) return
    setRowMenu({ x: e.clientX, y: e.clientY, items })
  }

  /** Новое письмо: черновик для отдельного окна (там его можно перенести на другой монитор). */
  function newDraft(to: string, files?: PickedFile[]): Draft {
    return { mode: 'new', to, cc: '', bcc: '', subject: '', body: withSignature('', signature), inReplyTo: null, references: null, files, signatureId: sigs?.newId ?? null }
  }

  /** Папка → отправитель; `undefined` — новый черновик. */
  function withSender(draft: Draft, folder?: string | null): Draft {
    if (draft.from !== undefined) return draft
    const from = defaultSender(folder)
    return from ? { ...draft, from } : draft
  }

  /** Открыть новое письмо отдельным окном; если окно не открылось — обычным окном-модалом. */
  function composeInWindow(draft: Draft) {
    const outgoing = withSender(draft, null)
    // E2E: модальное окно вместо отдельного — тесты работают в одном окне.
    if (inlineCompose) { startDraft(outgoing); return }
    const from = profile?.displayName ? `${profile.displayName} <${myAddress}>` : myAddress
    void api.openComposeWindow(JSON.stringify({ from, draft: outgoing })).then(() => {
      // Возврат фокуса в главное окно обновит папки и список после отправки.
      windowOpened.current = true
    }).catch((error) => {
      setNotice(`Не удалось открыть окно письма: ${errorText(error)}`)
      startDraft(outgoing)
    })
  }

  function openComposer(mode: 'new' | 'reply' | 'replyAll' | 'forward') {
    if (mode === 'new' || !detail) {
      composeInWindow(newDraft(''))
      return
    }
    if (mode === 'forward') {
      void forwardDraft(detail, myAddress, replySignature).then(({ draft, error }) => { startDraft(withSender(draft, detail.folder), detail.folder); if (error) setNotice(error) })
      return
    }
    startDraft(withSender(buildDraft(mode, detail, meFor(detail.folder), replySignature), detail.folder), detail.folder)
  }

  function composeTo(to: string) {
    composeInWindow(newDraft(`${to}, `))
  }

  /** Ответ/пересылка из меню — письмо может быть ещё не открыто: загружаем его. */
  async function composeFor(m: MessageSummary, mode: 'reply' | 'replyAll' | 'forward') {
    try {
      const full = detail && messageKey(detail) === messageKey(m) ? detail : await api.getMessage(m.folder, m.uid)
      if (mode === 'forward') {
        const { draft, error } = await forwardDraft(full, myAddress, replySignature)
        startDraft(withSender(draft, full.folder), full.folder)
        if (error) setNotice(error)
        return
      }
      startDraft(withSender(buildDraft(mode, full, meFor(full.folder), replySignature), full.folder), full.folder)
    } catch (error) {
      setNotice(`Не удалось открыть письмо: ${errorText(error)}`)
    }
  }

  return { actionTargets, otherOf, moveTo, requestDelete, deleteNow, archive, openInWindow, openRowMenu, newDraft, composeInWindow, openComposer, composeTo, composeFor }
}
