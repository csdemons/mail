// Пять дополнительных проверок фронтенд-логики без браузера:
// доверенные адреса, предупреждение о внешних получателях, обязательные разделы,
// счётчики рейла и границы персонализации. Запускается тем же шагом CI, что и
// остальные наборы (`npm --prefix frontend test`).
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

async function load(file) {
  const source = await readFile(new URL(`../src/${file}`, import.meta.url), 'utf8')
  const code = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
    fileName: file,
  }).outputText
  return import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)
}

const trustedMod = await load('trustedRecipients.ts')
const drafting = await load('drafting.ts')
const prefsMod = await load('modulePrefs.ts')
const badges = await load('railBadges.ts')
const themeMod = await load('personalTheme.ts')
const newYearMod = await load('newYear.ts')
const attachmentPolicy = await load('attachmentPolicy.ts')

test('адрес с именем приводится к чистому и в нижнем регистре; доверие без учёта регистра', () => {
  assert.equal(trustedMod.bareAddress('Иванов Иван <IVAN@Corp.RU>'), 'ivan@corp.ru')
  assert.equal(trustedMod.bareAddress('  sidorov@yandex.ru '), 'sidorov@yandex.ru')
  assert.equal(trustedMod.isTrusted('CLIENT@External.RU', ['client@external.ru']), true)
  assert.equal(trustedMod.isTrusted('other@external.ru', ['client@external.ru']), false)
})

test('предупреждение о внешнем адресе снимается доверием, но не для чужих', () => {
  const base = {
    to: 'client@external.ru', cc: '', ownAddress: 'me@corp.ru',
    internalDomains: ['corp.ru'], mode: 'smart', hasAttachments: false, knownDomains: new Set(['corp.ru']),
  }
  assert.equal(drafting.checkRecipients({ ...base, to: 'me@corp.ru' }), null, 'свой домен — без предупреждения')
  const ext = drafting.checkRecipients({ ...base, to: 'client@external.ru' })
  assert.equal(ext.external.length, 1)
  assert.equal(drafting.checkRecipients({ ...base, trusted: ['CLIENT@external.ru'] }), null)
  assert.equal(drafting.checkRecipients({ ...base, mode: 'off' }), null, 'режим «выключено» не предупреждает')
})

test('скрытая копия участвует в проверке внешних получателей', () => {
  const check = drafting.checkRecipients({
    to: 'me@corp.ru', cc: '', bcc: 'client@external.ru', ownAddress: 'me@corp.ru', internalDomains: ['corp.ru'],
    mode: 'smart', hasAttachments: false, knownDomains: new Set(['corp.ru']),
  })
  assert.equal(check?.external[0]?.address, 'client@external.ru')
})

test('старые форматы Office и их шаблоны отмечены как потенциально содержащие макросы', () => {
  for (const name of ['письмо.doc', 'шаблон.DOT', 'старый.xls', 'old.XLT', 'слайды.ppt', 'показ.pps', 'шаблон.pot', 'шаблон.dotm', 'шаблон.xltm', 'шаблон.potm', 'слайды.ppsm', 'надстройка.xla', 'надстройка.xlam', 'надстройка.ppam']) {
    assert.equal(attachmentPolicy.hasMacros(name), true, name)
  }
  for (const name of ['отчёт.docx', 'книга.xlsx', 'презентация.pptx', 'шаблон.dotx', 'шаблон.xltx', 'слайды.ppsx', 'xlsm', 'a.xlsm.pdf']) {
    assert.equal(attachmentPolicy.hasMacros(name), false, name)
  }
  assert.equal(attachmentPolicy.canOpenLocally('письмо.doc'), true)
  assert.equal(attachmentPolicy.canOpenLocally('шаблон.dot'), true)
  assert.equal(attachmentPolicy.canOpenLocally('шаблон.pot'), false)
})

test('обязательные разделы нельзя выключить, необязательные уважаются', () => {
  globalThis.localStorage = new Store()
  globalThis.localStorage.setItem('rrcki-mail.modules', JSON.stringify({ chat: false, files: false, deck: false, mail: false, junk: true }))
  globalThis.localStorage.setItem('atom.theme.current', 'existing')
  const prefs = prefsMod.loadModulePrefs('existing')
  assert.deepEqual(prefs, { deck: false, chat: false, files: false, external: false, workflow: false }, 'чужие ключи не просачиваются')
  assert.equal(prefsMod.moduleEnabled('mail', prefs), true)
  assert.equal(prefsMod.moduleEnabled('calendar', prefs), true)
  assert.equal(prefsMod.moduleEnabled('chat', prefs), false)
  assert.deepEqual(prefsMod.enabledModules(prefs).filter((m) => ['deck', 'chat', 'files', 'external', 'workflow'].includes(m)), [])
})

test('счётчики рейла: почта и чат раздельные, мусор превращается в ноль', () => {
  const counts = { mail: 7, chat: 3 }
  assert.equal(badges.railBadge('mail', counts), 7)
  assert.equal(badges.railBadge('chat', counts), 3)
  assert.equal(badges.railBadge('deck', counts), 0)
  assert.equal(badges.railBadge('mail', { mail: -5, chat: 2 }), 0)
  assert.equal(badges.railBadge('mail', { mail: Number.NaN, chat: 2 }), 0)
})

test('персонализация: угол градиента ограничен, испорченная картинка отбрасывается', () => {
  const base = {
    id: 'x', name: 'Своя', mode: 'light',
    colors: { accent: '#3478f6', background: '#f5f7fb', sidebar: '#ffffff', surface: '#ffffff', text: '#1c2633' },
    effects: { panelOpacity: 100, blur: 0, saturation: 100, borderRadius: 10 },
  }
  const grad = themeMod.normalizeTheme({ ...base, wallpaper: { kind: 'gradient', from: '#111111', to: '#222222', angle: 999 } })
  assert.equal(grad.wallpaper.angle, 360)
  const bad = themeMod.normalizeTheme({ ...base, wallpaper: { kind: 'image', img: 'https://evil.example/x.png' } })
  assert.equal(bad.wallpaper.kind, 'none', 'внешние URL в фон не попадают')
  const solid = themeMod.normalizeTheme({ ...base, wallpaper: { kind: 'solid', color: '#ABCDEF' } })
  assert.equal(themeMod.wallpaperCss(solid.wallpaper), '#abcdef')
})

test('новогодний орнамент включается только в праздничный сезон', () => {
  assert.equal(newYearMod.isNewYearSeason(new Date(2026, 10, 30)), false, 'ноябрь — рано')
  assert.equal(newYearMod.isNewYearSeason(new Date(2026, 11, 1)), true, 'декабрь — пора')
  assert.equal(newYearMod.isNewYearSeason(new Date(2027, 0, 1)), true, 'первое января')
  assert.equal(newYearMod.isNewYearSeason(new Date(2027, 0, 15)), true, 'до середины января')
  assert.equal(newYearMod.isNewYearSeason(new Date(2027, 0, 16)), false, 'после праздников исчезает')
  assert.equal(newYearMod.isNewYearSeason(new Date(2027, 1, 1)), false, 'февраль — нет')
})

test('рамка во всех окнах учитывает настройку и местную границу сезона', () => {
  const { showWinterFrame } = newYearMod
  const last = new Date(2027, 0, 15, 23, 59, 59)
  const after = new Date(2027, 0, 16, 0, 0, 0)
  assert.equal(showWinterFrame('off', last), false)
  assert.equal(showWinterFrame('always', after), true)
  assert.equal(showWinterFrame('auto', last), true)
  assert.equal(showWinterFrame('auto', after), false)
})
