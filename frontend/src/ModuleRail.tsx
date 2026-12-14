import { Mail, CalendarDays, ContactRound, Handshake, FileText, MessageCircle, Cloud, Globe, Files, type LucideIcon } from 'lucide-react'
import { railBadge } from './railBadges'
import type { ModuleName } from './viewContext'

/** Панель разделов слева — только значки: подпись видна в подсказке, чтобы полоса
 *  не отнимала ширину у списка писем. */
export interface ModuleRailProps {
  module: ModuleName
  setModule: (name: ModuleName) => void
  /** Разделы, включённые в настройках (порядок значков). */
  modules: ModuleName[]
  /** Непрочитанные «Входящие» всех учётных записей — счётчик на значке почты. */
  mailUnread: number
  /** Непрочитанные сообщения чата — счётчик на значке. */
  chatUnread: number
}

const ITEMS: Record<ModuleName, { label: string; icon: LucideIcon }> = {
  mail: { label: 'Почта', icon: Mail },
  calendar: { label: 'Календарь', icon: CalendarDays },
  contacts: { label: 'Контакты', icon: ContactRound },
  counterparty: { label: 'Контрагенты', icon: Handshake },
  deck: { label: 'Задачи (Deck)', icon: FileText },
  chat: { label: 'Чат', icon: MessageCircle },
  files: { label: 'Файлы', icon: Cloud },
  workflow: { label: 'Документооборот', icon: Files },
  external: { label: 'Внешние сайты', icon: Globe },
}

export default function ModuleRail({ modules, module, setModule, mailUnread, chatUnread }: ModuleRailProps) {
  return (
    <nav className="module-rail" aria-label="Модули">
      {modules.map((id) => {
        const { label, icon: Icon } = ITEMS[id]
        const badge = railBadge(id, { mail: mailUnread, chat: chatUnread })
        return (
          <button
            key={id}
            className={`module ${module === id ? 'active' : ''}`}
            onClick={() => setModule(id)}
            title={badge > 0 ? `${label} — непрочитанных: ${badge}` : label}
            aria-label={badge > 0 ? `${label}, непрочитанных: ${badge}` : label}
            aria-current={module === id ? 'page' : undefined}
          >
            <Icon size={22} strokeWidth={1.75} aria-hidden="true" />
            {badge > 0 && <b className="rail-badge">{badge}</b>}
          </button>
        )
      })}
      <div className="rail-spacer" />
    </nav>
  )
}
