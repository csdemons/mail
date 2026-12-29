// Регрессионные проверки цикла фоновой проверки: одна проверка одновременно, один владелец
// таймера и не больше одного отложенного повтора. Как и test-talk-read.mjs, обходится
// компилятором TypeScript проекта и раннером Node — браузер, сервер и лишние пакеты не нужны.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { setImmediate } from 'node:timers/promises'
import test from 'node:test'
import ts from 'typescript'

const flush = () => setImmediate()

function deferred() {
  let resolvePromise
  const request = {
    settled: false,
    promise: new Promise((resolve) => { resolvePromise = resolve }),
    resolve(value) { assert.equal(request.settled, false); request.settled = true; resolvePromise(value) },
  }
  return request
}

function fakeClock() {
  let now = 1_000_000
  let nextTimer = 0
  const timers = new Map()
  return {
    get now() { return now },
    get pending() { return timers.size },
    setTimeout(callback, ms = 0) {
      const id = ++nextTimer
      timers.set(id, { at: now + ms, run: callback })
      return id
    },
    clearTimeout(id) { timers.delete(id) },
    async advance(ms) {
      const until = now + ms
      for (let n = 0; n < 1000; n++) {
        const entry = [...timers].filter(([, t]) => t.at <= until).sort((a, b) => a[1].at - b[1].at)[0]
        if (!entry) { now = until; await flush(); return }
        const [id, timer] = entry
        now = timer.at
        timers.delete(id)
        timer.run()
        await flush()
      }
      assert.fail('цикл таймеров не успокоился')
    },
  }
}

const source = await readFile(new URL('../src/pollLoop.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'pollLoop.ts',
}).outputText
const { createPollLoop, DEFAULT_POLL_DELAY_MS, WAKE_BURST_MS } =
  await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

/** Цикл с управляемыми запросами: каждая проверка ждёт, пока тест не ответит. */
function harness(t, delay = 30_000) {
  const clock = fakeClock()
  const requests = []
  const loop = createPollLoop(() => {
    const request = deferred()
    requests.push(request)
    return request.promise
  }, clock, () => clock.now)
  t.after(() => loop.stop())
  const respond = async () => {
    const request = requests.find((r) => !r.settled)
    assert.ok(request, 'ожидался запрос проверки')
    request.resolve(delay)
    await flush()
  }
  return { clock, requests, loop, respond }
}

test('возврат фокуса во время запроса не создаёт второй цикл опроса', async (t) => {
  const h = harness(t)
  h.loop.wake()
  await flush()
  assert.equal(h.requests.length, 1, 'первая проверка началась')
  assert.equal(h.clock.pending, 0, 'пока запрос идёт, таймер не нужен')

  // Запрос всё ещё ждёт сеть, окно вернулось в фокус (focus + visibilitychange).
  await h.clock.advance(WAKE_BURST_MS + 100)
  h.loop.wake()
  h.loop.wake()
  assert.equal(h.requests.length, 1, 'второй запрос не идёт одновременно с первым')

  await h.respond()
  assert.equal(h.requests.length, 2, 'после завершения — ровно один повтор')
  assert.equal(h.clock.pending, 0, 'оба события фокуса дали один повтор, а не таймер')

  await h.respond()
  assert.equal(h.clock.pending, 1, 'дальше работает ровно один таймер')

  // Каждый интервал — ровно одна проверка: цикл не размножается.
  await h.clock.advance(30_000)
  assert.equal(h.requests.length, 3)
  await h.respond()
  await h.clock.advance(30_000)
  assert.equal(h.requests.length, 4)
  await h.respond()
  assert.equal(h.clock.pending, 1)
})

test('focus и visibilitychange одной парой дают один запрос', async (t) => {
  const h = harness(t)
  h.loop.wake()
  h.loop.wake()
  await flush()
  assert.equal(h.requests.length, 1, 'оба события объединены')
})

test('проверка, начатая давно, всё равно повторяется после завершения', async (t) => {
  const h = harness(t)
  h.loop.wake()
  await flush()
  await h.clock.advance(5_000)
  h.loop.wake()
  h.loop.wake()
  await h.respond()
  assert.equal(h.requests.length, 2, 'устаревший запрос вызвал один повтор')
  await h.respond()
  assert.equal(h.clock.pending, 1, 'и снова один таймер')
})

test('остановка цикла не оставляет работающих таймеров', async (t) => {
  const h = harness(t)
  h.loop.wake()
  await flush()
  h.loop.stop()
  assert.equal(h.clock.pending, 0, 'таймер снят')
  await h.respond()
  await h.clock.advance(120_000)
  assert.equal(h.requests.length, 1, 'после остановки проверок больше нет')
})

test('ошибка проверки не останавливает цикл', async (t) => {
  const clock = fakeClock()
  let calls = 0
  const loop = createPollLoop(async () => {
    calls++
    if (calls === 1) throw new Error('сеть недоступна')
    return 30_000
  }, clock, () => clock.now)
  t.after(() => loop.stop())

  loop.wake()
  await flush()
  assert.equal(calls, 1)
  assert.equal(clock.pending, 1, 'после ошибки таймер всё равно запланирован')
  await clock.advance(DEFAULT_POLL_DELAY_MS)
  assert.equal(calls, 2)
})

test('нулевая пауза заменяется обычной, иначе проверки шли бы подряд', async (t) => {
  const clock = fakeClock()
  let calls = 0
  const loop = createPollLoop(async () => { calls++; return 0 }, clock, () => clock.now)
  t.after(() => loop.stop())

  loop.wake()
  await flush()
  assert.equal(calls, 1)
  await clock.advance(1)
  assert.equal(calls, 1, 'нулевая пауза не запускает проверку сразу же')
  await clock.advance(DEFAULT_POLL_DELAY_MS)
  assert.equal(calls, 2)
})

test('события notify_push во время проверки дают один повтор даже в первую секунду', async (t) => {
  const h = harness(t)
  h.loop.wake()
  h.loop.wake(true)
  h.loop.wake(true)
  assert.equal(h.requests.length, 1)
  await h.respond()
  assert.equal(h.requests.length, 2)
  await h.respond()
  assert.equal(h.clock.pending, 1)
})

// Реальный хук активного ящика, управляемое время и задержки команд Tauri.
const hookSource = await readFile(new URL('../src/useNewMailPolling.ts', import.meta.url), 'utf8')
const hookJs = ts.transpileModule(hookSource, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS },
  fileName: 'useNewMailPolling.ts',
}).outputText
const { runInNewContext } = await import('node:vm')

function mailHook(t, { poll, list, folders = [], exchange = false, shared = true }) {
  const clock = fakeClock()
  const calls = [], notices = [], loads = [], trees = []
  const refs = []
  let hook = 0
  let stop
  const context = {
    exports: {}, setTimeout: clock.setTimeout, clearTimeout: clock.clearTimeout,
    performance: { now: () => clock.now },
    require: (id) => ({
      react: {
        useRef: (current) => refs[hook++] ??= { current },
        useEffect: (run, deps) => {
          if (Array.isArray(deps[0])) run()
          else if (!stop) stop = run()
        },
      },
      './api': { api: {
        pollNewMail: async (...args) => { calls.push([clock.now, ...args]); return poll(...args) },
        listFolders: async () => { calls.push([clock.now, 'LIST']); return list() },
      } },
      './notifications': { appInFront: () => true },
      './FolderPicker': { sharedMailboxOf: (_, f) => f.id.startsWith('shared/') ? 'shared' : null },
      './mailLabels': { senderLabel: () => 'Sender' },
    })[id],
  }
  runInNewContext(hookJs, context)
  const opts = {
    exchange, folderIdRef: { current: 'INBOX' }, pollSecs: { current: 60 },
    prefsRef: { current: { mail: true, shared } }, setNotice: (s) => notices.push(s),
    setFolders: (v) => trees.push(v), loadFirstPage: async (id) => loads.push(id),
  }
  const render = (all) => { hook = 0; context.exports.useNewMailPolling({ ...opts, folders: all }) }
  render(folders)
  t.after(() => stop())
  return { calls, trees, notices, loads, stop, clock, render }
}

const primary = { id: 'INBOX', role: 'inbox', selectable: true, unseen: 0 }
const empty = { items: [], lastUid: 0, uidValidity: null }
const one = { items: [{ uid: 1 }], lastUid: 1, uidValidity: null }

test('запоздавшее дерево сразу инициализирует подключённый ящик без повторного LIST', async (t) => {
  const h = mailHook(t, { list: () => [], poll: () => empty })
  await h.clock.advance(9000)
  h.render([primary, { ...primary, id: 'shared/team/INBOX' }])
  await flush()
  h.render([primary])
  assert.deepEqual(h.calls, [[1003000, 'INBOX', 0, 0, null], [1009000, 'shared/team/INBOX', 0, 0, null]])
})

test('пустой INBOX получает первое письмо во время длинного обхода, без второго LIST', async (t) => {
  const slow = deferred()
  let n = 0
  const h = mailHook(t, { list: () => slow.promise, poll: () => ++n === 3 ? one : empty })
  await h.clock.advance(123000)
  assert.deepEqual(h.calls, [
    [1003000, 'INBOX', 0, 0, null],
    [1063000, 'INBOX', 0, 5, null], [1063000, 'LIST'],
    [1123000, 'INBOX', 0, 5, null],
  ])
  assert.equal(h.notices.length, 1)
  assert.deepEqual(h.loads, ['INBOX'])
  h.stop()
  slow.resolve([primary])
  await flush()
  assert.equal(h.trees.length, 0)
  assert.equal(h.clock.pending, 0)
})

test('15 секунд ответа не растягивают период до 75 секунд, ошибка не сбрасывает UID', async (t) => {
  const slow = deferred()
  let n = 0
  const h = mailHook(t, {
    list: () => [primary],
    poll: () => {
      if (++n === 1) return slow.promise
      if (n === 2) throw Error('offline')
      return { items: [{ uid: 10 }], lastUid: 10, uidValidity: null }
    },
  })
  await h.clock.advance(18000)
  slow.resolve({ items: [], lastUid: 9, uidValidity: null })
  await flush()
  await h.clock.advance(105000)
  assert.deepEqual(h.calls.filter(c => c[1] === 'INBOX'), [
    [1003000, 'INBOX', 0, 0, null], [1063000, 'INBOX', 9, 5, null], [1123000, 'INBOX', 9, 5, null],
  ])
  assert.equal(h.notices.length, 1)
})

test('смена UIDVALIDITY сбрасывает курсор и не теряет новые письма', async (t) => {
  let n = 0
  const h = mailHook(t, {
    folders: [primary], list: () => [primary],
    poll: () => {
      if (++n === 1) return { items: [], lastUid: 12, uidValidity: 7 }
      if (n === 2) return { items: [{ uid: 3 }], lastUid: 4, uidValidity: 8 }
      return { items: [], lastUid: 4, uidValidity: 8 }
    },
  })
  await h.clock.advance(123000)
  assert.deepEqual(h.calls.filter(c => c[1] === 'INBOX'), [
    [1003000, 'INBOX', 0, 0, null],
    [1063000, 'INBOX', 12, 5, 7],
    [1123000, 'INBOX', 4, 5, 8],
  ])
  assert.equal(h.notices.length, 1)
  assert.deepEqual(h.loads, ['INBOX'])
})

test('подключённые ящики учитывают настройку, рост папки правил по-прежнему проверяется', async (t) => {
  const team = { ...primary, id: 'shared/team/INBOX' }
  const rule = { ...primary, id: 'Rules', role: 'other' }
  for (const shared of [false, true]) {
    const h = mailHook(t, {
      folders: [primary, team, rule], shared,
      list: () => [primary, team, { ...rule, unseen: 1 }],
      poll: (id, _, limit) => id !== 'INBOX' && limit ? one : empty,
    })
    await h.clock.advance(63000)
    assert.equal(h.calls.filter(c => c[1] === team.id).length, shared ? 2 : 0)
    assert.equal(h.calls.filter(c => c[1] === rule.id).length, 1)
    assert.equal(h.notices.length, shared ? 2 : 1)
    assert.equal(h.loads.length, 0)
  }
})

test('Exchange получает фактическое имя из списка без дополнительного запроса INBOX', async (t) => {
  const h = mailHook(t, { exchange: true, list: () => [{ ...primary, id: 'EWS-Inbox' }], poll: () => empty })
  await h.clock.advance(3000)
  assert.deepEqual(h.calls, [[1003000, 'LIST'], [1003000, 'EWS-Inbox', 0, 0, null]])
})

test('папка правил получает письмо при прежнем UNSEEN и общем количестве',async(t)=>{
  const rule = {...primary,id:'Rules',role:'other',unseen:2,total:10,uidValidity:8,uidNext:25}
  const h=mailHook(t,{folders:[primary,rule],list:()=>[primary,{...rule,uidNext:26}],
    poll:(id)=>id==='Rules'?{items:[{uid:25}],lastUid:25,uidValidity:8}:empty})
  await h.clock.advance(123000)
  assert.deepEqual(h.calls.filter(c=>c[1]==='Rules'),[[1063000,'Rules',24,5,8]])
  assert.equal(h.notices.length,1)
})
