import { FolderPlus } from 'lucide-react'
import { plural } from '../lib/plural'
import { orderedServices } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'

/** Narrow quick-switch column: one button per service, Alt+1..9. */
export function ServiceRail() {
  const { state, dispatch, addServiceFolder } = useWorkspace()
  const services = orderedServices(state)

  return (
    <nav className="rail" aria-label="Services quick switch">
      {services.map((s, i) => {
        const shortcut = i < 9 ? i + 1 : null
        const problems = s.problems.length
        const disabled = s.enabled === false
        return (
          <button
            key={s.dir}
            className="rail-btn"
            style={serviceStyle(s.name, s.hue)}
            aria-pressed={state.focused === s.dir}
            aria-label={`Switch to ${s.name}${disabled ? ', disabled' : ''}${problems ? `, ${plural(problems, 'problem')}` : ''}`}
            aria-keyshortcuts={shortcut ? `Alt+${shortcut}` : undefined}
            title={shortcut ? `${s.name} (Alt+${shortcut})` : s.name}
            onClick={() => dispatch({ type: 'serviceFocused', dir: s.dir })}
          >
            <ServiceAvatar name={s.name} hue={s.hue} />
            {problems > 0 && <span className="badge pill err" aria-hidden="true">{problems}</span>}
            {shortcut && <span className="rail-key" aria-hidden="true">{shortcut}</span>}
          </button>
        )
      })}
      {services.length > 0 && <hr />}
      <button className="rail-btn" aria-label="Add service folder" title="Add service folder" onClick={addServiceFolder}>
        <FolderPlus className="ico" />
      </button>
    </nav>
  )
}
