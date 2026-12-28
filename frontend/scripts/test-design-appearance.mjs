// Стили «Стекло» и «Графит»: настройка хранится, применяется к корню и не
// оставляет тему и стиль в противоречивом сочетании.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import ts from 'typescript'

class Store {
  constructor() { this.map = new Map() }
  getItem(k) { return this.map.has(k) ? this.map.get(k) : null }
  setItem(k, v) { this.map.set(k, String(v)) }
  removeItem(k) { this.map.delete(k) }
}

globalThis.localStorage = new Store()
globalThis.window = { addEventListener() {}, dispatchEvent() {} }
const dataset = {}
globalThis.document = {
  documentElement: {
    style: { setProperty() {}, removeProperty() {} },
    dataset,
  },
}

const raw = await readFile(new URL('../src/appearance.ts', import.meta.url), 'utf8')
const source = raw
  .replace("import { useEffect, useState } from 'react'", 'const useEffect = () => {}; const useState = (v) => [v, () => {}]')
  .replace("import { invoke } from '@tauri-apps/api/core'", 'const invoke = async () => false')
  .replace("import type { WinterFrame } from './newYear'", "type WinterFrame = 'auto' | 'always' | 'off'")

let seq = 0
async function load(saved) {
  localStorage.setItem('atom.appearance', JSON.stringify(saved))
  const js = ts.transpileModule(source, {
    compilerOptions: { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext },
    fileName: 'appearance.ts',
  }).outputText
  return import(`data:text/javascript;base64,${Buffer.from(`${js}\n// ${seq++}`).toString('base64')}`)
}

test('стиль сохраняется; «Стекло» светлое, «Графит» тёмный', async () => {
  const m = await load({ design: 'glass', theme: 'dark' })
  m.applyAppearance()
  assert.equal(m.getAppearance().design, 'glass')
  assert.equal(m.getAppearance().theme, 'light')
  assert.equal(dataset.design, 'glass')

  m.setAppearance({ design: 'graphite' })
  assert.equal(m.getAppearance().design, 'graphite')
  assert.equal(m.getAppearance().theme, 'dark')
  m.setAppearance({ theme: 'light' })
  assert.equal(m.getAppearance().design, 'modern')
  assert.equal(m.getAppearance().theme, 'light')
  assert.equal(dataset.design, 'modern')

  m.setAppearance({ design: 'glass' })
  m.setAppearance({ theme: 'system' })
  assert.equal(m.getAppearance().design, 'modern')

  m.setAppearance({ design: 'glass' })
  m.setAppearance({ zoom: 1.25 })
  assert.equal(m.getAppearance().design, 'glass')
  assert.equal(m.getAppearance().theme, 'light')

  m.resetAppearance()
  assert.equal(m.getAppearance().design, 'modern')
  assert.equal(m.getAppearance().theme, 'system')
  assert.equal(m.getAppearance().winterFrame, 'auto')
})

test('старые настройки без стиля получают современный дизайн', async () => {
  const m = await load({ theme: 'dark', winterFrame: 'always' })
  m.applyAppearance()
  assert.equal(m.getAppearance().design, 'modern')
  assert.equal(m.getAppearance().theme, 'dark')
  assert.equal(m.getAppearance().winterFrame, 'always')
  m.setAppearance({ design: 'paper' })
  assert.equal(m.getAppearance().design, 'modern')
})
