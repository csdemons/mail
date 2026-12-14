// Внешние сайты: проверка адресов и локального списка.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

class Store {
  constructor() { this.map = new Map() }
  removeItem(key) { this.map.delete(key) }
  getItem(key) { return this.map.has(key) ? this.map.get(key) : null }
  setItem(key, value) { this.map.set(key, String(value)) }
}
globalThis.localStorage = new Store()

const source = await readFile(new URL('../src/externalSites.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'externalSites.ts',
}).outputText
const mod = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

test('адрес сайта: http/https, без логина и пароля', () => {
  assert.equal(mod.normalizeSiteUrl('https://doc.example.ru/1c'), 'https://doc.example.ru/1c')
  assert.equal(mod.normalizeSiteUrl('http://doc.example.ru/1c'), 'http://doc.example.ru/1c')
  assert.equal(mod.normalizeSiteUrl('javascript:alert(1)'), null)
  assert.equal(mod.normalizeSiteUrl('https://user:pass@doc.example.ru/'), null)
  assert.equal(mod.normalizeSiteUrl('ftp://doc.example.ru/'), null)
  assert.equal(mod.normalizeSiteUrl(''), null)
})

test('список сайтов хранится по учётной записи и фильтрует мусор', () => {
  globalThis.localStorage = new Store()
  const site = { id: '1', name: '1С', url: 'https://doc.example.ru/1c' }
  mod.saveExternalSites('user@example.ru', [site])
  assert.deepEqual(mod.loadExternalSites('user@example.ru'), [site])
  assert.deepEqual(mod.loadExternalSites('other@example.ru'), [])

  globalThis.localStorage.setItem('rrcki-mail.external-sites.user%40example.ru', JSON.stringify([
    { id: 'bad', name: 'x', url: 'javascript:alert(1)' },
    { id: 'ok', name: '  ', url: 'https://doc.example.ru/' },
  ]))
  const loaded = mod.loadExternalSites('user@example.ru')
  assert.equal(loaded.length, 1)
  assert.equal(loaded[0].name, 'doc.example.ru')
})

test('размеры панели учитывают масштаб WebView2 и границы окна', () => {
  const rect = { x: 60, y: 80, width: 900, height: 700 }
  assert.deepEqual(mod.panelBounds(rect, 1.5, 960, 780), [90, 120, 1350, 1050])
  assert.deepEqual(mod.panelBounds(rect, 1.25, 800, 600), [75, 100, 925, 650])
  assert.equal(mod.panelBounds({ ...rect, y: 0 }, 1, 960, 780), null)
  assert.equal(mod.panelBounds({ ...rect, width: 0 }, 1, 960, 780), null)
  assert.equal(mod.panelBounds(rect, NaN, 960, 780), null)
})

test('служебные адреса WebView недоступны для сайтов', () => {
  assert.equal(mod.normalizeSiteUrl('https://tauri.localhost/'), null)
  assert.equal(mod.normalizeSiteUrl('http://ipc.localhost./'), null)
})

test('права получает только главная страница, а не все страницы окна', async () => {
  const read = async (name) => JSON.parse(await readFile(new URL('../../src-tauri/capabilities/' + name + '.json', import.meta.url), 'utf8'))
  const main = await read('default')
  assert.deepEqual(main.webviews, ['main'])
  assert.equal(main.windows, undefined)
  assert.equal(main.remote, undefined)
  assert.ok(main.permissions.includes('allow-site-panel'))
  assert.ok(!(await read('message-window')).permissions.includes('allow-site-panel'))
})

test('панель открывается один раз, скрывается под настройками и закрывается при уходе', async () => {
  const panel = await readFile(new URL('../src/SitePanel.tsx', import.meta.url), 'utf8')
  const js = ts.transpileModule(panel, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
    fileName: 'SitePanel.tsx',
  }).outputText
  let cleanup, schedule, frame, modal = false, width = 750
  const calls = []
  const el = { getBoundingClientRect: () => ({ x: 64, y: 80, width, height: 500 }) }
  const events = { addEventListener() {}, removeEventListener() {} }
  const context = {
    URL, exports: {},
    require: (name) => ({
      react: { useRef: () => ({ current: el }), useState: (x) => [x, () => {}], useEffect: (run) => { cleanup = run() } },
      'react/jsx-runtime': { jsx() {}, jsxs() {} },
      'lucide-react': {},
      './api': { api: { sitePanel: async (...args) => { calls.push(args) } }, errorText: String },
      './externalSites': { panelBounds: mod.panelBounds, newSiteId: () => 'panel1' },
      '@tauri-apps/api/event': { listen: async () => () => {} },
    })[name],
    document: { ...events, querySelector: () => modal, elementFromPoint: () => el },
    window: { ...events, devicePixelRatio: 1.5 }, innerWidth: 1200, innerHeight: 900,
    ResizeObserver: class { constructor(cb) { schedule = cb } observe() {} disconnect() {} },
    MutationObserver: class { observe() {} disconnect() {} },
    requestAnimationFrame: (fn) => { frame = fn; return 1 }, cancelAnimationFrame() {},
  }
  const { runInNewContext } = await import('node:vm')
  runInNewContext(js, context)
  const scope = { key: 'profile', session: '42' }
  const url = 'https://doc.example.ru/'
  context.exports.default({ scope, site: { name: 'Docs', url } })
  const settle = () => new Promise((resolve) => setImmediate(resolve))
  const tick = async () => { schedule(); frame(); await settle() }
  await tick()
  width = 710
  await tick()
  modal = true
  await tick()
  modal = false
  await tick()
  cleanup()
  await settle()
  assert.deepEqual(calls.map((args) => args[2]), ['open', 'resize', 'hide', 'resize', 'close'])
  assert.ok(calls.every(([s, id]) => s.session === '42' && s.key === 'profile' && id === 'panel1'))
  assert.equal(calls[0][3], url)
  assert.deepEqual(calls[1][4], [96, 120, 1065, 750])
})

test('повторное открытие выбирает существующую вкладку, закрытие выбирает соседнюю', () => {
  let tabs = { ids: [], active: null }
  for (const id of ['one', 'two', 'three', 'two']) tabs = mod.activateTab(tabs, id)
  assert.deepEqual(tabs, { ids: ['one', 'two', 'three'], active: 'two' })
  tabs = mod.closeTab(tabs, 'two')
  assert.equal(tabs.active, 'three')
  tabs = mod.closeTab(tabs, 'one')
  assert.equal(tabs.active, 'three')
  assert.deepEqual(mod.closeTab(tabs, 'three'), { ids: [], active: null })
  assert.deepEqual(mod.activateTab(tabs, null), { ids: ['three'], active: null })
})

test('избранное в начале, старый список читается без преобразования, профили изолированы', () => {
  globalThis.localStorage = new Store()
  const a = { id: 'a', url: 'https://a.example.org/', name: 'A' }
  const b = { id: 'b', url: 'https://b.example.org/', name: 'B', favorite: true }
  mod.saveExternalSites('first', [a, b])
  const loaded = mod.loadExternalSites('first')
  assert.deepEqual(mod.visibleSites(loaded, false), [b, a])
  assert.deepEqual(mod.visibleSites(loaded, true), [b])
  assert.deepEqual(mod.loadExternalSites('second'), [])
  assert.deepEqual(loaded, [a, b])
})

test('настройка и удаление адреса СЭД не затрагивают сайты и другие профили', () => {
  globalThis.localStorage = new Store()
  const url = 'https://docs.example.org/1c/'
  assert.ok(mod.saveWorkflow('first', url))
  assert.equal(mod.loadWorkflow('FIRST'), url)
  assert.deepEqual(mod.loadExternalSites('first'), [])
  assert.equal(mod.loadWorkflow('second'), '')
  assert.ok(!mod.saveWorkflow('first', 'javascript:alert(1)'))
  assert.ok(!mod.saveWorkflow('first', 'https://user:pass@example.org'))
  assert.equal(mod.loadWorkflow('first'), url)
  assert.ok(mod.saveWorkflow('first', ''))
  assert.equal(mod.loadWorkflow('first'), '')
})
