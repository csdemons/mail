import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ExternalLink, RefreshCw } from 'lucide-react'
import { api, errorText } from './api'
import { newSiteId, panelBounds, type ExternalSite } from './externalSites'
import type { MailScope } from './mailDelete'

// Сериализация нужна и между размонтированием одной панели и открытием другой.
let operations = Promise.resolve()

export default function SitePanel({ scope, site, back, separate, browser }: {
  scope: MailScope; site: ExternalSite; back: () => void; separate: () => void; browser: () => void
}) {
  const box = useRef<HTMLDivElement>(null)
  const [attempt, retry] = useState(0)
  const [error, setError] = useState('')
  const [blocked, setBlocked] = useState(false)
  const { key, session } = scope
  useEffect(() => {
    const element = box.current
    if (!element) return
    const id = newSiteId()
    let alive = true
    let created = false
    let failed = false
    let previous = ''
    let frame = 0
    let unsubscribe: (() => void) | undefined
    setError('')
    setBlocked(false)
    const request = (action: 'open' | 'resize' | 'hide' | 'close', bounds: number[] = [0, 0, 0, 0]) =>
      api.sitePanel({ key, session }, id, action, action === 'open' ? site.url : '', bounds)
    // Нативный WebView расположен поверх DOM. Скрываем его под модальными окнами.
    function schedule() {
      if (!alive || failed || frame) return
      frame = requestAnimationFrame(() => {
        frame = 0
        if (!element || !alive || failed) return
        const rect = element.getBoundingClientRect()
        const hidden = document.hidden || Boolean(document.querySelector('.modal-backdrop, [aria-modal="true"], dialog[open]'))
          || document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2) !== element
        const bounds = hidden ? null : panelBounds(rect, window.devicePixelRatio, innerWidth, innerHeight)
        const signature = bounds?.join(',') ?? 'hidden'
        if (signature === previous) return
        previous = signature
        operations = operations.then(async () => {
          if (!alive || failed || previous !== signature) return
          if (!bounds) {
            if (created) await request('hide')
            return
          }
          await request(created ? 'resize' : 'open', bounds)
          created = true
        }).catch(async (e) => {
          failed = true
          await request('close').catch(() => undefined)
          if (alive) setError(errorText(e))
        })
      })
    }
    const observer = new ResizeObserver(schedule)
    observer.observe(element)
    const overlays = new MutationObserver(schedule)
    overlays.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'open', 'aria-modal'] })
    window.addEventListener('resize', schedule)
    document.addEventListener('visibilitychange', schedule)
    void import('@tauri-apps/api/event').then(({ listen }) =>
      listen<string>('site-panel-blocked', (e) => { if (alive && e.payload === id) setBlocked(true) })
    ).then((off) => { if (alive) unsubscribe = off; else off() }).catch(() => undefined)
    schedule()
    return () => {
      alive = false
      cancelAnimationFrame(frame)
      observer.disconnect()
      overlays.disconnect()
      unsubscribe?.()
      window.removeEventListener('resize', schedule)
      document.removeEventListener('visibilitychange', schedule)
      operations = operations.then(async () => {
        if (created) await request('close')
      }).catch(() => undefined)
    }
  }, [site.url, key, session, attempt])

  return <section className="module-view site-panel">
    <div className="site-bar">
      <button className="secondary-button" onClick={back}><ArrowLeft size={15} /> Все сайты</button>
      <span className="external-text"><b>{site.name}</b><small>{new URL(site.url).origin}</small></span>
      <button className="icon-button" title="Открыть заново" aria-label="Открыть заново" onClick={() => retry((n) => n + 1)}><RefreshCw size={15} /></button>
      <button className="text-button" onClick={separate}>В окне</button>
      <button className="secondary-button" onClick={browser}><ExternalLink size={15} /> В браузере</button>
    </div>
    {blocked && <p role="status">Сайт запросил другой адрес или новое окно. Для входа через SSO откройте исходный сайт в браузере.</p>}
    {error && <p role="alert">{error}</p>}
    <div className="site-surface" ref={box} />
  </section>
}
