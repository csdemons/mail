import { useState } from 'react'
import { ExternalLink, Globe, Plus, Trash2 } from 'lucide-react'

import { api, errorText } from './api'
import {
  MAX_EXTERNAL_SITES, loadExternalSites, newSiteId, normalizeSiteUrl,
  saveExternalSites, siteDisplayName, type ExternalSite,
} from './externalSites'

/** Модуль «Внешние сайты»: 1С:Документооборот и другие веб-системы в отдельном окне. */
export default function ExternalSitesView({ accountKey, onNotice }: { accountKey: string; onNotice: (text: string) => void }) {
  const [sites, setSites] = useState<ExternalSite[]>(() => loadExternalSites(accountKey))
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')

  function update(next: ExternalSite[]) {
    setSites(next)
    saveExternalSites(accountKey, next)
  }

  function add() {
    const normalized = normalizeSiteUrl(url)
    if (!normalized) {
      onNotice('Нужен адрес сайта по http:// или https:// — без логина и пароля в адресе.')
      return
    }
    if (sites.length >= MAX_EXTERNAL_SITES) {
      onNotice(`Можно добавить не больше ${MAX_EXTERNAL_SITES} сайтов.`)
      return
    }
    if (sites.some((s) => s.url === normalized)) {
      onNotice('Этот сайт уже добавлен.')
      return
    }
    update([...sites, { id: newSiteId(), name: name.trim() || siteDisplayName(normalized), url: normalized }])
    setName('')
    setUrl('')
  }

  async function open(site: ExternalSite) {
    try {
      await api.openSiteWindow(site.url, site.name)
    } catch (e) {
      onNotice(`Не удалось открыть «${site.name}»: ${errorText(e)}`)
    }
  }

  return (
    <div className="module-view external-sites">
      <div className="external-head">
        <div>
          <h2><Globe size={20} /> Внешние сайты</h2>
          <p className="settings-hint">
            Веб-системы открываются в отдельном окне программы. Это окно не получает доступ к командам
            и данным программы. Для входа, печати и SSO при необходимости используйте кнопку «В браузере». Во внутренней сети допустим http, но для внешнего доступа нужен https.
          </p>
        </div>
        <span className="muted">{sites.length} / {MAX_EXTERNAL_SITES}</span>
      </div>

      <form className="external-add" onSubmit={(e) => { e.preventDefault(); add() }}>
        <input
          aria-label="Название сайта"
          placeholder="Название (например, 1С:Документооборот)"
          value={name}
          maxLength={80}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          aria-label="Адрес сайта"
          placeholder="https://doc.example.ru/1c"
          value={url}
          maxLength={2048}
          onChange={(e) => setUrl(e.target.value)}
        />
        <button className="primary-button" type="submit" disabled={!url.trim()}><Plus size={15} /> Добавить</button>
      </form>

      {sites.length === 0 ? (
        <div className="empty-state external-empty">
          <Globe size={30} />
          <strong>Сайты пока не добавлены</strong>
          <span>Добавьте адрес 1С:Документооборота или другой веб-системы выше.</span>
        </div>
      ) : (
        <ul className="external-list">
          {sites.map((site) => (
            <li key={site.id} className="external-card">
              <span className="external-icon"><Globe size={18} /></span>
              <span className="external-text"><b>{site.name}</b><small>{site.url}</small></span>
              <button className="secondary-button" type="button" onClick={() => void open(site)}>
                <ExternalLink size={15} /> Открыть
              </button>
              <button className="text-button" type="button" onClick={() => void api.openLink(site.url).catch((e) => onNotice(`Не удалось открыть в браузере: ${errorText(e)}`))}>
                В браузере
              </button>
              <button className="icon-button" type="button" aria-label={`Удалить ${site.name}`} title="Удалить"
                onClick={() => update(sites.filter((s) => s.id !== site.id))}><Trash2 size={15} /></button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
