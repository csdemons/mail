import { useEffect, useRef, useState } from 'react'
import { ExternalLink, Globe, Plus, Star, Trash2, X } from 'lucide-react'
import { api, errorText } from './api'
import { activateTab, closeTab, loadExternalSites, MAX_EXTERNAL_SITES, newSiteId, normalizeSiteUrl,
  saveExternalSites, siteDisplayName, visibleSites, type ExternalSite, type SiteTabs } from './externalSites'
import type { MailScope } from './mailDelete'
import type { ModulePrefs } from './modulePrefs'
import type { ModuleName } from './viewContext'
import SitePanel from './SitePanel'
import WorkflowView from './WorkflowView'
import './webModules.css'

export interface WebSection {
  scope: MailScope
  embedded: boolean
  visible: boolean
  onNotice: (text: string) => void
}

export default function ExternalSitesView({ scope, module, prefs, onNotice }: {
  scope: MailScope; module: ModuleName; prefs: ModulePrefs; onNotice: (text: string) => void
}) {
  const [embedded, setEmbedded] = useState(false)
  const enabled = prefs.external || prefs.workflow
  useEffect(() => {
    if (!enabled || import.meta.env.MODE === 'legacy') return
    let alive = true
    void api.appInfo().then((info) => { if (alive) setEmbedded(info.os === 'windows') }).catch(() => undefined)
    return () => { alive = false }
  }, [enabled])

  // При смене раздела скрываем, при отключении или смене сеанса уничтожаем.
  const shared = { scope, embedded, onNotice }
  return <>
    {prefs.external && <Sites {...shared} visible={module === 'external'} />}
    {prefs.workflow && <WorkflowView {...shared} visible={module === 'workflow'} />}
  </>
}

function Sites({ scope, onNotice, embedded, visible }: WebSection) {
  const [tabs, setTabs] = useState<SiteTabs>({ ids: [], active: null })
  const [sites, setSites] = useState(() => loadExternalSites(scope.key))
  const [favorites, setFavorites] = useState(false)
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const shown = visibleSites(sites, favorites)
  const opened = tabs.ids.flatMap((id) => sites.filter((s) => s.id === id))
  const current = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (visible && tabs.active) current.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
  }, [tabs.active, visible])

  function update(next: ExternalSite[]) {
    setSites(next)
    if (!saveExternalSites(scope.key, next)) onNotice('Изменения списка сайтов действуют только до закрытия программы.')
  }

  function add() {
    const normalized = normalizeSiteUrl(url)
    if (!normalized) return onNotice('Нужен адрес HTTP или HTTPS без логина и пароля.')
    if (sites.length >= MAX_EXTERNAL_SITES) return onNotice(`Можно сохранить до ${MAX_EXTERNAL_SITES} сайтов.`)
    if (sites.some((s) => s.url === normalized)) return onNotice('Этот сайт уже добавлен.')
    update([...sites, { id: newSiteId(), name: name.trim() || siteDisplayName(normalized), url: normalized }])
    setFavorites(false)
    setName('')
    setUrl('')
  }

  function toggle(id: string) {
    update(sites.map((s) => s.id === id ? { ...s, favorite: !s.favorite } : s))
  }
  function remove(site: ExternalSite) {
    if (!window.confirm(`Удалить «${site.name}» из списка? Открытая вкладка этого сайта закроется.`)) return
    setTabs((t) => closeTab(t, site.id))
    update(sites.filter((s) => s.id !== site.id))
  }
  function select(id: string | null) { setTabs((t) => activateTab(t, id)) }
  function separate(s: ExternalSite) { void api.openSiteWindow(scope, s.url, s.name).catch((e) => onNotice(errorText(e))) }
  function browser(s: ExternalSite) { void api.openLink(s.url).catch((e) => onNotice(errorText(e))) }

  return <section className="module-view web-section" hidden={!visible} aria-label="Внешние сайты">
    {opened.length > 0 && <nav className="site-tabs" aria-label="Вкладки сайтов">
      <button className="site-catalog" aria-pressed={!tabs.active} onClick={() => select(null)}><Globe size={16} /> Все сайты</button>
      {opened.map((s) => (
        <div className="site-tab" key={s.id} ref={s.id === tabs.active ? current : undefined} data-active={s.id === tabs.active}>
          <button className="site-tab-name" onClick={() => select(s.id)} title={s.name} aria-pressed={s.id === tabs.active}>{s.name}</button>
          <button className="icon-button" aria-label={`Закрыть вкладку ${s.name}`} title="Закрыть вкладку"
            onClick={() => setTabs((t) => closeTab(t, s.id))}><X size={14} /></button>
        </div>
      ))}
    </nav>}
    {opened.map((s) => <SitePanel key={s.id} scope={scope} site={s} active={visible && s.id === tabs.active}
      toggleFavorite={() => toggle(s.id)} separate={() => separate(s)} browser={() => browser(s)} />)}
    {!tabs.active && <div className="module-view external-sites">
      <div className="external-head">
        <div>
          <h2><Globe size={20} /> Внешние сайты</h2>
          <p className="settings-hint">{embedded ? 'Сайты открываются во вкладках.' : 'Сайты открываются в отдельном окне.'}
            {' '}Для входа через другой домен и печати используйте браузер.</p>
        </div>
        <span className="muted">{sites.length} / {MAX_EXTERNAL_SITES}</span>
      </div>
      <form className="external-add" onSubmit={(e) => { e.preventDefault(); add() }}>
        <input aria-label="Название сайта" placeholder="Название сайта" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} />
        <input aria-label="Адрес сайта" placeholder="https://portal.example.org" value={url} maxLength={2048} onChange={(e) => setUrl(e.target.value)} />
        <button className="primary-button" type="submit" disabled={!url.trim()}><Plus size={15} /> Добавить</button>
      </form>
      <div className="site-filters">
        <button aria-pressed={!favorites} onClick={() => setFavorites(false)}>Все</button>
        <button aria-pressed={favorites} onClick={() => setFavorites(true)}><Star size={15} /> Избранное</button>
      </div>
      {shown.length === 0 ? <div className="empty-state external-empty">
        {favorites ? <Star size={30} /> : <Globe size={30} />}
        <strong>{favorites ? 'В избранном пока пусто' : 'Сайты пока не добавлены'}</strong>
        <span>{favorites ? 'Нажмите звезду рядом с нужным сайтом.' : 'Добавьте адрес портала или другой веб-системы.'}</span>
      </div> : <ul className="site-cards">
        {shown.map((s) => <li key={s.id} className="external-card">
          <button className="icon-button site-fav" aria-pressed={!!s.favorite} title={s.favorite ? 'Убрать из избранного' : 'В избранное'}
            aria-label={`Избранное — ${s.name}`} onClick={() => toggle(s.id)}><Star size={17} fill={s.favorite ? 'currentColor' : 'none'} /></button>
          <span className="external-text"><b>{s.name}</b><small>{s.url}</small></span>
          {embedded && <button className="primary-button" onClick={() => select(s.id)}>
            {tabs.ids.includes(s.id) ? 'К вкладке' : 'Открыть'}
          </button>}
          <button className="secondary-button" onClick={() => separate(s)}><ExternalLink size={15} /> В окне</button>
          <button className="text-button" onClick={() => browser(s)}>В браузере</button>
          <button className="icon-button" aria-label={`Удалить ${s.name}`} title="Удалить" onClick={() => remove(s)}><Trash2 size={15} /></button>
        </li>)}
      </ul>}
    </div>}
  </section>
}
