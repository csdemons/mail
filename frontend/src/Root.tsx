import { useEffect, useState } from 'react'

import { api, errorText, resetSession } from './api'
import App from './App'
import NewYearOrnament from './NewYearOrnament'
import MessageWindow from './MessageWindow'
import ComposeWindow from './ComposeWindow'
import Login from './Login'
import LockScreen from './LockScreen'
import UpdateNotice from './UpdateNotice'
import { ContextMenuHost } from './PopupMenu'
import { forgetView } from './viewContext'
import kurchatovLogo from './assets/kurchatov-logo.png'
import type { Account, MessageSummary, Settings } from './types'

type State =
  | { kind: 'starting' }
  | { kind: 'login'; settings: Settings | null; error: string }
  | { kind: 'locked'; account: Account }
  | { kind: 'ready'; account: Account; warning: string; open?: MessageSummary | null }

export default function Root() {
  // Окно отдельного письма: вход уже выполнен в главном окне (общее состояние бэкенда).
  const msg = window.__RRCKI_MESSAGE
  const compose = window.__RRCKI_COMPOSE
  return (
    <>
      <NewYearOrnament />
      {msg ? <MessageWindow {...msg} />
        : compose ? <ComposeWindow payload={compose} />
        : <MainRoot />}
      <ContextMenuHost />
    </>
  )
}

function MainRoot() {
  const [state, setState] = useState<State>({ kind: 'starting' })

  useEffect(() => {
    let cancelled = false
    void (async () => {
      const settings = await api.getSettings().catch(() => null)
      try {
        const account = await api.autoLogin()
        if (cancelled) return
        setState(!account
          ? { kind: 'login', settings, error: '' }
          : account.locked ? { kind: 'locked', account } : { kind: 'ready', account, warning: '' })
      } catch (error) {
        if (!cancelled) setState({ kind: 'login', settings, error: errorText(error) })
      }
    })()
    return () => { cancelled = true }
  }, [])

  if (state.kind === 'starting') {
    return (
      <div className="splash">
        <img className="brand-logo" src={kurchatovLogo} alt="" />
        <span>Подключение к почте…</span>
      </div>
    )
  }

  async function logout(resetTotp = false) {
    // Несделанное без сети пропадёт вместе с письмами на компьютере — спросить.
    if (state.kind === 'ready' && state.account.scope) {
      const nc = await api.ncStatus().catch(() => null)
      if (nc?.connected && nc.chatId) {
        const chat = await api.talkLocal<{ items: unknown[]; drafts: number } | null>(state.account.scope, nc.chatId, { kind: 'list' })
          .catch(() => undefined)
        if ((chat === undefined || chat?.items.length || chat?.drafts) &&
          !window.confirm('В чате могут оставаться черновики или неотправленные сообщения. При выходе они будут удалены. Всё равно выйти?')) return
      }
    }
    const q = await api.offlineQueue().catch(() => null)
    if (!q || q.queueError) {
      if (!window.confirm('Не удалось проверить очередь. При выходе локальные письма и очередь будут удалены. Всё равно выйти?')) return
    } else if (q.items.length > 0 || q.conflicts.some((c) => c.canRetry)) {
      const mails = q.items.filter((i) => i.send).length + q.conflicts.filter((c) => c.canRetry).length
      const what = mails > 0 ? 'В очереди или конфликтах есть сохранённые письма.' : 'Есть незавершённые действия.'
      if (!window.confirm(`${what} При выходе они будут потеряны. Выйти?`)) return
    }
    if (state.kind === 'ready' || state.kind === 'locked') forgetView(`${state.account.username}@${state.account.host}`.toLowerCase())
    await api.logout(resetTotp).catch(() => undefined)
    resetSession()
    // Остались другие учётные записи — переходим в первую из них.
    const next = (await api.accountsList().catch(() => [])).find((a) => a.canSwitch)
    if (next) {
      try {
        const r = await api.accountSwitch(next.key)
        setState(r.account.locked ? { kind: 'locked', account: r.account } : { kind: 'ready', account: r.account, warning: r.warning ?? '' })
        return
      } catch { /* экран входа */ }
    }
    const settings = await api.getSettings().catch(() => null)
    setState({ kind: 'login', settings, error: '' })
  }

  async function switchTo(key: string, open?: MessageSummary): Promise<string | null> {
    try {
      const r = await api.accountSwitch(key)
      resetSession()
      setState(r.account.locked
        ? { kind: 'locked', account: r.account }
        : { kind: 'ready', account: r.account, warning: r.warning ?? '', open: open ?? null })
      return null
    } catch (error) {
      return `Не удалось переключиться: ${errorText(error)}`
    }
  }

  if (state.kind === 'locked') {
    return (
      <LockScreen
        account={state.account}
        onUnlocked={(result) => { resetSession(); setState({ kind: 'ready', account: result.account, warning: result.warning ?? '' }) }}
        onLogout={(reset) => void logout(reset)}
      />
    )
  }

  if (state.kind === 'login') {
    return (
      <>
      <UpdateNotice />
      <Login
        initial={state.settings}
        initialError={state.error}
        onLoggedIn={(result) => {
          resetSession()
          setState(result.account.locked
            ? { kind: 'locked', account: result.account }
            : { kind: 'ready', account: result.account, warning: result.warning ?? '' })
        }}
      />
      </>
    )
  }

  if (!state.account.scope) return <p role="alert">Сеанс не открыт. Перезапустите приложение.</p>
  return (
    <>
    <UpdateNotice />
    <App
      key={state.account.scope.session}
      scope={state.account.scope}
      account={state.account}
      initialNotice={state.warning}
      initialOpen={state.open}
      onSwitch={switchTo}
      onLogout={() => void logout()}
      onLock={() => {
        const account = state.account
        void api.lockApp().then(() => { resetSession(); setState({ kind: 'locked', account }) }).catch(() => undefined)
      }}
    />
    </>
  )
}
