import type { ModuleName } from './viewContext'

export const REQUIRED_MODULES: ModuleName[] = ['mail', 'calendar', 'contacts', 'counterparty']
export const OPTIONAL_MODULES = ['deck', 'chat', 'files', 'workflow', 'external'] as const
export type OptionalModule = typeof OPTIONAL_MODULES[number]
export type ModulePrefs = Record<OptionalModule, boolean>

export const MODULE_LABELS: Record<ModuleName, string> = {
  mail: 'Почта',
  calendar: 'Календарь',
  contacts: 'Контакты',
  counterparty: 'Контрагенты',
  deck: 'Задачи',
  chat: 'Чат',
  files: 'Файлы',
  workflow: 'Документооборот',
  external: 'Внешние сайты',
}

export const DEFAULT_PREFS: ModulePrefs = { deck: false, chat: false, files: false, workflow: false, external: false }
const OLD_KEY = 'rrcki-mail.modules'
const MIGRATED = OLD_KEY + '.profiles.v2'
const keyFor = (account: string) => OLD_KEY + '.v2.' + encodeURIComponent(account.toLowerCase())

function read(key: string): ModulePrefs | null {
  try {
    const raw = localStorage.getItem(key)
    if (!raw) return null
    const saved: unknown = JSON.parse(raw)
    if (!saved || typeof saved !== 'object') return null
    const prefs = { ...DEFAULT_PREFS }
    for (const name of OPTIONAL_MODULES) {
      // В общем ключе предыдущих версий документооборота ещё не было.
      if (name === 'workflow' && key === OLD_KEY) continue
      const value = (saved as Record<string, unknown>)[name]
      if (typeof value === 'boolean') prefs[name] = value
    }
    return prefs
  } catch {
    return null
  }
}

/** До первого обновления список разделов был общим. Переносим его только знакомым профилям. */
export function loadModulePrefs(account: string): ModulePrefs {
  try {
    const key = keyFor(account)
    const saved = read(key)
    if (saved) return saved
    const previous = localStorage.getItem('atom.theme.current')
    const existing = previous && previous.toLowerCase() === account.toLowerCase() && !localStorage.getItem(MIGRATED)
    const prefs = (existing && read(OLD_KEY)) || { ...DEFAULT_PREFS }
    localStorage.setItem(key, JSON.stringify(prefs))
    return prefs
  } catch {
    return { ...DEFAULT_PREFS }
  }
}

/** Используем первый штатный список учётных записей, без нового запроса паролей. */
export function migrateOtherModules(accounts: { key: string; active: boolean }[]) {
  try {
    if (localStorage.getItem(MIGRATED) || !accounts.some((a) => a.active)) return
    const old = read(OLD_KEY)
    if (old) for (const a of accounts) {
      if (!a.active && localStorage.getItem(keyFor(a.key)) === null) {
        localStorage.setItem(keyFor(a.key), JSON.stringify(old))
      }
    }
    localStorage.setItem(MIGRATED, '1')
  } catch { /* при недоступном хранилище разделы закрыты по умолчанию */ }
}

export function saveModulePrefs(account: string, prefs: ModulePrefs): void {
  try { localStorage.setItem(keyFor(account), JSON.stringify(prefs)) }
  catch { /* текущий выбор останется в памяти */ }
}

export function enabledModules(prefs: ModulePrefs): ModuleName[] {
  return [...REQUIRED_MODULES, ...OPTIONAL_MODULES.filter((name) => prefs[name])]
}

export function moduleEnabled(name: ModuleName, prefs: ModulePrefs): boolean {
  return REQUIRED_MODULES.includes(name) || prefs[name as OptionalModule] === true
}
