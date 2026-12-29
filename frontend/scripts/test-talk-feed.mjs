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

const pagingSource = await readFile(new URL('../src/talkPaging.ts', import.meta.url), 'utf8')
const pagingCode = ts.transpileModule(pagingSource, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'talkPaging.ts',
}).outputText
const { addOlder, collectOlder, TalkPaging } =
  await import(`data:text/javascript;base64,${Buffer.from(pagingCode).toString('base64')}`)

for (const target of [null, 10]) {
  test(`запоздавшая история отменяется при смене беседы, цель ${target ?? 'одна страница'}`, async () => {
    const paging = new TalkPaging()
    let finish, calls = 0
    const result = collectOlder(60, target, paging.begin(), () => {
      calls++
      return new Promise((resolve) => { finish = resolve })
    })
    paging.cancel()
    assert.equal(paging.begin()(), false)
    paging.activate()
    assert.equal(paging.begin()(), true)
    finish({ messages: [{ id: 50 }], more: true })
    assert.equal(await result, null)
    assert.equal(calls, 1)
  })
}

test('более поздний переход в той же беседе отменяет прежний', () => {
  const paging = new TalkPaging()
  const first = paging.begin()
  const last = paging.begin()
  assert.equal(first(), false)
  assert.equal(last(), true)
})

test('переход сохраняет новое сообщение и правку, пришедшие во время запроса', async () => {
  const calls = []
  const page = await collectOlder(60, 40, () => true, async (id) => {
    calls.push(id)
    return { messages: [{ id: id - 10 }, { id, text: 'прежде' }], more: true }
  })
  assert.deepEqual(calls, [60, 50])
  const latest = [{ id: 60, text: 'после правки' }, { id: 61, text: 'новое' }]
  assert.deepEqual(addOlder(latest, page.rows), [{ id: 40 }, { id: 50 }, ...latest])
})

test('страница без продвижения не вызывает повторных запросов', async () => {
  let calls = 0
  const page = await collectOlder(60, 10, () => true, async () => {
    calls++
    return { messages: [{ id: 60 }], more: true }
  })
  assert.deepEqual(page, { rows: [], more: false })
  assert.equal(calls, 1)
})

test('окно на 10 000 сообщений учитывает разные высоты и обе границы', () => {
  const offsets = [0]
  for (let i = 0; i < 10000; i++) offsets.push(offsets[i] + (i % 3 ? 40 : 200))
  for (const i of [0, 5, 200, 5000, 9999]) {
    const [a,b] = m.windowRange(offsets, offsets[i], 750)
    assert.ok(a <= i && i < b)
    assert.ok(b - a < 100 && a >= 0 && b <= 10000)
  }
  assert.deepEqual(m.windowRange([0], 0, 700), [0,0])
})
