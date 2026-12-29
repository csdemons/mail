import { useLayoutEffect, useMemo, useRef, useState, type MutableRefObject, type RefObject } from 'react'
import type { TalkMessage } from './types'
import { windowRange } from './talkFeed'

/** Реальные высоты хранятся только в открытой беседе. Резерв по обе стороны экрана. */
export function useTalkWindow(messages: TalkMessage[], token: string, flash: number | null,
  ref: RefObject<HTMLDivElement>, bottom: MutableRefObject<boolean>) {
  const heights = useMemo(() => new Map<number, number>(), [token])
  const [revision, measure] = useState(0)
  const [view, setView] = useState({ top: 0, height: 640 })
  const pending = useRef(0)
  const virtual = messages.length > 150 && typeof ResizeObserver !== 'undefined'
  const offsets = useMemo(() => {
    const sums = [0]
    if (virtual) for (const m of messages) sums.push(sums[sums.length - 1] + (heights.get(m.id) ?? 82))
    return sums
  }, [messages, heights, revision, virtual])
  const total = offsets[offsets.length - 1]
  const top = bottom.current ? Math.max(0, total - view.height) : view.top
  const [from, to] = virtual ? windowRange(offsets, top, view.height) : [0, messages.length]

  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !virtual) return
    const sync = () => {
      const y = el.scrollTop, h = el.clientHeight
      setView((v) => v.top === y && v.height === h ? v : { top: y, height: h })
    }
    let width = el.clientWidth
    const resize = new ResizeObserver(() => {
      if (width !== el.clientWidth) {
        width = el.clientWidth
        heights.clear()
        measure((v) => v + 1)
      }
      sync()
    })
    resize.observe(el)
    el.addEventListener('scroll', sync, { passive: true })
    sync()
    return () => { resize.disconnect(); el.removeEventListener('scroll', sync) }
  }, [ref, virtual, heights])

  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !virtual) return
    if (bottom.current) el.scrollTop = el.scrollHeight
    else if (pending.current) el.scrollTop += pending.current
    pending.current = 0
    const observer = new ResizeObserver((entries) => {
      let changed = false
      const edge = el.getBoundingClientRect().top
      for (const entry of entries) {
        const row = entry.target as HTMLElement
        const rect = row.getBoundingClientRect()
        if (!row.isConnected || rect.height <= 0) continue
        const id = Number(row.dataset.row)
        const height = rect.height + 10 // gap между сообщениями
        const old = heights.get(id) ?? 82
        if (Math.abs(height - old) < 0.1) continue
        if (rect.bottom <= edge && !bottom.current) pending.current += height - old
        heights.set(id, height)
        changed = true
      }
      if (changed) measure((v) => v + 1)
    })
    el.querySelectorAll('[data-row]').forEach((row) => observer.observe(row))
    return () => observer.disconnect()
  }, [messages, from, to, revision, virtual, ref, heights, bottom])

  // Сначала монтируем нужные строки, затем useTalkPaging уточняет позицию по DOM.
  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !virtual || !flash) return
    const i = messages.findIndex((m) => m.id === flash)
    if (i < 0) return
    el.scrollTop = Math.max(0, offsets[i] - el.clientHeight / 2)
    setView({top: el.scrollTop, height: el.clientHeight})
  }, [flash, virtual, token])

  return { from, to, above: virtual ? offsets[from] : 0, below: virtual ? total - offsets[to] : 0 }
}
