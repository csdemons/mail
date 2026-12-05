// Персонализация: проверка темы, CSS-переменных, фона и хранения по учётным записям.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

class Store {
  constructor() { this.map = new Map() }
  getItem(k) { return this.map.has(k) ? this.map.get(k) : null }
  setItem(k, v) { this.map.set(k, String(v)) }
  removeItem(k) { this.map.delete(k) }
}
globalThis.localStorage = new Store()
globalThis.window = { dispatchEvent() {} }

const styleMap = new Map()
const classSet = new Set()
globalThis.document = {
  documentElement: {
    style: { setProperty: (k, v) => styleMap.set(k, v), removeProperty: (k) => styleMap.delete(k) },
    classList: { add: (c) => classSet.add(c), remove: (c) => classSet.delete(c), toggle: (c, on) => (on ? classSet.add(c) : classSet.delete(c)), contains: (c) => classSet.has(c) },
  },
  body: { style: {} },
}

const source = await readFile(new URL('../src/personalTheme.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'personalTheme.ts',
}).outputText
const m = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

const theme = {
  id: 'x', name: 'Своя', mode: 'light',
  colors: { accent: '#3478F6', background: '#F5F7FB', sidebar: '#FFFFFF', surface: '#FFFFFF', text: '#1C2633' },
  effects: { panelOpacity: 73, blur: 12, saturation: 140, borderRadius: 16 },
}

test('тема нормализуется: цвет в нижний регистр, эффекты в пределах', () => {
  const t = m.normalizeTheme({ ...theme, effects: { panelOpacity: 5, blur: 99, saturation: 10, borderRadius: -4 } })
  assert.equal(t.colors.accent, '#3478f6')
  assert.equal(t.effects.panelOpacity, 40)
  assert.equal(t.effects.blur, 24)
  assert.equal(t.effects.saturation, 100)
  assert.equal(t.effects.borderRadius, 0)
})

test('без акцента или фона тема считается испорченной', () => {
  assert.equal(m.normalizeTheme({ ...theme, colors: { ...theme.colors, accent: 'red' } }), null)
  assert.equal(m.normalizeTheme({ ...theme, colors: { ...theme.colors, background: '' } }), null)
  assert.equal(m.normalizeTheme(null), null)
})

test('CSS-переменные темы переопределяют палитру программы', () => {
  const css = m.themeCss(m.normalizeTheme(theme))
  assert.equal(css['--atom-accent'], '#3478f6')
  assert.equal(css['--atom-opacity'], '0.73')
  assert.equal(css['--atom-blur'], '12px')
  assert.equal(css['--atom-sat'], '140%')
  assert.equal(css['--atom-radius'], '16px')
  assert.equal(css['--blue'], '#3478f6')
  assert.equal(css['--atom-panel-rgb'], '255, 255, 255')
})

test('фон: цвет, градиент и картинка', () => {
  assert.equal(m.wallpaperCss({ kind: 'solid', color: '#123456' }), '#123456')
  assert.equal(m.wallpaperCss({ kind: 'gradient', from: '#111111', to: '#222222', angle: 90 }), 'linear-gradient(90deg, #111111, #222222)')
  assert.match(m.wallpaperCss({ kind: 'image', img: 'data:image/png;base64,AAAA' }), /^url\("data:image\/png/)
  assert.equal(m.wallpaperCss({ kind: 'none' }), '')
})

test('режим «картинка» не сбрасывается, пока файл не выбран', () => {
  const t = m.normalizeTheme({ ...theme, wallpaper: { kind: 'image', img: '' } })
  assert.equal(t.wallpaper.kind, 'image')
  assert.equal(m.wallpaperCss(t.wallpaper), '')
  assert.equal(m.themeCss(t)['--atom-wallpaper'], undefined, 'фон ставит applyTheme, не themeCss')
})

test('мягкие акценты выводятся из акцента: выделение писем и ссылки', () => {
  const css = m.themeCss(m.normalizeTheme(theme))
  assert.match(css['--accent-soft'], /^#[0-9a-f]{6}$/)
  assert.match(css['--accent-line'], /^#[0-9a-f]{6}$/)
  assert.equal(css['--accent'], '#3478f6')
  assert.notEqual(css['--accent-soft'], css['--accent'], 'выделение не должно быть сплошным акцентом')
})
test('картинка обоев: только растровая data-URL и не больше лимита', () => {
  assert.equal(m.validWallpaperDataUrl('data:image/png;base64,AAAA'), true)
  assert.equal(m.validWallpaperDataUrl('data:image/svg+xml;base64,AAAA'), false)
  assert.equal(m.validWallpaperDataUrl('https://example.org/a.png'), false)
  assert.equal(m.validWallpaperDataUrl(`data:image/jpeg;base64,${'A'.repeat(1_600_001)}`), false)
})

test('темы разных учётных записей не смешиваются', () => {
  globalThis.localStorage = new Store()
  const a = m.normalizeTheme(theme)
  const b = m.normalizeTheme({ ...theme, colors: { ...theme.colors, accent: '#00aa00' } })
  m.saveTheme('ivanov@corp.test', a)
  m.saveTheme('petrov@corp.test', b)
  assert.equal(m.loadTheme('ivanov@corp.test').colors.accent, '#3478f6')
  assert.equal(m.loadTheme('petrov@corp.test').colors.accent, '#00aa00')
  m.resetTheme('ivanov@corp.test')
  assert.equal(m.loadTheme('ivanov@corp.test'), null)
  assert.equal(m.loadTheme('petrov@corp.test').colors.accent, '#00aa00')
})

test('фон-картинка уходит в background-image как url, без shorthand-хвостов', () => {
  const t = m.normalizeTheme({ ...theme, wallpaper: { kind: 'image', img: 'data:image/png;base64,AAAA' } })
  m.applyTheme(t)
  assert.equal(styleMap.get('--atom-accent'), '#3478f6')
  const image = styleMap.get('--atom-wallpaper-image')
  assert.match(image, /^url\("data:image\/png/)
  assert.equal(image.includes('center'), false, 'позиция — отдельным свойством')
  assert.equal(image.includes('cover'), false, 'размер — отдельным свойством')
  assert.equal(globalThis.document.body.style.backgroundImage, image)
  assert.equal(globalThis.document.body.style.backgroundSize, 'cover')
  assert.equal(styleMap.get('--atom-wallpaper-color'), 'transparent')
  assert.equal(classSet.has('has-wallpaper'), true)
  m.applyTheme(null)
  assert.equal(classSet.has('has-wallpaper'), false)
  assert.equal(styleMap.has('--atom-accent'), false)
  assert.equal(globalThis.document.body.style.backgroundImage, '')
})

test('сплошной цвет идёт в background-color, а не в background-image', () => {
  const t = m.normalizeTheme({ ...theme, wallpaper: { kind: 'solid', color: '#ABCDEF' } })
  m.applyTheme(t)
  assert.equal(styleMap.get('--atom-wallpaper-image'), 'none')
  assert.equal(styleMap.get('--atom-wallpaper-color'), '#abcdef')
  assert.equal(globalThis.document.body.style.backgroundImage, 'none')
  assert.equal(globalThis.document.body.style.backgroundColor, '#abcdef')
  assert.equal(classSet.has('has-wallpaper'), true, 'цвет тоже считается фоном')
})

test('градиент идёт в background-image как linear-gradient', () => {
  const t = m.normalizeTheme({ ...theme, wallpaper: { kind: 'gradient', from: '#111111', to: '#222222', angle: 90 } })
  m.applyTheme(t)
  assert.equal(styleMap.get('--atom-wallpaper-image'), 'linear-gradient(90deg, #111111, #222222)')
  assert.equal(styleMap.get('--atom-wallpaper-color'), 'transparent')
})
