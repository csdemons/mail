// Перетаскивание файлов в чат: обработчики формы и загрузка через attach_data.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'

const [compose, hook, view] = await Promise.all([
  readFile(new URL('../src/TalkCompose.tsx', import.meta.url), 'utf8'),
  readFile(new URL('../src/useTalkAttachments.ts', import.meta.url), 'utf8'),
  readFile(new URL('../src/TalkView.tsx', import.meta.url), 'utf8'),
])

test('поле сообщения принимает перетащенные файлы', () => {
  assert.match(compose, /onDragOver=/)
  assert.match(compose, /onDrop=/)
  assert.match(compose, /dropFiles\(e\.dataTransfer\.files\)/)
  assert.match(compose, /Отпустите, чтобы приложить файлы/)
  assert.match(compose, /!editing && !sending/, 'во время правки и отправки файлы не принимаются')
})

test('перетащенные файлы загружаются как вложения', () => {
  assert.match(hook, /api\.attachData\(file\.name, await fileToBase64\(file\)\)/)
  assert.match(hook, /async function dropFiles\(list: FileList\)/)
  assert.match(hook, /setDropping\(false\)/)
  assert.match(view, /dropFiles/, 'обработчик прокинут из TalkView в TalkCompose')
})
