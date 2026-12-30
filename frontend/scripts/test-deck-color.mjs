// Цвет карточки Deck: нормализация цвета из API и контрастный текст.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

const source = await readFile(new URL('../src/deckUtils.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'deckUtils.ts',
}).outputText
const m = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

test('цвет карточки: Deck отдаёт RRGGBB, можно с решёткой', () => {
  assert.equal(m.normalizeDeckColor('A1B2C3'), 'a1b2c3')
  assert.equal(m.normalizeDeckColor('#ff7f0e'), 'ff7f0e')
  assert.equal(m.normalizeDeckColor(''), null)
  assert.equal(m.normalizeDeckColor('red'), null)
  assert.equal(m.normalizeDeckColor(null), null)
})

test('цвет карточки: фон и контрастный текст', () => {
  const light = m.deckCardStyle('0082c9')
  assert.equal(light.backgroundColor, '#0082c9')
  assert.equal(light.color, '#000000')
  assert.equal(light['--muted'], '#000000')
  const dark = m.deckCardStyle('003366')
  assert.equal(dark.color, '#ffffff')
  assert.equal(dark['--muted'], '#ffffff')
  assert.equal(m.deckCardStyle(null), undefined)
  assert.equal(m.deckCardStyle('not-a-color'), undefined)
})
