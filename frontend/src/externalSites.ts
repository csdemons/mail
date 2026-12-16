/** Внешние сайты: адреса хранятся на этом компьютере, по учётной записи. */
export interface ExternalSite {
  id: string
  name: string
  url: string
  favorite?: boolean
}

export const MAX_EXTERNAL_SITES = 20
const PREFIX = 'rrcki-mail.external-sites.'

/** http/https без логина/пароля в адресе; возвращает нормализованный URL. */
export function normalizeSiteUrl(raw: string): string | null {
  const value = raw.trim()
  if (!value || value.length > 2048) return null
  try {
    const url = new URL(value)
    if ((url.protocol !== 'https:' && url.protocol !== 'http:') || !url.hostname) return null
    if (url.username || url.password) return null
    if (['tauri.localhost', 'ipc.localhost'].includes(url.hostname.replace(/\.+$/, ''))) return null
    return url.toString()
  } catch {
    return null
  }
}

export function siteDisplayName(url: string): string {
  try {
    return new URL(url).hostname
  } catch {
    return url
  }
}

function key(account: string): string {
  return PREFIX + encodeURIComponent(account.toLowerCase())
}

export function loadExternalSites(account: string): ExternalSite[] {
  try {
    const raw = localStorage.getItem(key(account))
    if (!raw) return []
    const list: unknown = JSON.parse(raw)
    if (!Array.isArray(list)) return []
    const out: ExternalSite[] = []
    for (const item of list.slice(0, MAX_EXTERNAL_SITES)) {
      if (!item || typeof item !== 'object') continue
      const row = item as Record<string, unknown>
      const url = typeof row.url === 'string' ? normalizeSiteUrl(row.url) : null
      if (!url || typeof row.id !== 'string' || !row.id) continue
      const name = typeof row.name === 'string' && row.name.trim() ? row.name.trim().slice(0, 80) : siteDisplayName(url)
      if (out.some((s) => s.id === row.id || s.url === url)) continue
      out.push({ id: row.id, name, url, ...(row.favorite === true ? { favorite: true } : {}) })
    }
    return out
  } catch {
    return []
  }
}

export function saveExternalSites(account: string, sites: ExternalSite[]): boolean {
  try {
    localStorage.setItem(key(account), JSON.stringify(sites.slice(0, MAX_EXTERNAL_SITES)))
  } catch { return false }
  return true
}

export function newSiteId(): string {
  try {
    return crypto.randomUUID()
  } catch {
    return `${Date.now()}-${Math.random().toString(36).slice(2)}`
  }
}

// Координаты DOM заданы в CSS-пикселях. WebView2 получает физические пиксели.
export function panelBounds(rect: Pick<DOMRect, 'x' | 'y' | 'width' | 'height'>, scale: number, w: number, h: number) {
  const { x, y, width, height } = rect
  if (![x, y, width, height, scale, w, h].every(Number.isFinite) || scale <= 0) return null
  const left = Math.ceil(x * scale)
  const top = Math.ceil(y * scale)
  const right = Math.floor(Math.min(w, x + width) * scale)
  const bottom = Math.floor(Math.min(h, y + height) * scale)
  if (left < 12 || top < 36 || right - left < 32 || bottom - top < 32) return null
  return [left, top, right - left, bottom - top]
}

// Адрес документооборота принадлежит почтовому профилю. Не зависит от каталога сайтов.
const workflowKey = (account: string) => 'rrcki-mail.workflow.' + encodeURIComponent(account.toLowerCase())

export function loadWorkflow(account: string): string {
  try { return normalizeSiteUrl(localStorage.getItem(workflowKey(account)) ?? '') ?? '' }
  catch { return '' }
}

export function saveWorkflow(account: string, address: string): boolean {
  const url = normalizeSiteUrl(address)
  if (address && !url) return false
  try {
    if (url) localStorage.setItem(workflowKey(account), url)
    else localStorage.removeItem(workflowKey(account))
    return true
  } catch { return false }
}

export function visibleSites(sites: ExternalSite[], favoritesOnly: boolean) {
  const favorites = sites.filter((s) => s.favorite)
  return favoritesOnly ? favorites : [...favorites, ...sites.filter((s) => !s.favorite)]
}

export type SiteTabs = { ids: string[]; active: string | null }
export function activateTab(tabs: SiteTabs, id: string | null): SiteTabs {
  const ids = id && !tabs.ids.includes(id) ? [...tabs.ids, id] : tabs.ids
  return { ids, active: id }
}

export function closeTab(tabs: SiteTabs, id: string): SiteTabs {
  const index = tabs.ids.indexOf(id)
  if (index < 0) return tabs
  const ids = tabs.ids.filter((key) => key !== id)
  const active = tabs.active === id ? ids[index] ?? ids[index - 1] ?? null : tabs.active
  return { ids, active }
}

// Событие адресовано одной вкладке. Диагностика не содержит ссылок для перехода.
export type SiteBlock = { reason: 'navigation' | 'popup' | 'credentials' | 'scheme'; address: string | null }

export function siteBlock(payload: unknown, id: string): SiteBlock | null {
  if (!payload || typeof payload !== 'object') return null
  const p = payload as Record<string, unknown>
  const { reason, address } = p
  if (p.id !== id || (reason !== 'navigation' && reason !== 'popup' && reason !== 'credentials' && reason !== 'scheme')) return null
  if (reason === 'popup' && address === 'about:blank') return { reason, address }
  if (typeof address === 'string' && address.length <= 300 && reason !== 'scheme') {
    try {
      const url = new URL(address)
      if ((url.protocol === 'https:' || url.protocol === 'http:') && address === url.origin) return { reason, address }
    } catch { /* сообщение о блокировке остаётся, непроверенный адрес не показываем */ }
  }
  return { reason, address: null }
}

export function blockText({ reason, address }: SiteBlock) {
  switch (reason) {
    case 'popup': return address ? 'Заблокировано новое окно — ' + address : 'Заблокировано новое окно'
    case 'credentials': return 'Заблокирован переход по адресу с логином или паролем'
    case 'scheme': return 'Заблокирован переход по неподдерживаемой схеме'
    case 'navigation': return address ? 'Заблокирован переход на ' + address : 'Заблокирован переход на другой адрес'
  }
}
