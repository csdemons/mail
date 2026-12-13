import { api, errorText } from './api'
import type { TalkMessage } from './types'
import type { ChatDelivery } from './chatDelivery'

type Callbacks = {
  restore: (d: import('./chatDelivery').Draft) => void
  live: () => boolean
  show: (messages: TalkMessage[], replace: boolean, more: boolean) => void
  cursor: (last: number, common: number) => void
  warning: (text: string) => void
  ready: () => void
}

// Снимок для чтения не меняет отметки прочтения и не задаёт курсор сервера.
export async function chatHistory(model: ChatDelivery, token: string, view: Callbacks) {
  let loaded = false
  let last = 0
  let cached = false
  void model.open(token).then((snapshot) => {
    if (view.live() && snapshot?.draft) view.restore(snapshot.draft)
    if (view.live() && !loaded && snapshot?.messages.length) {
      cached = true
      view.warning('Локальная копия. Проверяем связь с Talk…')
      view.show(snapshot.messages, true, false)
      view.ready()
    }
  }).catch((e) => { if (view.live()) view.warning(errorText(e)) })
  while (view.live()) {
    try {
      const page = loaded ? await api.talkPoll(token, last, false) : await api.talkHistory(token)
      if (!view.live()) return
      if (page.messages.some((m) => m.own) && model.snapshot().items.some((i) => i.phase === 'uncertain')) model.resync()
      if (!loaded || page.messages.length) view.show(page.messages, !loaded, page.more)
      if (!loaded || page.lastId > last || page.lastCommonRead) {
        last = Math.max(last, page.lastId)
        view.cursor(last, page.lastCommonRead ?? 0)
      }
      loaded = true
      view.warning('')
      view.ready()
    } catch (e) {
      if (!view.live()) return
      view.ready()
      view.warning((cached || loaded ? 'Показана последняя доступная переписка. ' : '') + errorText(e))
      await new Promise((resolve) => setTimeout(resolve, 5000))
    }
  }
}
