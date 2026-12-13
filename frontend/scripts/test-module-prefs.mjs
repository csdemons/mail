// Разделы: обязательные включены всегда, необязательные (задачи, чат, файлы) —
// по настройке (по умолчанию выключены); отключённые не попадают в рейл, обязательные не теряются.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

class Store {
  constructor() { this.map = new Map() }
  get length() { return this.map.size }
  key(i) { return [...this.map.keys()][i] ?? null }
  getItem(key) { return this.map.has(key) ? this.map.get(key) : null }
  setItem(key, value) { this.map.set(key, String(value)) }
  removeItem(key) { this.map.delete(key) }
}
globalThis.localStorage = new Store()

const source = await readFile(new URL('../src/modulePrefs.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'modulePrefs.ts',
}).outputText
const mod = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)
const { DEFAULT_PREFS, enabledModules, loadModulePrefs, moduleEnabled, saveModulePrefs } = mod

test('у существующих пользователей разделы остаются включёнными', () => {
  globalThis.localStorage = new Store()
  globalThis.localStorage.setItem('atom.theme.current', 'user@example.test')
  assert.deepEqual(loadModulePrefs(), { deck: true, chat: true, files: true, external: false })
  // выбор зафиксирован: повторная загрузка уже не зависит от признаков старой установки.
  globalThis.localStorage = new Store()
  globalThis.localStorage.setItem('rrcki-mail.modules', JSON.stringify({ deck: true, chat: true, files: true, external: false }))
  assert.deepEqual(loadModulePrefs(), { deck: true, chat: true, files: true, external: false })
})

test('по умолчанию включены только обязательные разделы', () => {
  globalThis.localStorage = new Store()
  assert.deepEqual(loadModulePrefs(), DEFAULT_PREFS)
  assert.deepEqual(enabledModules(DEFAULT_PREFS), ['mail', 'calendar', 'contacts', 'counterparty'])
})

test('отключённые необязательные исчезают из рейла, обязательные остаются', () => {
  const prefs = { deck: false, chat: false, files: true, external: false }
  assert.deepEqual(enabledModules(prefs), ['mail', 'calendar', 'contacts', 'counterparty', 'files'])
})

test('обязательные нельзя отключить', () => {
  const prefs = { deck: false, chat: false, files: false, external: false }
  for (const name of ['mail', 'calendar', 'contacts', 'counterparty']) {
    assert.equal(moduleEnabled(name, prefs), true, name)
  }
  assert.equal(moduleEnabled('chat', prefs), false)
})

test('настройка сохраняется и читается', () => {
  globalThis.localStorage = new Store()
  saveModulePrefs({ deck: true, chat: false, files: false, external: false })
  assert.deepEqual(loadModulePrefs(), { deck: true, chat: false, files: false, external: false })
})

test('битые данные и лишние ключи не ломают настройки', () => {
  globalThis.localStorage = new Store()
  globalThis.localStorage.setItem('rrcki-mail.modules', '{не json')
  assert.deepEqual(loadModulePrefs(), DEFAULT_PREFS)

  globalThis.localStorage.setItem('rrcki-mail.modules', JSON.stringify({ chat: false, лишний: 1 }))
  assert.deepEqual(loadModulePrefs(), { deck: false, chat: false, files: false, external: false })
})
