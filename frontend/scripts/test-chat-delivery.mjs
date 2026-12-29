import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { setImmediate } from 'node:timers/promises'
import test from 'node:test'
import ts from 'typescript'

async function moduleFrom(file, setup = '') {
  const src = await readFile(new URL('../src/' + file, import.meta.url), 'utf8')
  const code = ts.transpileModule(src.replace("import { api, errorText } from './api'", setup), {
    compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 },
  }).outputText
  return import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'))
}
const { ChatDelivery, canStore } = await moduleFrom('chatDelivery.ts')
const { chatHistory } = await moduleFrom('chatHistory.ts', 'const api = globalThis.__talk50 = {}; const errorText = String')
const pending = { id: 'm', token: 'a', text: 'first', phase: 'waiting' }
const list = { items: [], drafts: 0 }

test('новая учётная запись не наследует локальный текст', async () => {
  const a = new ChatDelivery('a', async () => list)
  const b = new ChatDelivery('b', async () => list)
  a.drafts.set('same', { text: 'one', mentions: [] })
  assert.equal(b.drafts.size, 0)
  assert.equal(canStore({ sensitive: true, messageExpiration: 0 }), false)
  assert.equal(canStore({ sensitive: false, messageExpiration: 5 }), false)
  assert.equal(canStore({ sensitive: false, messageExpiration: 0 }), true)
})

test('при запрете хранения очередь не вызывается', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => { calls.push(op.kind); return null })
  assert.equal(await a.submit('a', 'one', null, false), false)
  assert.deepEqual(calls, ['list'])
})

test('локальное подтверждение предшествует сети, черновик не воскресает', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => {
    calls.push(op)
    return op.kind === 'list' ? list : [pending]
  })
  a.save('a', { text: 'first', mentions: [] })
  assert.equal(await a.submit('a', 'first', 81, true), true)
  a.saveNow('a')
  await setImmediate()
  assert.deepEqual(calls.map((x) => x.kind), ['list', 'submit'])
  assert.equal(calls[1].replyTo, 81)
  assert.equal(calls[1].silent, true)
  assert.deepEqual(a.snapshot().items, [pending])
})

test('запись исходящего не отменяет сохранение следующего черновика', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => {
    calls.push(op)
    return op.kind === 'list' ? list : [pending]
  })
  a.save('a', { text: 'first', mentions: [] })
  const commit = a.submit('a', 'first', null, false)
  a.save('a', { text: 'next', mentions: [] })
  await commit
  a.saveNow('a')
  await setImmediate()
  assert.deepEqual(calls.map((x) => x.kind), ['list', 'submit', 'draft'])
  assert.equal(calls[2].draft.text, 'next')
})

test('ошибка записи сохраняет черновик, не вызывает отправку', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => {
    calls.push(op.kind)
    if (op.kind === 'submit') throw new Error('IO')
    return list
  })
  a.save('a', { text: 'first', mentions: [] })
  await assert.rejects(a.submit('a', 'first', null, false), /IO/)
  a.saveNow('a')
  await setImmediate()
  assert.equal(a.drafts.get('a').text, 'first')
  assert.deepEqual(calls, ['list', 'submit', 'draft'])
})

test('снимок не выставляет прочтение, поздний ответ не меняет другую беседу', async () => {
  let finish
  globalThis.__talk50.talkHistory = () => new Promise((resolve) => { finish = resolve })
  const events = []
  const model = { open: async () => ({ draft: { text: 'draft' }, messages: [{ id: 12 }] }) }
  let live = true
  const p = chatHistory(model, 'a', {
    live: () => live, show: (m) => events.push(m[0].id), cursor: () => events.push('read'),
    restore: (d) => events.push(d.text), ready: () => {}, warning: () => {},
  })
  await setImmediate()
  live = false
  finish({ messages: [{ id: 14 }], lastId: 14 })
  await p
  assert.deepEqual(events, ['draft', 12])
})

test('запоздавшая локальная история не вытесняет актуальный ответ', async () => {
  let load
  let poll
  let live = true
  const seen = []
  globalThis.__talk50.talkHistory = async () => ({ messages: [{ id: 20 }], lastId: 20 })
  globalThis.__talk50.talkPoll = () => new Promise((resolve) => { poll = resolve })
  const p = chatHistory({ open: () => new Promise((resolve) => { load = resolve }) }, 'a', {
    live: () => live, show: (m) => seen.push(m[0].id), cursor: () => {}, restore: () => {}, ready: () => {}, warning: () => {},
  })
  await setImmediate()
  load({ messages: [{ id: 10 }] })
  await setImmediate()
  live = false
  poll({ messages: [] })
  await p
  assert.deepEqual(seen, [20])
})

test('выход из беседы при ожидании хранилища не воскрешает отправленный текст', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => {
    calls.push(op.kind)
    return op.kind === 'list' ? list : [pending]
  })
  a.save('a', { text: 'first', mentions: [] })
  const commit = a.submit('a', 'first', null, false)
  a.saveNow('a')
  await commit
  await setImmediate()
  assert.deepEqual(calls, ['list', 'submit'])
})

test('после включения хранения в том же сеансе отправка попадает в очередь', async () => {
  let enabled = false
  const a = new ChatDelivery('a', async (op) => op.kind === 'list' ? (enabled ? list : null) : [pending])
  assert.equal(await a.submit('a', 'first', null, false), false)
  enabled = true
  assert.equal(await a.submit('a', 'second', null, false), true)
})

test('после отключения хранения не вызывается локальная отправка', async () => {
  let enabled = true
  const a = new ChatDelivery('a', async (op) => op.kind === 'list' ? (enabled ? list : null) : [pending])
  assert.equal(await a.submit('a', 'first', null, false), true)
  enabled = false
  assert.equal(await a.submit('a', 'second', null, false), false)
})

test('после прямой отправки удаляем старую подпись с диска и сохраняем новый ввод', async () => {
  const calls = []
  const a = new ChatDelivery('a', async (op) => { calls.push(op); return list })
  const original = { text: 'caption', mentions: [] }
  a.save('a', original)
  a.saveNow('a')
  await setImmediate()
  assert.equal(a.finishDraft('a', original, true), true)
  await setImmediate()
  assert.deepEqual(calls.filter((op) => op.kind === 'draft').map((op) => op.draft.text), ['caption', ''])
  a.save('a', { text: 'next', mentions: [] })
  assert.equal(a.finishDraft('a', original, true), false)
  a.saveNow('a')
  await setImmediate()
  assert.equal(calls.at(-1).draft.text, 'next')
})

const { toggleIds, forwardPlan, forwardSteps, quote } = await moduleFrom('talkSelection.ts')
const { typingLabel, updateWriters, watchPush } = await moduleFrom('talkEvents.ts')
const msgs = [1, 2, 3].map((id) => ({ id, author: 'Тест', authorId: 'u', text: 'текст ' + id, files: [] }))

test('диапазон с Shift не включает служебные и удалённые сообщения', () => {
  const withSystem = [msgs[0], { id: 4, system: true }, { id: 5, deleted: true }, ...msgs.slice(1)]
  assert.deepEqual(toggleIds([3], 1, 3, withSystem), [1, 2, 3])
  assert.deepEqual(toggleIds([1, 2], 2, null, msgs), [1])
})

test('цитата не превращает упоминания исходного сообщения в новые вызовы', () => {
  assert.equal(quote('один\nдва', 'Имя'), '> Имя:\n> один\n> два\n\n')
  assert.ok(!quote('@all', 'Имя').includes('@all'))
})

test('несколько бесед, файлы и комментарий в конце каждой серии, без путей в IPC', () => {
  const files = ['7', '8'].map((id) => ({ id, path: 'example/' + id }))
  const steps = forwardPlan('src', [msgs[0], { ...msgs[1], files, voice: true }], ['x', 'y', 'x'], 'готово')
  assert.deepEqual(steps.map((s) => s.target), ['x', 'x', 'x', 'x', 'y', 'y', 'y', 'y'])
  assert.deepEqual(steps.map((s) => s.source?.part), [0, 0, 1, undefined, 0, 0, 1, undefined])
  assert.equal(steps[7].comment, 'готово')
  assert.equal(JSON.stringify(steps).includes('example/'), false)
})

test('нет частичной серии при заведомо недоступном вложении, опросе или исчезающем сообщении', () => {
  for (const patch of [{ files: [{ id: '1', path: null }] }, { deleted: true }, { system: true }, { expires: 123 }, { poll: {} }]) {
    assert.throws(() => forwardPlan('s', [msgs[0], { ...msgs[1], ...patch }], ['t'], ''))
  }
})

test('пересылка останавливается на первом неподтверждённом POST', async () => {
  const steps = forwardPlan('s', msgs, ['a', 'b'], '')
  const started = [], done = []
  await assert.rejects(forwardSteps(steps, async (s) => {
    started.push(s.source.id)
    if (s.source.id === 2) throw Error('timeout')
  }, (n) => done.push(n), () => false))
  assert.deepEqual(started, [1, 2])
  assert.deepEqual(done, [1])
})

test('после закрытия диалога не отправляется следующий элемент', async () => {
  const steps = forwardPlan('s', msgs, ['a'], '')
  let done = 0
  await forwardSteps(steps, async () => {}, (n) => { done = n }, () => done !== 0)
  assert.equal(done, 1)
})

test('индикатор снимается по stop, выходу участника или тайм-ауту', () => {
  const a = { name: 'А', key: 'a', active: true }
  const b = { name: 'Б', key: 'b', active: true }
  const writers = updateWriters(new Map(), 10, { online: ['a','b'], events: [a,b,{ ...a, key: 'unknown' }] })
  assert.equal(writers.size, 2)
  assert.equal(typingLabel(writers), 'А, Б печатают…')
  assert.equal(typingLabel(updateWriters(writers, 100, { online: ['b'], events: [] })), 'Б печатает…')
  assert.equal(typingLabel(updateWriters(writers, 200, { online: ['a','b'], events: [{...a, active: false}] })), 'Б печатает…')
  assert.equal(typingLabel(updateWriters(writers, 12011)), '')
})

test('push пробуждает проверку один раз, после отключения раздела ответ игнорируется', async () => {
  for (const early of [false, true]) {
    let finish, wakes = 0
    const calls = []
    const stop = watchPush({ live: (id, e) => {
      calls.push(e.op)
      return e.op === 'watch' ? new Promise((ok) => { finish = ok }) : Promise.resolve('off')
    } }, () => { wakes++ })
    if (early) stop()
    finish('changed')
    await setImmediate()
    if (!early) stop()
    assert.equal(wakes, early ? 0 : 1)
    assert.deepEqual(calls, ['watch', 'stop'])
  }
})
test('После временной ошибки при старте очередь возобновляется',async(t)=>{
  t.mock.timers.enable({apis:['setTimeout','setInterval']})
  let reads=0,flushes=0
  const model=new ChatDelivery('x',async(op)=>{
    if(op.kind==='list'){if (++reads===1) throw Error('temporary');return {items:flushes?[]:[pending],drafts:0}}
    if(op.kind==='flush')flushes++
  })
  const stop=model.start()
  try {
   await setImmediate()
   for(let i=0;i<60;i++){t.mock.timers.tick(1000);await setImmediate()}
   assert.equal(flushes,1)
  } finally {stop()}
})

test('копия при ошибке не заменяет новый текст и не отправляется', () => {
  const model = new ChatDelivery('x', async () => assert.fail())
  model.drafts.set('a', {text:'новое', mentions:[]})
  model.keepFailed('a', 'старое')
  assert.equal(model.drafts.get('a').text, 'новое')
  const [copy] = model.snapshot().failed
  assert.deepEqual(copy, {token:'a',text:'старое'})
  model.dismissFailed(copy)
  assert.equal(model.snapshot().failed.length, 0)
})
