/** Внешние сайты: адреса хранятся на этом компьютере, по учётной записи. */
export interface ExternalSite {
  id: string
  name: string
  url: string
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
      out.push({ id: row.id, name, url })
    }
    return out
  } catch {
    return []
  }
}

export function saveExternalSites(account: string, sites: ExternalSite[]): void {
  try {
    localStorage.setItem(key(account), JSON.stringify(sites.slice(0, MAX_EXTERNAL_SITES)))
  } catch {
    /* хранилище недоступно — список останется в памяти */
  }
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
