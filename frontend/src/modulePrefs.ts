// Какие разделы показывать в левой панели. Почта, календарь, контакты и контрагенты
// нужны всегда: без них не работают письма, встречи и адресная книга. Чат, задачи
// и файлы по умолчанию выключены — включаются в настройках; значки убираются, фоновые проверки чата прекращаются.
// Настройка хранится на этом компьютере.
import type { ModuleName } from './viewContext'

export type OptionalModule = 'deck' | 'chat' | 'files'

export interface ModulePrefs {
  deck: boolean
  chat: boolean
  files: boolean
}

/** Порядок значков в рейле: почта первой, файлы последними. */
export const REQUIRED_MODULES: ModuleName[] = ['mail', 'calendar', 'contacts', 'counterparty']
export const OPTIONAL_MODULES: OptionalModule[] = ['deck', 'chat', 'files']

export const MODULE_LABELS: Record<ModuleName, string> = {
  mail: 'Почта',
  calendar: 'Календарь',
  contacts: 'Контакты',
  counterparty: 'Контрагенты',
  deck: 'Задачи',
  chat: 'Чат',
  files: 'Файлы',
}

export const DEFAULT_PREFS: ModulePrefs = { deck: false, chat: false, files: false }

const KEY = 'rrcki-mail.modules'

export function loadModulePrefs(): ModulePrefs {
  try {
    const raw = localStorage.getItem(KEY)
    const saved: unknown = raw ? JSON.parse(raw) : {}
    const prefs = { ...DEFAULT_PREFS }
    if (saved && typeof saved === 'object') {
      for (const name of OPTIONAL_MODULES) {
        const value = (saved as Record<string, unknown>)[name]
        if (typeof value === 'boolean') prefs[name] = value
      }
    }
    return prefs
  } catch {
    return { ...DEFAULT_PREFS }
  }
}

export function saveModulePrefs(prefs: ModulePrefs): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(prefs))
  } catch {
    /* хранилище недоступно — разделы останутся как были */
  }
}

/** Разделы для рейла: обязательные всегда, необязательные — по настройке. */
export function enabledModules(prefs: ModulePrefs): ModuleName[] {
  return [...REQUIRED_MODULES, ...OPTIONAL_MODULES.filter((name) => prefs[name])]
}

export function moduleEnabled(name: ModuleName, prefs: ModulePrefs): boolean {
  if (REQUIRED_MODULES.includes(name)) return true
  return prefs[name as OptionalModule] === true
}
