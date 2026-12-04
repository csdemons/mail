// Персонализация внешнего вида: цвета, фон (цвет, градиент, обои, картинка),
// прозрачность и размытие панелей. Тема хранится на компьютере отдельно для каждой
// учётной записи; применяется через CSS-переменные, без пересборки приложения.

export interface AtomThemeColors {
  accent: string
  background: string
  sidebar: string
  surface: string
  text: string
}

export interface AtomThemeEffects {
  /** Непрозрачность панелей, 40–100 %. */
  panelOpacity: number
  /** Размытие фона панелей, 0–24 px. */
  blur: number
  /** Насыщенность размытого фона, 100–180 %. */
  saturation: number
  /** Скругление карточек и окон, 0–20 px. */
  borderRadius: number
}

export type Wallpaper =
  | { kind: 'none' }
  | { kind: 'solid'; color: string }
  | { kind: 'gradient'; from: string; to: string; angle: number }
  | { kind: 'image'; img: string }

export interface AtomTheme {
  id: string
  name: string
  mode: 'light' | 'dark'
  colors: AtomThemeColors
  wallpaper?: Wallpaper
  effects: AtomThemeEffects
}

export const DEFAULTS: AtomThemeEffects = { panelOpacity: 100, blur: 0, saturation: 100, borderRadius: 10 }
export const OPACITY_RANGE = [40, 100] as const
export const BLUR_RANGE = [0, 24] as const
export const SATURATION_RANGE = [100, 180] as const
export const RADIUS_RANGE = [0, 20] as const

const hex = (v: unknown): string => (typeof v === 'string' && /^#[0-9a-f]{6}$/i.test(v.trim()) ? v.trim().toLowerCase() : '')
const clamp = (v: unknown, [min, max]: readonly [number, number], fallback: number) => {
  const n = Math.round(Number(v))
  return Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback
}

/** Проверка значения обоев: только картинка data:image/…, до 1,6 МБ. */
export function validWallpaperDataUrl(value: unknown): value is string {
  return typeof value === 'string' && /^data:image\/(png|jpeg|webp);base64,/i.test(value) && value.length <= 1_600_000
}

/** Приводит тему из хранилища к безопасному виду; null — тема непригодна. */
export function normalizeTheme(value: unknown): AtomTheme | null {
  if (!value || typeof value !== 'object') return null
  const v = value as Partial<AtomTheme>
  const colors = v.colors ?? ({} as Partial<AtomThemeColors>)
  const effects = v.effects ?? ({} as Partial<AtomThemeEffects>)
  const accent = hex(colors.accent)
  const background = hex(colors.background)
  const sidebar = hex(colors.sidebar)
  const surface = hex(colors.surface)
  const text = hex(colors.text)
  // Без акцента и фона тема бессмысленна — считаем её испорченной.
  if (!accent || !background) return null
  let wallpaper: Wallpaper = { kind: 'none' }
  const w = v.wallpaper
  if (w?.kind === 'solid' && hex(w.color)) wallpaper = { kind: 'solid', color: hex(w.color) }
  else if (w?.kind === 'gradient' && hex(w.from) && hex(w.to)) {
    wallpaper = { kind: 'gradient', from: hex(w.from), to: hex(w.to), angle: clamp(w.angle, [0, 360], 160) }
  } else if (w?.kind === 'image') {
    // Пустая картинка — ещё не выбранный фон: режим «картинка» сохраняется,
    // иначе кнопка выбора пропадает сразу после нажатия.
    if (typeof w.img === 'string' && (w.img === '' || validWallpaperDataUrl(w.img))) wallpaper = { kind: 'image', img: w.img }
  }
  return {
    id: typeof v.id === 'string' && v.id ? v.id.slice(0, 64) : 'custom',
    name: typeof v.name === 'string' && v.name.trim() ? v.name.trim().slice(0, 60) : 'Своя тема',
    mode: v.mode === 'dark' ? 'dark' : 'light',
    colors: { accent, background, sidebar: sidebar || background, surface: surface || background, text: text || (v.mode === 'dark' ? '#e6edf7' : '#1c2633') },
    wallpaper,
    effects: {
      panelOpacity: clamp(effects.panelOpacity, OPACITY_RANGE, DEFAULTS.panelOpacity),
      blur: clamp(effects.blur, BLUR_RANGE, DEFAULTS.blur),
      saturation: clamp(effects.saturation, SATURATION_RANGE, DEFAULTS.saturation),
      borderRadius: clamp(effects.borderRadius, RADIUS_RANGE, DEFAULTS.borderRadius),
    },
  }
}

const rgb = (v: string) => {
  const n = parseInt(v.slice(1), 16)
  return `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`
}

/** Смешивает два цвета: k = 0 — первый, 1 — второй. */
function mix(a: string, b: string, k: number): string {
  const na = parseInt(a.slice(1), 16)
  const nb = parseInt(b.slice(1), 16)
  const ch = (shift: number) => {
    const x = (na >> shift) & 255
    const y = (nb >> shift) & 255
    return Math.round(x + (y - x) * k).toString(16).padStart(2, '0')
  }
  return `#${ch(16)}${ch(8)}${ch(0)}`
}

/** CSS-переменные темы. Чистая функция — проверяется тестами. */
export function themeCss(theme: AtomTheme): Record<string, string> {
  const e = theme.effects
  return {
    '--atom-accent': theme.colors.accent,
    '--atom-bg': theme.colors.background,
    '--atom-panel': theme.colors.sidebar,
    '--atom-panel-rgb': rgb(theme.colors.sidebar),
    '--atom-surface': theme.colors.surface,
    '--atom-text': theme.colors.text,
    '--atom-opacity': String(e.panelOpacity / 100),
    '--atom-blur': `${e.blur}px`,
    '--atom-sat': `${e.saturation}%`,
    '--atom-radius': `${e.borderRadius}px`,
    // Переопределяем палитру программы, чтобы тема подхватилась везде, где уже есть переменные.
    '--blue': theme.colors.accent,
    '--accent': theme.colors.accent,
    '--accent-soft': mix(theme.colors.accent, theme.colors.background, 0.88),
    '--accent-soft2': mix(theme.colors.accent, theme.colors.background, 0.8),
    '--accent-line': mix(theme.colors.accent, theme.colors.background, 0.55),
    '--accent-ink': mix(theme.colors.accent, '#000000', 0.15),
    '--text': theme.colors.text,
    '--surface': theme.colors.surface,
    '--panel': theme.colors.sidebar,
  }
}

/** CSS-фон для превью и правила `background` (не `background-image`). */
export function wallpaperCss(w: Wallpaper | undefined): string {
  if (!w || w.kind === 'none') return ''
  if (w.kind === 'solid') return w.color
  if (w.kind === 'gradient') return `linear-gradient(${w.angle}deg, ${w.from}, ${w.to})`
  if (!validWallpaperDataUrl(w.img)) return ''
  return `url("${w.img}") center / cover no-repeat fixed`
}

export function applyTheme(theme: AtomTheme | null): void {
  const root = document.documentElement
  const keys = ['--atom-accent', '--atom-bg', '--atom-panel', '--atom-panel-rgb', '--atom-surface', '--atom-text', '--atom-opacity', '--atom-blur', '--atom-sat', '--atom-radius', '--atom-wallpaper-image', '--atom-wallpaper-color', '--blue', '--accent', '--accent-soft', '--accent-soft2', '--accent-line', '--accent-ink', '--text', '--surface', '--panel']
  keys.forEach((k) => root.style.removeProperty(k))
  document.body.style.backgroundImage = ''
  document.body.style.backgroundSize = ''
  document.body.style.backgroundPosition = ''
  document.body.style.backgroundRepeat = ''
  document.body.style.backgroundAttachment = ''
  document.body.style.backgroundColor = ''
  if (!theme) {
    root.classList.remove('atom-personal')
    root.classList.remove('has-wallpaper')
    return
  }
  const css = themeCss(theme)
  for (const [k, v] of Object.entries(css)) root.style.setProperty(k, v)
  const w = theme.wallpaper
  // background-image принимает только изображение или градиент; сплошной цвет —
  // отдельным background-color, иначе браузер отбрасывает значение целиком.
  const image = w?.kind === 'image' && validWallpaperDataUrl(w.img)
    ? `url("${w.img}")`
    : w?.kind === 'gradient' ? `linear-gradient(${w.angle}deg, ${w.from}, ${w.to})` : 'none'
  const solid = w?.kind === 'solid' ? w.color : ''
  const raster = image.startsWith('url(')
  document.body.style.backgroundImage = image
  document.body.style.backgroundSize = raster ? 'cover' : ''
  document.body.style.backgroundPosition = raster ? 'center' : ''
  document.body.style.backgroundRepeat = raster ? 'no-repeat' : ''
  document.body.style.backgroundAttachment = image !== 'none' ? 'fixed' : ''
  document.body.style.backgroundColor = solid
  root.style.setProperty('--atom-wallpaper-image', image)
  root.style.setProperty('--atom-wallpaper-color', solid || 'transparent')
  root.classList.toggle('has-wallpaper', image !== 'none' || Boolean(solid))
  root.classList.add('atom-personal')
}

const KEY = (accountKey: string) => `atom.theme.${accountKey}`

export function loadTheme(accountKey: string): AtomTheme | null {
  try {
    const raw = localStorage.getItem(KEY(accountKey))
    return raw ? normalizeTheme(JSON.parse(raw)) : null
  } catch {
    return null
  }
}

export function saveTheme(accountKey: string, theme: AtomTheme): void {
  try {
    localStorage.setItem(KEY(accountKey), JSON.stringify(theme))
  } catch {
    /* нет места — тема применится до перезапуска */
  }
  window.dispatchEvent(new Event('atom-theme'))
}

export function resetTheme(accountKey: string): void {
  try {
    localStorage.removeItem(KEY(accountKey))
  } catch {
    /* ignore */
  }
  window.dispatchEvent(new Event('atom-theme'))
}

