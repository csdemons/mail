// Доверенные внешние получатели: адреса, о письмах которым не предупреждаем.
// Хранится на этом компьютере (как и прочие личные настройки интерфейса), поэтому
// список не уезжает на сервер и не зависит от прав администратора.
const KEY = 'rrcki-mail.trustedRecipients'

/** Адрес без имени: «Иванов <Sidorov@Yandex.ru>» → «sidorov@yandex.ru». */
export function bareAddress(value: string): string {
  const inside = /<([^>]+)>/.exec(value)
  return (inside ? inside[1] : value).trim().toLowerCase()
}

function valid(address: string): boolean {
  return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(address)
}

/** Список доверенных адресов; при повреждённом хранилище — пустой. */
export function loadTrusted(): string[] {
  try {
    const raw = localStorage.getItem(KEY)
    const list: unknown = raw ? JSON.parse(raw) : []
    if (!Array.isArray(list)) return []
    return [...new Set(list.map((v) => bareAddress(String(v))).filter(valid))]
  } catch {
    return []
  }
}

function save(list: string[]) {
  try {
    localStorage.setItem(KEY, JSON.stringify(list))
  } catch {
    /* нет места или хранилище запрещено — предупреждения просто останутся */
  }
}

/** Добавить адреса (можно с именем) и вернуть новый список. */
export function trustAddresses(values: string[]): string[] {
  const add = values.map(bareAddress).filter(valid)
  const next = [...new Set([...loadTrusted(), ...add])]
  save(next)
  return next
}

/** Убрать адрес из доверенных и вернуть новый список. */
export function forgetAddress(value: string): string[] {
  const remove = bareAddress(value)
  const next = loadTrusted().filter((a) => a !== remove)
  save(next)
  return next
}

/** Доверен ли адрес; список можно передать, чтобы не читать хранилище на каждого получателя. */
export function isTrusted(value: string, list: string[] = loadTrusted()): boolean {
  return list.includes(bareAddress(value))
}
