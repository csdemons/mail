import { useLayoutEffect, useMemo, useState, type Dispatch, type MutableRefObject, type RefObject, type SetStateAction } from 'react'
import { api, errorText } from './api'
import { addOlder, collectOlder, TalkPaging } from './talkPaging'
import type { TalkMessage } from './types'

interface Props {
  token: string | null
  messages: TalkMessage[]
  listRef: RefObject<HTMLDivElement>
  stickToBottom: MutableRefObject<boolean>
  setMessages: Dispatch<SetStateAction<TalkMessage[]>>
  setHasOlder: (more: boolean) => void
  notify: (text: string) => void
}

export function useTalkPaging({ token, messages, listRef, stickToBottom, setMessages, setHasOlder, notify }: Props) {
  const [olderBusy, setOlderBusy] = useState(false)
  const [flash, setFlash] = useState<number | null>(null)
  const paging = useMemo(() => new TalkPaging(), [token])
  useLayoutEffect(() => {
    paging.activate()
    setOlderBusy(false)
    setFlash(null)
    return () => paging.cancel()
  }, [paging])

  async function loadOlder() {
    const first = messages[0]
    const el = listRef.current
    if (!token || !first || olderBusy) return
    const live = paging.begin()
    if (!live()) return
    setFlash(null)
    setOlderBusy(true)
    stickToBottom.current = false
    const fromBottom = el ? el.scrollHeight - el.scrollTop : 0
    try {
      const chunk = await collectOlder(first.id, null, live, (before) => api.talkHistory(token, before))
      if (!chunk || !live()) return
      setMessages((list) => addOlder(list, chunk.rows))
      setHasOlder(chunk.more)
      // Лента остаётся на том же месте, ранние сообщения появляются выше.
      requestAnimationFrame(() => { if (live() && el) el.scrollTop = el.scrollHeight - fromBottom })
    } catch (e) {
      if (live()) notify(`Не удалось загрузить ранние сообщения: ${errorText(e)}`)
    } finally {
      if (live()) setOlderBusy(false)
    }
  }

  /** Перейти к сообщению: догрузить историю до него, прокрутить и подсветить. */
  async function jumpTo(id: number) {
    if (!token) return
    const live = paging.begin()
    if (!live()) return
    stickToBottom.current = false
    setOlderBusy(false)
    setFlash(null)
    const first = messages[0]
    if (first && first.id > id) {
      setOlderBusy(true)
      try {
        const chunk = await collectOlder(first.id, id, live, (before) => api.talkHistory(token, before))
        if (!chunk || !live()) return
        setMessages((list) => addOlder(list, chunk.rows))
        setHasOlder(chunk.more)
      } catch (e) {
        if (live()) notify(`Не удалось загрузить историю: ${errorText(e)}`)
        return
      } finally {
        if (live()) setOlderBusy(false)
      }
    }
    setFlash(id)
    requestAnimationFrame(() => requestAnimationFrame(() => {
      if (!live()) return
      const el = listRef.current?.querySelector(`.talk-msg[data-id="${id}"]`)
      if (el) el.scrollIntoView({ block: 'center' })
      else notify('Сообщение не найдено в истории беседы')
    }))
    window.setTimeout(() => { if (live()) setFlash(null) }, 2500)
  }

  return { loadOlder, jumpTo, olderBusy, flash }
}
