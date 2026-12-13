// Переключатели разделов в настройках. Обязательные показаны отмеченными и выключить
// их нельзя; необязательные (задачи, чат, файлы) по умолчанию выключены и включаются сразу.
import type { ModulePrefs, OptionalModule } from './modulePrefs'
import { MODULE_LABELS, OPTIONAL_MODULES, REQUIRED_MODULES } from './modulePrefs'

export default function ModulesSettings({ prefs, onChange }: {
  prefs: ModulePrefs
  onChange: (patch: Partial<Record<OptionalModule, boolean>>) => void
}) {
  return (
    <section className="settings-section" aria-label="Разделы">
      <h3>Разделы</h3>
      <p className="settings-hint">
        Почта, календарь, контакты и контрагенты нужны всегда. Чат, задачи, файлы и внешние сайты по умолчанию
        выключены — включите нужные: значки появятся в левой панели. Выключенный чат не опрашивает
        сервер в фоне. Настройка хранится на этом компьютере.
      </p>
      <div className="module-toggles">
        {REQUIRED_MODULES.map((name) => (
          <label key={name} className="module-toggle">
            <input type="checkbox" checked disabled /> {MODULE_LABELS[name]}
            <small>обязательный</small>
          </label>
        ))}
        {OPTIONAL_MODULES.map((name) => (
          <label key={name} className="module-toggle">
            <input type="checkbox" checked={prefs[name]} onChange={(e) => onChange({ [name]: e.target.checked })} />
            {MODULE_LABELS[name]}
          </label>
        ))}
      </div>
    </section>
  )
}
