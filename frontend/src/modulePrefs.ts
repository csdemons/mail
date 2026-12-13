// Какие разделы показывать в левой панели. Почта, календарь, контакты и контрагенты
// нужны всегда: без них не работают письма, встречи и адресная книга. Чат, задачи
// и файлы по умолчанию выключены — включаются в настройках; значки убираются, фоновые проверки чата прекращаются.
// Настройка хранится на этом компьютере.
import type { ModuleName } from './viewContext'

export type OptionalModule = 'deck' | 'chat' | 'files' | 'external'

export interface ModulePrefs {
  deck: boolean
  chat: boolean
  files: boolean
  external: boolean
}

/** Порядок значков в рейле: почта первой, файлы последними. */
export const REQUIRED_MODULES: ModuleName[] = ['mail', 'calendar', 'contacts', 'counterparty']
export const OPTIONAL_MODULES: OptionalModule[] = ['deck', 'chat', 'files', 'external']

export const MODULE_LABELS: Record<ModuleName, string> = {
  mail: 'Почта',
  calendar: 'Календарь',
  contacts: 'Контакты',
  counterparty: 'Контрагенты',
  deck: 'Задачи',
  chat: 'Чат',
  files: 'Файлы',
  external: 'Внешние сайты',
}

/** Новые пользователи: дополнительные разделы выключены до включения в настройках. */
export const DEFAULT_PREFS: ModulePrefs = { deck: false, chat: false, files: false, external: false }

/** Как было до этого выпуска: у существующих пользователей ничего не отключаем. */
const LEGACY_PREFS: ModulePrefs = { deck: true, chat: true, files: true, external: false }

const KEY = 'rrcki-mail.modules'
const MIGRATED = 'rrcki-mail.modules.migrated'
/** Признаки того, что программой уже пользовались до появления выключенных по умолчанию разделов. */
const LEGACY_KEYS = [
  'atom.theme.current',
  'rrcki-mail.theme',
  'rrcki-mail.threads',
  'rrcki-mail.unified-open',
  'rrcki-mail.views-open',
  'rrcki-mail.deck-board',
  'atom.deck.view',
  'atom.talk.people',
  'atom.talk.translate-to',
]

function savedPrefs(): ModulePrefs | null {
  try {
    const raw = localStorage.getItem(KEY)
    if (!raw) return null
    const saved: unknown = JSON.parse(raw)
    if (!saved || typeof saved !== 'object') return null
    const prefs = { ...DEFAULT_PREFS }
    let found = false
    for (const name of OPTIONAL_MODULES) {
      const value = (saved as Record<string, unknown>)[name]
      if (typeof value === 'boolean') {
        prefs[name] = value
        found = true
      }
    }
    return found ? prefs : null
  } catch {
    return null
  }
}

/** Была ли программа установлена до этого выпуска (тогда оставляем разделы включёнными). */
function legacyInstall(): boolean {
  try {
    if (LEGACY_KEYS.some((k) => localStorage.getItem(k) !== null)) return true
    for (let i = 0; i < localStorage.length; i += 1) {
      const k = localStorage.key(i)
      if (k && k !== KEY && k !== MIGRATED && (k.startsWith('rrcki-mail.') || k.startsWith('atom.'))) return true
    }
  } catch {
    /* хранилище недоступно — новый пользователь */
  }
  return false
}

export function loadModulePrefs(): ModulePrefs {
  try {
    const saved = savedPrefs()
    if (saved) return saved
    const prefs = legacyInstall() ? { ...LEGACY_PREFS } : { ...DEFAULT_PREFS }
    // Фиксируем выбор один раз: дальнейшие выпуски не должны менять уже настроенное.
    localStorage.setItem(KEY, JSON.stringify(prefs))
    localStorage.setItem(MIGRATED, '1')
    return prefs
  } catch {
    return { ...DEFAULT_PREFS }
  }
}

export function saveModulePrefs(prefs: ModulePrefs): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(prefs))
    localStorage.setItem(MIGRATED, '1')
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
