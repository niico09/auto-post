import { FileJson, X } from 'lucide-react'
import { resolveFile, tabKey } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'

/** Open files from any service side by side; the service color marks each tab. */
export function EditorTabs() {
  const { state, dispatch } = useWorkspace()
  if (state.tabs.length === 0) return null

  return (
    <nav className="etabs" aria-label="Open editors">
      <div role="tablist" aria-label="Open files" style={{ display: 'flex', gap: 2 }}>
        {state.tabs.map((ref) => {
          const key = tabKey(ref)
          const hit = resolveFile(state.services, ref)
          const name = hit?.entry.name ?? ref.file
          const service = hit?.service.name ?? ''
          const hue = hit?.service.hue
          const active = state.activeTab === key
          return (
            <div key={key} className="etab" data-active={active || undefined} style={serviceStyle(service, hue)}>
              <button
                role="tab"
                aria-selected={active}
                className="etab-open"
                title={`${service} / ${ref.file}`}
                onClick={() => dispatch({ type: 'tabActivated', key })}
              >
                {service ? <ServiceAvatar name={service} hue={hue} size="xs" /> : <FileJson className="ico" aria-hidden="true" />}
                <span className="nm">{name}</span>
                <span className="sr-only">in {service}</span>
              </button>
              <button className="btn btn-xs etab-x" aria-label={`Close ${name}`} onClick={() => dispatch({ type: 'tabClosed', key })}>
                <X className="ico" />
              </button>
            </div>
          )
        })}
      </div>
    </nav>
  )
}
