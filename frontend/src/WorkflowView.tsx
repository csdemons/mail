import { useState } from 'react'
import { ExternalLink, Files, Settings2, Trash2 } from 'lucide-react'
import { api, errorText } from './api'
import { loadWorkflow, normalizeSiteUrl, saveWorkflow } from './externalSites'
import type { WebSection } from './ExternalSitesView'
import SitePanel from './SitePanel'

/** Отдельная веб-публикация 1С или другой СЭД для текущего почтового профиля. */
export default function WorkflowView({ scope, visible, embedded, onNotice }: WebSection) {
  const [address, setAddress] = useState(() => loadWorkflow(scope.key))
  const [input, setInput] = useState(address)
  const [editing, setEditing] = useState(!address)
  const [error, setError] = useState('')
  const site = { id: 'workflow', name: 'Документооборот', url: address }

  function configure() {
    setError('')
    setInput(address)
    setEditing(true)
  }
  function change(next: string) {
    if (address && address !== next && !window.confirm(next
      ? 'Сменить адрес и закрыть текущую страницу? Сохраните изменения в документах перед продолжением.'
      : 'Удалить адрес документооборота для этого профиля и закрыть страницу?')) return
    if (!saveWorkflow(scope.key, next)) { setError('Не удалось сохранить адрес на этом компьютере.'); return }
    setAddress(next)
    setInput(next)
    setEditing(!next)
    setError('')
  }

  function separate() { void api.openSiteWindow(scope, address, site.name).catch((e) => onNotice(errorText(e))) }
  function browser() { void api.openLink(address).catch((e) => onNotice(errorText(e))) }

  return <section className="module-view web-section" hidden={!visible} aria-label="Документооборот">
    {address && embedded && <SitePanel key={JSON.stringify([scope.key, scope.session, address])} scope={scope} site={site} active={visible && !editing}
      configure={configure} separate={separate} browser={browser} />}
    {(editing || !embedded) && <div className="workflow-setup">
      <div className="workflow-card">
        <Files size={28} className="workflow-icon" />
        <h2>Документооборот</h2>
        {editing ? <form onSubmit={(e) => {
          e.preventDefault()
          const next = normalizeSiteUrl(input)
          if (!next) { setError('Укажите адрес HTTP или HTTPS без логина и пароля.'); return }
          change(next)
        }}>
          <p>Введите ссылку на веб-клиент 1С или другой системы документооборота. Адрес сохранится для текущей учётной записи.</p>
          <label>Адрес веб-клиента<input aria-label="Адрес веб-клиента" placeholder="https://docs.example.org/1c/" maxLength={2048}
            autoComplete="off" spellCheck={false} value={input} onChange={(e) => { setInput(e.target.value); setError('') }} /></label>
          <small>Для входа используйте HTTPS. Не сохраняйте ссылки с ключами доступа.</small>
          {error && <p role="alert" className="login-error">{error}</p>}
          <div className="workflow-actions">
            <button type="submit" className="primary-button" disabled={!input.trim()}>{embedded ? 'Сохранить и открыть' : 'Сохранить'}</button>
            {address && <>
              <button type="button" className="secondary-button" onClick={() => setEditing(false)}>Отмена</button>
              <button type="button" className="text-button" onClick={() => change('')}><Trash2 size={15} /> Удалить адрес</button>
            </>}
          </div>
        </form> : <>
          <p>{address}</p>
          <div className="workflow-actions">
            <button className="primary-button" onClick={separate}>Открыть в окне</button>
            <button className="secondary-button" onClick={browser}><ExternalLink size={15} /> В браузере</button>
            <button className="text-button" onClick={configure}><Settings2 size={15} /> Изменить адрес</button>
          </div>
        </>}
      </div>
    </div>}
  </section>
}
