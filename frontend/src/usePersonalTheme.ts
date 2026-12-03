// Применение личной темы к текущей учётной записи: подписка на изменения и
// перерисовка при смене темы или аккаунта.
import { useCallback, useEffect, useState } from 'react'

import { applyTheme, loadTheme } from './personalTheme'
import type { AtomTheme } from './personalTheme'
import { useDarkTheme } from './wallpaper'
/** Применяет тему текущей учётной записи и перерисовывает её при изменении. */
export function usePersonalTheme(accountKey: string): AtomTheme | null {
  const dark = useDarkTheme()
  const [theme, setTheme] = useState<AtomTheme | null>(() => loadTheme(accountKey))
  const reload = useCallback(() => setTheme(loadTheme(accountKey)), [accountKey])
  useEffect(() => {
    reload()
    window.addEventListener('atom-theme', reload)
    return () => window.removeEventListener('atom-theme', reload)
  }, [reload])
  useEffect(() => {
    // Порядок с системной темой: личная тема главнее и задаёт свои цвета.
    applyTheme(theme)
    return () => applyTheme(null)
  }, [theme, dark])
  return theme
}
