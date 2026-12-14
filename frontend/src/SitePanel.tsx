import { useEffect, useRef, useState } from 'react'
import { ArrowLeft, ArrowRight, ExternalLink, RefreshCw, Settings2, Star } from 'lucide-react'
import { api, errorText } from './api'
import { newSiteId, panelBounds, type ExternalSite } from './externalSites'
import type { MailScope } from './mailDelete'

// Сериализация нужна и между размонтированием одной панели и открытием другой.
let operations = Promise.resolve()

export default function SitePanel({ scope, site, active = true, configure, toggleFavorite, separate, browser }: {
  scope: MailScope; site: ExternalSite; active?: boolean; configure?: () => void
  toggleFavorite?: () => void; separate: () => void; browser: () => void
}) {
  const box = useRef<HTMLDivElement>(null)
  const [attempt, retry] = useState(0)
  const [error, setError] = useState('')
  const [blocked, setBlocked] = useState(false)
  const [hint, setHint] = useState('')
  const controls = useRef<((action: 'back' | 'forward' | 'reload') => void) | null>(null)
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
    const request = (action: 'open' | 'resize' | 'hide' | 'close' | 'back' | 'forward' | 'reload', bounds: number[] = [0, 0, 0, 0]) =>
      api.sitePanel({ key, session }, id, action, action === 'open' ? site.url : '', bounds)
    controls.current = (action) => {
      if (!created || !alive || failed) return
      setBlocked(false)
      setHint('')
      operations = operations.then(async () => {
        if (alive && !failed && previous !== 'hidden') await request(action)
      }).catch((e) => { if (alive) setHint(errorText(e)) })
    }
    // Нативный WebView расположен поверх DOM. Скрываем его под модальными окнами.
    function schedule() {
      if (!alive || failed || frame) return
      frame = requestAnimationFrame(() => {
        frame = 0
        if (!element || !alive || failed) return
        const rect = element.getBoundingClientRect()
        const hidden = document.hidden || element.closest?.('[hidden]') || Boolean(document.querySelector('.modal-backdrop, [aria-modal="true"], dialog[open]'))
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
    overlays.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['class', 'open', 'aria-modal', 'hidden'] })
    window.addEventListener('resize', schedule)
    document.addEventListener('visibilitychange', schedule)
    void import('@tauri-apps/api/event').then(({ listen }) =>
      listen<string>('site-panel-blocked', (e) => { if (alive && e.payload === id) setBlocked(true) })
    ).then((off) => { if (alive) unsubscribe = off; else off() }).catch(() => undefined)
    schedule()
    return () => {
      alive = false
      controls.current = null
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

  return <section className="module-view site-panel" hidden={!active} aria-label={site.name}>
    <div className="site-bar">
      <button className="icon-button" title="Назад" aria-label="Назад" onClick={() => controls.current?.('back')}><ArrowLeft size={17} /></button>
      <button className="icon-button" title="Вперёд" aria-label="Вперёд" onClick={() => controls.current?.('forward')}><ArrowRight size={17} /></button>
      <button className="icon-button" title="Обновить" aria-label="Обновить" onClick={() => error ? retry((n) => n + 1) : controls.current?.('reload')}><RefreshCw size={15} /></button>
      <span className="external-text"><b>{site.name}</b><small>{new URL(site.url).origin}</small></span>
      {toggleFavorite && <button className="icon-button site-fav" aria-pressed={!!site.favorite} onClick={toggleFavorite}
        title="Избранное" aria-label="Избранное"><Star size={16} fill={site.favorite ? 'currentColor' : 'none'} /></button>}
      {configure && <button className="secondary-button" onClick={configure}><Settings2 size={15} /> Изменить адрес</button>}
      <button className="text-button" onClick={separate}>В окне</button>
      <button className="secondary-button" onClick={browser}><ExternalLink size={15} /> В браузере</button>
    </div>
    {blocked && <p role="status">Сайт запросил другой адрес или новое окно. Для входа через SSO откройте исходный сайт в браузере.</p>}
    {hint && <p role="status">{hint} <button className="text-button" onClick={() => setHint('')}>Понятно</button></p>}
    {error && <p role="alert">{error}</p>}
    <div className="site-surface" ref={box} />
  </section>
}
