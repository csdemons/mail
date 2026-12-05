// Применение личной темы к текущей учётной записи: подписка на изменения и
// перерисовка при смене темы или аккаунта.
import { useCallback, useEffect, useState } from 'react'

import { applyAppearance } from './appearance'
import { applyTheme, loadTheme } from './personalTheme'
import type { AtomTheme } from './personalTheme'
import { useDarkTheme } from './wallpaper'
/** Применяет тему текущей учётной записи и перерисовывает её при изменении. */
/** Ключ учётной записи, к которой применена тема (для окон писем и композера). */
export function currentThemeAccount(): string {
  try { return localStorage.getItem('atom.theme.current') ?? '' } catch { return '' }
}

export function usePersonalTheme(accountKey: string): AtomTheme | null {
  const dark = useDarkTheme()
  const [theme, setTheme] = useState<AtomTheme | null>(() => loadTheme(accountKey))
  const reload = useCallback(() => setTheme(loadTheme(accountKey)), [accountKey])
  useEffect(() => {
    try { localStorage.setItem('atom.theme.current', accountKey) } catch { /* ignore */ }
    reload()
    window.addEventListener('atom-theme', reload)
    return () => window.removeEventListener('atom-theme', reload)
  }, [reload])
  useEffect(() => {
    // Порядок с системной темой: личная тема главнее и задаёт свои цвета.
    applyTheme(theme)
    // Личная тема переопределяет --accent*; после её снятия возвращаем акцент
    // из «Внешний вид», иначе пользовательская настройка пропадает.
    if (!theme) applyAppearance()
    return () => { applyTheme(null); applyAppearance() }
  }, [theme, dark])
  return theme
}
