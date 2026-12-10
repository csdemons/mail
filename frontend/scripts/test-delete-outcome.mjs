// Сообщения об исходах удаления: пользователь должен понимать, что произошло на сервере.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

const source = await readFile(new URL('../src/mailDelete.ts', import.meta.url), 'utf8')
const code = ts.transpileModule(source, {
  compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
  fileName: 'mailDelete.ts',
}).outputText
const { deleteNotice } = await import(`data:text/javascript;base64,${Buffer.from(code).toString('base64')}`)

test('каждый исход удаления имеет понятное сообщение', () => {
  assert.deepEqual(Object.keys(deleteNotice).sort(), [
    'copiedToTrashSourceMarked',
    'markedForDeletion',
    'movedToTrash',
    'noop',
    'permanentlyDeleted',
    'queued',
  ])
  assert.match(deleteNotice.copiedToTrashSourceMarked, /Скопировано в корзину/)
  assert.match(deleteNotice.markedForDeletion, /Помечено к удалению/)
  assert.match(deleteNotice.queued, /очередь/)
})
