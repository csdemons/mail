// Лента чата: даты, группировка и граница непрочитанного.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

const source = await readFile(new URL('../src/talkFeed.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'talkFeed.ts',
}).outputText
const m = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

const now = new Date(2026, 11, 6, 15, 0, 0).getTime()
const at = (d, h = 12) => Math.floor(new Date(2026, 11, d, h, 0, 0).getTime() / 1000)
const msg = (over = {}) => ({ id: 1, author: 'Иван', authorId: 'ivan', timestamp: at(6), own: false, system: false, deleted: false, text: 'привет', ...over })

test('даты: один день — один разделитель, подписи «Сегодня/Вчера»', () => {
  assert.equal(m.dayKey(at(6, 9)), m.dayKey(at(6, 23)))
  assert.notEqual(m.dayKey(at(5)), m.dayKey(at(6)))
  assert.equal(m.dayLabel(at(6, 9), now), 'Сегодня')
  assert.equal(m.dayLabel(at(5), now), 'Вчера')
  const older = m.dayLabel(at(1), now)
  assert.match(older, /декабря/, older)
})

test('группировка: тот же автор в пределах пяти минут', () => {
  const a = msg({ id: 1, timestamp: at(6, 10) })
  const b = msg({ id: 2, timestamp: at(6, 10) + 60 })
  const late = msg({ id: 3, timestamp: at(6, 10) + 600 })
  assert.equal(m.shouldGroup(a, b), true)
  assert.equal(m.shouldGroup(a, late), false)
  assert.equal(m.shouldGroup(a, msg({ id: 4, author: 'Пётр', authorId: 'petr', timestamp: at(6, 10) + 30 })), false)
  assert.equal(m.shouldGroup(a, msg({ id: 5, system: true, timestamp: at(6, 10) + 30 })), false)
  assert.equal(m.shouldGroup(a, msg({ id: 6, deleted: true, timestamp: at(6, 10) + 30 })), false)
})

test('граница непрочитанного: первое входящее после отметки, свои и системные не считаются', () => {
  const list = [
    msg({ id: 1, own: true }),
    msg({ id: 2, system: true }),
    msg({ id: 3 }),
    msg({ id: 4 }),
  ]
  assert.equal(m.unreadAnchorOf(list, 1), 3)
  assert.equal(m.unreadAnchorOf(list, 3), 4)
  assert.equal(m.unreadAnchorOf(list, 4), null)
  assert.equal(m.unreadAnchorOf(list, 0), null, 'без отметки не показываем «новые»')
  assert.equal(m.unreadAnchorOf(list, 2), 3, 'системные сообщения пропускаются')
})
