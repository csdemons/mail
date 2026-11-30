// Доверенные получатели: адрес с именем приводится к чистому, список не дублируется,
// а предупреждение о внешних адресах не появляется для доверенных.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

/** Хранилище как в окне: тест не должен трогать настоящее localStorage. */
class Store {
  constructor() { this.map = new Map() }
  getItem(key) { return this.map.has(key) ? this.map.get(key) : null }
  setItem(key, value) { this.map.set(key, String(value)) }
  removeItem(key) { this.map.delete(key) }
}
globalThis.localStorage = new Store()

async function load(file) {
  const source = await readFile(new URL(`../src/${file}`, import.meta.url), 'utf8')
  const code = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
    fileName: file,
  }).outputText
  return import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)
}

const trusted = await load('trustedRecipients.ts')
const { checkRecipients } = await load('drafting.ts')

const base = {
  ownAddress: 'me@corp.test',
  internalDomains: ['corp.test'],
  mode: 'smart',
  hasAttachments: false,
  // Пусто: домен считается новым, поэтому предупреждение должно появиться.
  knownDomains: new Set(),
}

test('адрес отделяется от имени и приводится к нижнему регистру', () => {
  assert.equal(trusted.bareAddress('Иванов Иван Иванович <Sidorov@Yandex.RU>'), 'sidorov@yandex.ru')
  assert.equal(trusted.bareAddress('  sidorov@yandex.ru '), 'sidorov@yandex.ru')
})

test('доверенные адреса добавляются без дублей, мусор игнорируется', () => {
  trusted.trustAddresses(['Иванов <sidorov@yandex.ru>', 'SIDOROV@yandex.ru', 'не адрес'])
  assert.deepEqual(trusted.loadTrusted(), ['sidorov@yandex.ru'])
  assert.equal(trusted.isTrusted('Иванов <sidorov@yandex.ru>'), true)
  assert.equal(trusted.isTrusted('petrov@yandex.ru'), false)
})

test('доверенный внешний адрес не вызывает предупреждения', () => {
  const warned = checkRecipients({ ...base, to: 'Иванов <sidorov@yandex.ru>', cc: '' })
  assert.notEqual(warned, null, 'без доверия предупреждение должно быть')
  assert.deepEqual(warned.external.map((e) => e.address), ['sidorov@yandex.ru'])

  const quiet = checkRecipients({ ...base, to: 'Иванов <sidorov@yandex.ru>', cc: '', trusted: ['sidorov@yandex.ru'] })
  assert.equal(quiet, null, 'доверенный адрес не должен спрашивать подтверждение')
})

test('недоверенный внешний адрес по-прежнему спрашивает', () => {
  const mixed = checkRecipients({
    ...base,
    to: 'Иванов <sidorov@yandex.ru>, Петров <petrov@yandex.ru>',
    cc: '',
    trusted: ['sidorov@yandex.ru'],
  })
  assert.notEqual(mixed, null)
  assert.deepEqual(mixed.external.map((e) => e.address), ['petrov@yandex.ru'])
})

test('удаление из доверенных возвращает предупреждение', () => {
  trusted.trustAddresses(['sidorov@yandex.ru'])
  assert.deepEqual(trusted.forgetAddress('Иванов <sidorov@yandex.ru>'), [])
  assert.notEqual(checkRecipients({ ...base, to: 'Иванов <sidorov@yandex.ru>', cc: '', trusted: trusted.loadTrusted() }), null)
})
