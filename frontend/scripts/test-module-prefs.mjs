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

const required = ['mail', 'calendar', 'contacts', 'counterparty']
const fresh = { deck: false, chat: false, files: false, workflow: false, external: false }

test('у нового профиля выключены все дополнительные разделы, даже при наличии темы и чужих данных', () => {
  globalThis.localStorage = new Store()
  localStorage.setItem('atom.theme.current', 'someone')
  localStorage.setItem('atom.appearance', '{}')
  localStorage.setItem('rrcki-mail.modules', JSON.stringify({ chat: true, files: true }))
  assert.deepEqual(DEFAULT_PREFS, fresh)
  assert.deepEqual(loadModulePrefs('new'), fresh)
  assert.deepEqual(enabledModules(loadModulePrefs('new')), required)
  for (const name of required) assert.ok(moduleEnabled(name, fresh))
})

test('настройки 0.50.2 переносятся однократно для прежних профилей без включения документооборота', () => {
  globalThis.localStorage = new Store()
  localStorage.setItem('atom.theme.current', 'A')
  localStorage.setItem('rrcki-mail.modules', JSON.stringify({ chat: true, files: false, external: true, workflow: true }))
  const expected = { ...fresh, chat: true, external: true }
  assert.deepEqual(loadModulePrefs('a'), expected)
  mod.migrateOtherModules([{ key: 'a', active: true }, { key: 'b', active: false }])
  assert.deepEqual(loadModulePrefs('b'), expected)
  localStorage.setItem('atom.theme.current', 'c')
  mod.migrateOtherModules([{ key: 'a', active: true }, { key: 'c', active: false }])
  assert.deepEqual(loadModulePrefs('c'), fresh)
})

test('документооборот работает независимо от сайтов и Nextcloud', () => {
  globalThis.localStorage = new Store()
  saveModulePrefs('user', { ...fresh, workflow: true })
  assert.deepEqual(enabledModules(loadModulePrefs('USER')), [...required, 'workflow'])
  assert.deepEqual(loadModulePrefs('other'), fresh)
  assert.ok(!moduleEnabled('external', loadModulePrefs('user')))
  saveModulePrefs('user', { ...fresh, external: true })
  assert.deepEqual(enabledModules(loadModulePrefs('user')), [...required, 'external'])
})

test('неизвестные и повреждённые значения не включают разделы', () => {
  globalThis.localStorage = new Store()
  localStorage.setItem('rrcki-mail.modules.v2.u', '{не json')
  assert.deepEqual(loadModulePrefs('u'), fresh)
  localStorage.setItem('rrcki-mail.modules.v2.u', JSON.stringify({ chat: 'false', workflow: 1, unknown: true }))
  assert.deepEqual(loadModulePrefs('u'), fresh)
})

test('тема и ключи оформления сами по себе не включают фоновые запросы', () => {
  globalThis.localStorage = new Store()
  localStorage.setItem('atom.theme.current', 'first')
  localStorage.setItem('rrcki-mail.threads', '1')
  assert.deepEqual(loadModulePrefs('first'), fresh)
})
