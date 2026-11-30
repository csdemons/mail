// Счётчик раздела в рейле: почта показывает непрочитанные «Входящие» всех учётных записей
// (как и значок в трее), чат — непрочитанные беседы; у остальных разделов счётчика нет.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

const source = await readFile(new URL('../src/railBadges.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'railBadges.ts',
}).outputText
const { railBadge } = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

test('почта и чат показывают свои счётчики', () => {
  assert.equal(railBadge('mail', { mail: 5, chat: 2 }), 5)
  assert.equal(railBadge('chat', { mail: 5, chat: 2 }), 2)
})

test('у остальных разделов счётчика нет', () => {
  for (const module of ['calendar', 'contacts', 'counterparty', 'deck', 'files']) {
    assert.equal(railBadge(module, { mail: 7, chat: 3 }), 0, module)
  }
})

test('ноль, отрицательные и мусор не рисуют значок', () => {
  assert.equal(railBadge('mail', { mail: 0, chat: 0 }), 0)
  assert.equal(railBadge('mail', { mail: -3, chat: 0 }), 0)
  assert.equal(railBadge('chat', { mail: 0, chat: Number.NaN }), 0)
  assert.equal(railBadge('mail', { mail: 4.9, chat: 0 }), 4)
})
