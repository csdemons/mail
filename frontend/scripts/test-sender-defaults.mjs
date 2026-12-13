// Отправитель по умолчанию: новое письмо, ответ и пересылка из общего ящика.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

function moduleUrl(code) {
  return `data:text/javascript;base64,${Buffer.from(code).toString('base64')}`
}

async function load(file, dependencies = {}) {
  let source = await readFile(new URL(`../src/${file}`, import.meta.url), 'utf8')
  for (const [specifier, code] of Object.entries(dependencies)) {
    source = source.replace(`from '${specifier}'`, `from '${moduleUrl(code)}'`)
  }
  const code = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
    fileName: file,
  }).outputText
  return import(moduleUrl(code))
}

const apiMock = `export const api = {
  openComposeWindow: (payload) => { globalThis.__composePayload = JSON.parse(payload); return Promise.resolve() },
  getMessage: () => Promise.resolve(null),
}; export const errorText = String; export const messageKey = String`
const folderMock = `export const trashFor = () => null`
const mailActionsMock = `export const buildDraft = (mode) => ({ mode, to: '', cc: '', subject: '', body: '', inReplyTo: null, references: null })
export const forwardDraft = async () => ({ draft: { mode: 'forward', to: '', cc: '', subject: '', body: '', inReplyTo: null, references: null }, error: null })
export const ensureArchive = null; export const withSignature = (body) => body`
const mailLabelsMock = `export const byFolder = null; export const folderLabel = null`

const { createActions } = await load('appActions.ts', {
  './api': apiMock,
  './FolderPicker': folderMock,
  './mailActions': mailActionsMock,
  './mailLabels': mailLabelsMock,
  './mailDelete': 'export const deleteNotice = {}; export const deleteTarget = null',
})

function deps(overrides = {}) {
  const drafts = []
  return {
    drafts,
    actions: createActions({
      setNotice: () => undefined,
      folders: [],
      loadFolders: async () => undefined,
      setConfirmDelete: () => undefined,
      setRowMenu: () => undefined,
      checked: new Set(),
      pool: [],
      selected: undefined,
      setChecked: () => undefined,
      dropFromList: () => undefined,
      detail: null,
      windowOpened: { current: false },
      profile: { displayName: 'Я' },
      myAddress: 'me@example.test',
      defaultSender: (folder) => (folder === 'shared/team@example.test/INBOX' ? 'team@example.test' : folder ? null : 'new@example.test'),
      sigs: null,
      signature: '',
      replySignature: '',
      startDraft: (draft) => drafts.push(draft),
      meFor: () => 'me@example.test',
      inlineCompose: false,
      ...overrides,
    }),
  }
}

test('новое письмо получает отправителя по умолчанию', () => {
  globalThis.__composePayload = undefined
  const { actions } = deps()
  actions.openComposer('new')
  assert.equal(globalThis.__composePayload.draft.from, 'new@example.test')
  assert.equal(globalThis.__composePayload.from, 'Я <me@example.test>')
})

test('явно выбранный отправитель не перетирается', () => {
  globalThis.__composePayload = undefined
  const { actions } = deps()
  actions.composeInWindow({ ...actions.newDraft(''), from: 'own@example.test' })
  assert.equal(globalThis.__composePayload.draft.from, 'own@example.test')
})

test('ответ из папки общего ящика уходит от его адреса', () => {
  const detail = { folder: 'shared/team@example.test/INBOX', fromAddress: 'client@example.test', fromName: 'Клиент', to: [], cc: [], subject: 'Тема', date: new Date().toISOString(), bodyText: 'текст' }
  const { actions, drafts } = deps({ detail })
  actions.openComposer('reply')
  assert.equal(drafts.at(-1).from, 'team@example.test')
})

test('пересылка из папки общего ящика уходит от его адреса', async () => {
  const detail = { folder: 'shared/team@example.test/INBOX', fromAddress: 'client@example.test', fromName: 'Клиент', to: [], cc: [], subject: 'Тема', date: new Date().toISOString(), bodyText: 'текст' }
  const { actions, drafts } = deps({ detail })
  actions.openComposer('forward')
  await new Promise((resolve) => setTimeout(resolve, 0))
  assert.equal(drafts.at(-1).from, 'team@example.test')
})
