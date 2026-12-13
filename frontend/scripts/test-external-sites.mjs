// Внешние сайты: проверка адресов и локального списка.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

class Store {
  constructor() { this.map = new Map() }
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
