// Состояние разделов: настройки, список для рейла и переход в раздел с проверкой,
// включён ли он. Держим в отдельном хуке, чтобы App не разрастался.
import { useCallback, useEffect, useMemo, useState } from 'react'
import type { Dispatch, SetStateAction } from 'react'

import { MODULE_LABELS, enabledModules, loadModulePrefs, moduleEnabled, saveModulePrefs } from './modulePrefs'
import type { ModulePrefs, OptionalModule } from './modulePrefs'
import type { ModuleName } from './viewContext'

export interface ModuleControls {
  prefs: ModulePrefs
  update: (patch: Partial<Record<OptionalModule, boolean>>) => void
}

export function useModulePrefs(
  account: string,
  module: ModuleName,
  setModule: Dispatch<SetStateAction<ModuleName>>,
  setNotice: (text: string) => void,
) {
  const [prefs, setPrefs] = useState<ModulePrefs>(() => loadModulePrefs(account))
  const enabled = useMemo(() => enabledModules(prefs), [prefs])

  /** Переход в раздел: отключённый не открываем, а подсказываем, где включить. */
  const switchModule = useCallback((name: ModuleName) => {
    if (!moduleEnabled(name, prefs)) {
      setNotice(`Раздел «${MODULE_LABELS[name]}» отключён в настройках — включите его там`)
      return
    }
    setModule(name)
  }, [prefs, setModule, setNotice])

  const update = useCallback((patch: Partial<Record<OptionalModule, boolean>>) => {
    setPrefs((prev) => {
      const next = { ...prev, ...patch }
      saveModulePrefs(account, next)
      return next
    })
  }, [account])

  // Раздел выключили, пока он открыт, — возвращаемся в почту.
  useEffect(() => {
    if (!moduleEnabled(module, prefs)) setModule('mail')
  }, [module, prefs, setModule])

  const controls = useMemo<ModuleControls>(() => ({ prefs, update }), [prefs, update])
  return { controls, enabled, switchModule }
}
