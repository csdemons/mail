import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import ts from 'typescript'

// Исходные функции без WebView. Сеть и изменение ящика заменены журналом вызовов.
function load(file, deps = {}, select = (s) => s) {
  const src = select(readFileSync(new URL('../src/' + file, import.meta.url), 'utf8'))
  const { outputText } = ts.transpileModule(src, {
    fileName: file,
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX },
  })
  const exports = {}
  new Function('require', 'exports', outputText)((name) => deps[name] ?? {}, exports)
  return exports
}

const { messageKey } = load('api.ts', {}, (s) => s.match(/export function messageKey[^]*?\n\}/)[0])
const { filterVisible } = load('mailView.ts', {}, (s) => s.match(/export function filterVisible[^]*?\n\}/)[0])
const picker = load('FolderPicker.tsx')
const labels = load('mailLabels.ts')
const outcomes = load('mailDelete.ts')
const inbox = { folder: 'INBOX', uid: 11 }
const trash = { folder: 'Trash', uid: 33 }
const other = { folder: 'INBOX', uid: 22, account: 'B', active: false }
const scope = { key: 'A', session: '1' }
const tick = () => new Promise((resolve) => setImmediate(resolve))

function setup(pool, current = scope) {
  const calls = []
  const notices = []
  const api = {
    deleteMessages: async (...args) => { calls.push(args); return args[3].permanent ? 'permanentlyDeleted' : 'movedToTrash' },
    moveMessages: async (...args) => { calls.push(args) },
    openMessageWindow: async (...args) => { calls.push(args) },
  }
  const { createActions } = load('appActions.ts', {
    './api': { api, errorText: String, messageKey },
    './FolderPicker': picker, './mailLabels': labels, './mailDelete': outcomes,
    './mailActions': { ensureArchive: async () => { calls.push('archive'); return { id: 'Archive' } } },
  })
  const result = { calls, notices, plan: null }
  const visible = filterVisible(pool, { searching: true, filter: 'Все', catFilter: null })
  result.actions = createActions({
    pool, checked: new Set(visible.map(messageKey)), scope: current,
    folders: ['INBOX', 'Trash'].map((id) => ({ id, parent: null, role: id.toLowerCase(), selectable: true, system: true })),
    setNotice: (text) => notices.push(text), setConfirmDelete: (p) => { result.plan = p },
    setRowMenu: () => calls.push('menu'), dropFromList() {},
  })
  return result
}

for (const rows of [[inbox, trash], [trash, inbox]]) {
  test('смешанные папки, первая ' + rows[0].folder + ' — нет вызовов до подтверждения', async () => {
    const s = setup(rows)
    s.actions.requestDelete(s.actions.actionTargets())
    await tick()
    assert.deepEqual(s.calls, [])
    assert.equal(s.plan.permanent, 1)
    assert.equal(s.plan.toTrash, 1)
    await s.actions.deleteNow(s.plan)
    assert.deepEqual(s.calls, rows.map((m) => [scope, m.folder, [m.uid], m === trash
      ? { permanent: true, trash: null } : { permanent: false, trash: 'Trash' }]))
  })
}

test('обычный Delete сохраняет удаление в корзину без диалога', async () => {
  const s = setup([inbox])
  s.actions.requestDelete(s.actions.actionTargets())
  await tick()
  assert.equal(s.plan, null)
  assert.deepEqual(s.calls, [[scope, 'INBOX', [11], { permanent: false, trash: 'Trash' }]])
})

test('Shift+Delete подтверждает безвозвратное удаление всей выборки', async () => {
  const s = setup([inbox, trash])
  s.actions.requestDelete(s.actions.actionTargets(), true)
  assert.deepEqual(s.calls, [])
  assert.equal(s.plan.permanent, 2)
  await s.actions.deleteNow(s.plan)
  assert.equal(s.calls.length, 2)
  assert.ok(s.calls.every((a) => a[3].permanent && a[3].trash === null))
})

test('чужие строки блокируют всю операцию до архива, меню и IPC', async () => {
  for (const pool of [[other], [inbox, other], [inbox, { ...other, uid: 11 }], [inbox, { ...other, active: true }]]) {
    const s = setup(pool)
    const items = s.actions.actionTargets()
    s.actions.requestDelete(items)
    s.actions.requestDelete(items, true)
    await s.actions.moveTo(items, 'Trash')
    await s.actions.archive(items)
    s.actions.openRowMenu({ preventDefault() {} }, pool[0])
    await tick()
    assert.equal(s.plan, null)
    assert.deepEqual(s.calls, [])
    assert.ok(s.notices.length >= 5)
  }
})

test('возврат к тому же профилю не оживляет старое подтверждение', async () => {
  const old = setup([trash])
  old.actions.requestDelete([trash])
  const next = setup([trash], { ...scope, session: '3' })
  await next.actions.deleteNow(old.plan)
  assert.deepEqual(next.calls, [])
})

test('пропавшая папка блокирует весь план', async () => {
  const s = setup([inbox, { ...trash, folder: 'Unknown' }])
  s.actions.requestDelete(s.actions.actionTargets())
  await tick()
  assert.equal(s.plan, null)
  assert.deepEqual(s.calls, [])
})

test('отдельное окно требует подтверждения Shift+Delete, из корзины и без корзины', () => {
  const { request } = load('MessageWindow.tsx', {}, (src) => {
    const start = src.indexOf('  function requestRemoval(')
    const end = src.indexOf('  async function remove(', start)
    assert.ok(start > 0 && end > start)
    return 'export function request({folder, folders, setNotice, setConfirmDelete, remove, deleteTarget, trashFor}, force) {\n' +
      src.slice(start, end) + '\nrequestRemoval(force)\n}'
  })
  for (const [folder, force, trashId, confirm] of [
    ['INBOX', false, 'Trash', false], ['INBOX', true, 'Trash', true],
    ['Trash', false, 'Trash', true], ['INBOX', false, null, true],
  ]) {
    const calls = []
    request({
      folder, folders: [{ id: folder, selectable: true }], deleteTarget: outcomes.deleteTarget,
      trashFor: () => trashId && { id: trashId }, setNotice: assert.fail,
      setConfirmDelete: (v) => calls.push(v), remove: (t) => calls.push(t),
    }, force)
    assert.deepEqual(calls, confirm ? [true] : [{ permanent: false, trash: 'Trash' }])
  }
})
