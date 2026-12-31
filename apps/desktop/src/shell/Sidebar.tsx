import { AlertTriangle, ChevronDown, Crosshair, FolderOpen, FolderPlus, Layers, Search, Star, X } from 'lucide-react'
import { motion } from 'motion/react'
import { forwardRef, useState, type ReactNode } from 'react'
import { cn } from '../lib/cn'
import { plural } from '../lib/plural'
import type { FileRef, ServiceSummary } from '../workspace/types'
import { filterServices, orderedServices, tabKey, totalProblems } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { FlowBadge, MethodBadge, ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'

/** Workspace navigation: every service at once, as collapsible groups. */
export const Sidebar = forwardRef<HTMLInputElement>(function Sidebar(_, filterRef) {
  const { state, dispatch, addServiceFolder, openWorkspaceFile } = useWorkspace()
  const [query, setQuery] = useState('')
  const services = filterServices(orderedServices(state), query)
  const filtering = query.trim() !== ''
  const problemCount = totalProblems(state.services)

  return (
    <nav className="side" aria-label="Workspace">
      <div className="ws-head" role="group" aria-label="Workspace summary">
        <span className="ws-mark" aria-hidden="true">AP</span>
        <span style={{ flex: 1, minWidth: 0 }}>
          <span className="mono" style={{ fontWeight: 600 }}>Workspace</span>
          <small>
            {plural(state.services.length, 'service')}
            {problemCount > 0 && ` · ${plural(problemCount, 'problem')}`}
          </small>
        </span>
      </div>

      <div>
        <button
          className="nav-item"
          aria-current={state.view === 'problems' ? 'page' : undefined}
          onClick={() => dispatch({ type: 'viewChanged', view: 'problems' })}
        >
          <AlertTriangle className="ico" aria-hidden="true" />
          <span>Problems</span>
          {problemCount > 0 && (
            <span className="end">
              <span className="pill err" aria-label={plural(problemCount, 'problem')}>
                <X className="ico" aria-hidden="true" />{problemCount}
              </span>
            </span>
          )}
        </button>
      </div>

      <div className="filter">
        <Search className="ico" aria-hidden="true" />
        <label className="sr-only" htmlFor="side-filter">Filter requests and workflows in all services</label>
        <input
          ref={filterRef}
          id="side-filter"
          placeholder="Filter all services…"
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Escape' && setQuery('')}
        />
        <kbd aria-hidden="true">/</kbd>
      </div>

      <div>
        <div className="side-h">
          <span id="h-svcs">Services</span>
          <span style={{ display: 'flex', gap: 2 }}>
            <button
              className="btn btn-xs"
              aria-label="Expand all services"
              title="Expand all"
              disabled={state.collapsed.length === 0}
              onClick={() => dispatch({ type: 'collapsedCleared' })}
            >
              <Layers className="ico" />
            </button>
            <button className="btn btn-xs" aria-label="Open workspace file" title="Open workspace file" onClick={() => void openWorkspaceFile()}>
              <FolderOpen className="ico" />
            </button>
            <button className="btn btn-xs" aria-label="Add service folder" title="Add service folder" onClick={addServiceFolder}>
              <FolderPlus className="ico" />
            </button>
          </span>
        </div>
        <div role="list" aria-labelledby="h-svcs">
          {services.map((s) => (
            <ServiceGroup key={s.dir} service={s} expanded={filtering || !state.collapsed.includes(s.dir)} />
          ))}
        </div>
        {filtering && services.length === 0 && <p className="no-match">No requests or workflows match.</p>}
      </div>
    </nav>
  )
})

function ServiceGroup({ service, expanded }: { service: ServiceSummary; expanded: boolean }) {
  const { state, dispatch } = useWorkspace()
  const pinned = state.pinned.includes(service.dir)
  const focused = state.focused === service.dir
  const listId = `svc-${encodeURIComponent(service.dir)}`
  const problems = service.problems.length

  return (
    <div role="listitem" className={cn('svc', focused && 'is-focus')} style={serviceStyle(service.name, service.hue)}>
      <div className="svc-head">
        <button
          className="svc-toggle"
          aria-expanded={expanded}
          aria-controls={listId}
          title={service.dir}
          onClick={() => dispatch({ type: 'collapseToggled', dir: service.dir })}
        >
          <ChevronDown className="ico chev" aria-hidden="true" />
          <ServiceAvatar name={service.name} hue={service.hue} size="xs" />
          <span className="nm">{service.name}</span>
          {service.enabled === false && <span className="xs">disabled</span>}
          {problems > 0 && (
            <span className="pill err" style={{ marginLeft: 'auto' }}>
              <X className="ico" aria-hidden="true" />
              <span aria-hidden="true">{problems}</span>
              <span className="sr-only">{plural(problems, 'problem')}</span>
            </span>
          )}
        </button>
        <span className="svc-acts">
          <button
            className="btn btn-xs"
            aria-pressed={pinned}
            aria-label={`${pinned ? 'Unpin' : 'Pin'} ${service.name}`}
            title={pinned ? 'Unpin' : 'Pin to top'}
            onClick={() => dispatch({ type: 'pinToggled', dir: service.dir })}
          >
            <Star className="ico" />
          </button>
          <button
            className="btn btn-xs"
            aria-pressed={focused}
            aria-label={`Focus ${service.name}`}
            title="Focus this service"
            onClick={() => dispatch({ type: 'serviceFocused', dir: service.dir })}
          >
            <Crosshair className="ico" />
          </button>
        </span>
      </div>
      <div className={cn('grp-body', !expanded && 'closed')} id={listId}>
        <div>
          <ul className="svc-list" aria-label={`${service.name} files`}>
            {service.requests.length > 0 && <li className="sub-h">Requests</li>}
            {service.requests.map((r) => (
              <FileItem key={r.file} ref_={{ serviceDir: service.dir, file: r.file }} label={r.name} badge={<MethodBadge method={r.method} />} />
            ))}
            {service.workflows.length > 0 && <li className="sub-h">Workflows</li>}
            {service.workflows.map((w) => (
              <FileItem
                key={w.file}
                ref_={{ serviceDir: service.dir, file: w.file }}
                label={w.name}
                badge={<FlowBadge />}
                end={w.steps !== null ? plural(w.steps, 'step') : undefined}
              />
            ))}
          </ul>
        </div>
      </div>
    </div>
  )
}

function FileItem({ ref_, label, badge, end }: { ref_: FileRef; label: string; badge: ReactNode; end?: string }) {
  const { state, dispatch } = useWorkspace()
  const current = state.activeTab === tabKey(ref_)
  return (
    <li>
      <button
        className="nav-item"
        aria-current={current ? 'page' : undefined}
        onClick={() => dispatch({ type: 'fileOpened', ref: ref_ })}
      >
        {current && <motion.span layoutId="nav-active" className="nav-active" transition={{ type: 'spring', stiffness: 500, damping: 38 }} />}
        {badge}
        <span className="mono">{label}</span>
        {end && <span className="end muted" style={{ fontSize: 11.5 }}>{end}</span>}
      </button>
    </li>
  )
}
