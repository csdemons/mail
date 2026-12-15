import { useEffect, useRef, useState } from 'react'
import type { ChatDelivery } from './chatDelivery'
import { ownerKey, updateWriters, typingLabel, type TypingPage, type Writers } from './talkEvents'

export function useTalkTyping(model: ChatDelivery, token: string | null) {
  const [label, setLabel] = useState({ token, text: '' })
  const input = useRef<(active: boolean) => void>(() => {})
  useEffect(() => {
    setLabel({ token, text: '' })
    if (!token) return
    const owner = ownerKey()
    let attempted = false
    let writers: Writers = new Map()
    let disposed = false
    let joined = false
    let wanted = false
    let sent = false
    let publishing = Promise.resolve()
    let retry = 5000
    let idle: ReturnType<typeof setTimeout>
    let next: ReturnType<typeof setTimeout>
    let last = 0
    let text = ''
    const paint = (page?: TypingPage) => {
      writers = updateWriters(writers, Date.now(), page)
      const current = typingLabel(writers)
      if (text !== current) { text = current; setLabel({ token, text }) }
    }
    function publish(active: boolean) {
      wanted = active
      if (!joined || (sent === active && (!active || Date.now() - last < 5000))) return
      sent = active
      last = Date.now()
      publishing = publishing.then(async () => {
        if (active && (disposed || !wanted)) return
        await model.live(owner, { op: 'typing', active })
      }).catch(() => { sent = false })
    }
    input.current = (active) => {
      clearTimeout(idle)
      publish(active && !document.hidden)
      if (active) idle = setTimeout(() => publish(false), 3500)
    }
    const stop = () => input.current(false)
    const expire = setInterval(() => paint(), 1000)
    const leave = () => model.live(owner, { op: 'leave' }).catch(() => undefined)
    async function listen() {
      if (disposed || !token) return
      try {
        if (!joined) {
          attempted = true
          const ok = await model.live<boolean>(owner, { op: 'join', token })
          if (!ok) return
          if (disposed) { void leave(); return }
          joined = true
          publish(wanted)
        }
        const page = await model.live<TypingPage>(owner, { op: 'pull' })
        if (disposed) return
        paint(page)
        retry = 5000
        next = setTimeout(listen, 180)
      } catch {
        if (disposed) return
        joined = sent = false
        paint({ online: [], events: [] })
        await leave()
        if (!disposed) next = setTimeout(listen, retry)
        retry = Math.min(120000, retry * 2)
      }
    }
    window.addEventListener('blur', stop)
    document.addEventListener('visibilitychange', stop)
    next = setTimeout(listen, 250)
    return () => {
      disposed = true
      stop()
      input.current = () => {}
      clearTimeout(next)
      clearInterval(expire)
      window.removeEventListener('blur', stop)
      document.removeEventListener('visibilitychange', stop)
      if (attempted) void publishing.then(leave)
    }
  }, [model, token])
  return { text: label.token === token ? label.text : '', input }
}
