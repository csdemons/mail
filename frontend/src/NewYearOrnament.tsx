import { useEffect, useLayoutEffect, useState } from 'react'
import { useAppearance } from './appearance'
import { showWinterFrame } from './newYear'

/** Одна рамка на окно. Смена даты не требует перезапуска клиента. */
export default function NewYearOrnament() {
  const { winterFrame } = useAppearance()
  const [today, setToday] = useState(() => new Date())
  const visible = showWinterFrame(winterFrame, today)

  useEffect(() => {
    if (winterFrame !== 'auto') return
    let timer: number
    function refresh() {
      window.clearTimeout(timer)
      const now = new Date()
      setToday(now)
      const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1)
      timer = window.setTimeout(refresh, midnight.getTime() - now.getTime() + 100)
    }
    refresh()
    document.addEventListener('visibilitychange', refresh)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', refresh)
    }
  }, [winterFrame])

  useLayoutEffect(() => {
    if (!visible) return
    const root = document.documentElement
    root.classList.add('winter-enabled')
    return () => root.classList.remove('winter-enabled')
  }, [visible])

  return visible ? (
    <div className="winter-frame" aria-hidden="true">
      <div className="winter-top" />
      <div className="winter-bottom" />
    </div>
  ) : null
}
