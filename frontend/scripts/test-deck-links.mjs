// Нативные зависимости Deck и legacy-разметка описания дают одинаковые связи.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

const source = await readFile(new URL('../src/deckLinks.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'deckLinks.ts',
}).outputText
const m = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)
const base = {
  stackId: 1, description: '', color: null, order: 0, duedate: null, startdate: null, done: false,
  archived: false, labels: [], assigned: [], owner: '', commentsUnread: 0, attachmentCount: 0,
  createdAt: 0, lastModified: 0, dependentCards: null,
}
const stacksWith = (a, b) => [{ id: 1, title: 'Колонка', order: 1, cards: [a, b] }]

test('dependentCards: карточка ждёт незавершённую зависимость', () => {
  const a = { ...base, id: 1, title: 'Готовлю отчёт', dependentCards: [2] }
  const b = { ...base, id: 2, title: 'Собираю данные' }
  const links = m.boardLinks(stacksWith(a, b))
  assert.deepEqual(links.links.get(a.id).after.map((x) => x.id), [2])
  assert.deepEqual(links.next.get(b.id).map((x) => x.id), [1])
  assert.deepEqual(m.blockedBy(a, links).map((x) => x.id), [2])
  b.done = true
  const doneLinks = m.boardLinks(stacksWith(a, b))
  assert.deepEqual(m.blockedBy(a, doneLinks), [])
})

test('dependentCards и старая отметка в описании не дублируются', () => {
  const a = { ...base, id: 1, title: 'A', dependentCards: [2] }
  const b = { ...base, id: 2, title: 'B' }
  a.description = m.joinLinks('', { parent: null, after: [{ id: b.id, title: b.title }] }, 'https://nextcloud')
  const links = m.boardLinks(stacksWith(a, b))
  assert.equal(links.links.get(a.id).after.length, 1)
})

test('старый сервер без dependentCards продолжает читать описание', () => {
  const a = { ...base, id: 1, title: 'A' }
  const b = { ...base, id: 2, title: 'B' }
  a.description = m.joinLinks('', { parent: null, after: [{ id: b.id, title: b.title }] }, 'https://nextcloud')
  const links = m.boardLinks(stacksWith(a, b))
  assert.deepEqual(links.links.get(a.id).after.map((x) => x.id), [2])
  assert.deepEqual(m.blockedBy(a, links).map((x) => x.id), [2])
})
