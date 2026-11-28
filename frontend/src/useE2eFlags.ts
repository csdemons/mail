// Флаги только для сквозных тестов (отладочная сборка; в релизе всегда false).
import { useEffect, useState } from 'react'

import { api } from './api'

/** Письмо в модальном окне, как до 0.48.0: E2E работает в одном окне. */
export function useE2eInlineCompose(): boolean {
  const [inline, setInline] = useState(false)
  useEffect(() => { api.e2eInlineCompose().then(setInline).catch(() => undefined) }, [])
  return inline
}
