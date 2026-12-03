// «Настройки → Внешний вид → Персонализация»: цвета, фон, прозрачность и размытие.
// Изменения применяются сразу и сохраняются для текущей учётной записи.
import { useEffect, useRef, useState } from 'react'
import { ImagePlus, RotateCcw, Trash2 } from 'lucide-react'

import { DEFAULTS, loadTheme, normalizeTheme, resetTheme, saveTheme, validWallpaperDataUrl, wallpaperCss } from './personalTheme'
import type { AtomTheme, Wallpaper } from './personalTheme'

const BASE: AtomTheme = {
  id: 'custom',
  name: 'Своя тема',
  mode: 'light',
  colors: { accent: '#3478f6', background: '#f5f7fb', sidebar: '#ffffff', surface: '#ffffff', text: '#1c2633' },
  wallpaper: { kind: 'none' },
  effects: { ...DEFAULTS },
}

const PRESETS: { name: string; theme: AtomTheme }[] = [
  { name: 'Светлая', theme: { ...BASE, id: 'light', name: 'Светлая' } },
  {
    name: 'Тёмная',
    theme: {
      ...BASE, id: 'dark', name: 'Тёмная', mode: 'dark',
      colors: { accent: '#5b9dff', background: '#121821', sidebar: '#18202c', surface: '#1b2431', text: '#e6edf7' },
    },
  },
  {
    name: 'Корпоративная',
    theme: {
      ...BASE, id: 'corp', name: 'Корпоративная',
      colors: { accent: '#2474ed', background: '#eef3fb', sidebar: '#f7faff', surface: '#ffffff', text: '#1c2633' },
      wallpaper: { kind: 'gradient', from: '#e8f0ff', to: '#f7fbff', angle: 160 },
    },
  },
  {
    name: 'Тёплая',
    theme: {
      ...BASE, id: 'warm', name: 'Тёплая',
      colors: { accent: '#b26b2b', background: '#fbf5ec', sidebar: '#fffaf2', surface: '#fffdf8', text: '#2b241c' },
      wallpaper: { kind: 'gradient', from: '#fdf1de', to: '#f7f9ef', angle: 135 },
    },
  },
]

const MAX_SIDE = 1920

/** Сжать картинку в data URL: большие фото иначе не влезут в localStorage. */
async function readImage(file: File): Promise<string> {
  const url = URL.createObjectURL(file)
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image()
      el.onload = () => resolve(el)
      el.onerror = () => reject(new Error('картинка не читается'))
      el.src = url
    })
    const scale = Math.min(1, MAX_SIDE / Math.max(img.width, img.height))
    const canvas = document.createElement('canvas')
    canvas.width = Math.max(1, Math.round(img.width * scale))
    canvas.height = Math.max(1, Math.round(img.height * scale))
    canvas.getContext('2d')?.drawImage(img, 0, 0, canvas.width, canvas.height)
    const data = canvas.toDataURL('image/jpeg', 0.82)
    if (!validWallpaperDataUrl(data)) throw new Error('картинка слишком большая — выберите фото поменьше')
    return data
  } finally {
    URL.revokeObjectURL(url)
  }
}

function ColorRow({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label className="theme-color">
      <input type="color" value={value} onChange={(e) => onChange(e.target.value)} />
      <span>{label}</span>
      <code>{value}</code>
    </label>
  )
}

export default function PersonalizationSettings({ accountKey }: { accountKey: string }) {
  const [theme, setTheme] = useState<AtomTheme>(() => loadTheme(accountKey) ?? BASE)
  const [error, setError] = useState('')
  const fileRef = useRef<HTMLInputElement>(null)

  useEffect(() => { setTheme(loadTheme(accountKey) ?? BASE) }, [accountKey])

  function patch(next: AtomTheme) {
    const safe = normalizeTheme(next)
    if (!safe) return
    setTheme(safe)
    saveTheme(accountKey, safe)
  }

  function patchColors(p: Partial<AtomTheme['colors']>) {
    patch({ ...theme, colors: { ...theme.colors, ...p } })
  }

  function patchEffects(p: Partial<AtomTheme['effects']>) {
    patch({ ...theme, effects: { ...theme.effects, ...p } })
  }

  function patchWallpaper(w: Wallpaper) {
    patch({ ...theme, wallpaper: w })
  }

  async function pickImage(file: File | undefined) {
    if (!file) return
    setError('')
    try {
      patchWallpaper({ kind: 'image', img: await readImage(file) })
    } catch (e) {
      setError(e instanceof Error ? e.message : 'не удалось приложить картинку')
    }
  }

  const w = theme.wallpaper ?? { kind: 'none' }
  return (
    <section className="settings-section" aria-label="Персонализация">
      <h3>Персонализация</h3>
      <p className="settings-hint">
        Цвета, фон и эффекты для этой учётной записи. Изменения видны сразу; у каждой
        учётной записи своя тема.
      </p>

      <div className="theme-presets">
        {PRESETS.map((p) => (
          <button key={p.theme.id} type="button" className="secondary-button" onClick={() => patch({ ...p.theme, colors: { ...p.theme.colors } })}>
            {p.name}
          </button>
        ))}
        <button type="button" className="text-button" onClick={() => { resetTheme(accountKey); setTheme(BASE) }}>
          <RotateCcw size={14} /> Сбросить
        </button>
      </div>

      <div className="theme-colors">
        <ColorRow label="Акцент (кнопки, ссылки, выделение)" value={theme.colors.accent} onChange={(v) => patchColors({ accent: v })} />
        <ColorRow label="Фон" value={theme.colors.background} onChange={(v) => patchColors({ background: v })} />
        <ColorRow label="Панели" value={theme.colors.sidebar} onChange={(v) => patchColors({ sidebar: v })} />
        <ColorRow label="Поля и карточки" value={theme.colors.surface} onChange={(v) => patchColors({ surface: v })} />
        <ColorRow label="Текст" value={theme.colors.text} onChange={(v) => patchColors({ text: v })} />
      </div>
      {/* Без встроенной палитры в программе нет цветов для ссылок и уведомлений:
          они наследуют акцент, поэтому отдельного выбора не требуется. */}

      <h4 className="theme-subhead">Фон</h4>
      <div className="theme-bg-kinds" role="radiogroup" aria-label="Фон">
        {([['none', 'Как в теме'], ['solid', 'Цвет'], ['gradient', 'Градиент'], ['image', 'Своя картинка']] as const).map(([kind, label]) => (
          <button
            key={kind}
            type="button"
            role="radio"
            aria-checked={w.kind === kind}
            className={w.kind === kind ? 'active' : ''}
            onClick={() => {
              if (kind === 'none') patchWallpaper({ kind: 'none' })
              else if (kind === 'solid') patchWallpaper({ kind: 'solid', color: w.kind === 'solid' ? w.color : theme.colors.background })
              else if (kind === 'gradient') patchWallpaper({ kind: 'gradient', from: '#e8f0ff', to: '#f7fbff', angle: 160 })
              else patchWallpaper({ kind: 'image', img: '' })
            }}
          >
            {label}
          </button>
        ))}
      </div>
      {w.kind === 'solid' && <ColorRow label="Цвет фона" value={w.color} onChange={(v) => patchWallpaper({ kind: 'solid', color: v })} />}
      {w.kind === 'gradient' && (
        <div className="theme-gradient">
          <ColorRow label="От" value={w.from} onChange={(v) => patchWallpaper({ ...w, from: v })} />
          <ColorRow label="До" value={w.to} onChange={(v) => patchWallpaper({ ...w, to: v })} />
          <label className="theme-slider">
            <span>Угол: {w.angle}°</span>
            <input type="range" min={0} max={360} step={5} value={w.angle} onChange={(e) => patchWallpaper({ ...w, angle: Number(e.target.value) })} />
          </label>
        </div>
      )}
      {w.kind === 'image' && (
        <div className="theme-image">
          {validWallpaperDataUrl(w.img) ? (
            <div className="theme-image-preview" style={{ backgroundImage: wallpaperCss(w) }} role="img" aria-label="Фон" />
          ) : (
            <p className="settings-hint">Картинка не выбрана — фон остаётся из темы.</p>
          )}
          <input ref={fileRef} type="file" accept="image/png,image/jpeg,image/webp" hidden onChange={(e) => void pickImage(e.target.files?.[0])} />
          <button type="button" className="secondary-button" onClick={() => fileRef.current?.click()}><ImagePlus size={14} /> Выбрать картинку</button>
          {validWallpaperDataUrl(w.img) && (
            <button type="button" className="text-button" onClick={() => patchWallpaper({ kind: 'none' })}><Trash2 size={14} /> Убрать</button>
          )}
        </div>
      )}

      <h4 className="theme-subhead">Эффекты панелей</h4>
      <div className="theme-effects">
        <label className="theme-slider">
          <span>Прозрачность панелей: {theme.effects.panelOpacity}%</span>
          <input type="range" min={40} max={100} value={theme.effects.panelOpacity} onChange={(e) => patchEffects({ panelOpacity: Number(e.target.value) })} />
        </label>
        <label className="theme-slider">
          <span>Размытие фона: {theme.effects.blur} px</span>
          <input type="range" min={0} max={24} value={theme.effects.blur} onChange={(e) => patchEffects({ blur: Number(e.target.value) })} />
        </label>
        <label className="theme-slider">
          <span>Насыщенность: {theme.effects.saturation}%</span>
          <input type="range" min={100} max={180} value={theme.effects.saturation} onChange={(e) => patchEffects({ saturation: Number(e.target.value) })} />
        </label>
        <label className="theme-slider">
          <span>Скругление: {theme.effects.borderRadius} px</span>
          <input type="range" min={0} max={20} value={theme.effects.borderRadius} onChange={(e) => patchEffects({ borderRadius: Number(e.target.value) })} />
        </label>
      </div>
      {error && <div className="settings-error" role="alert">{error}</div>}
    </section>
  )
}
