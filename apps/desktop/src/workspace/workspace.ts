import type {
  FileRef,
  Problem,
  RequestEntry,
  ServiceSummary,
  WorkflowEntry,
  WorkspaceInfo,
  WorkspaceSummary,
} from './types'

export type WorkspaceView = 'files' | 'problems'

/** UI state of the open workspace: services, sidebar layout and editor tabs. */
export interface WorkspaceState {
  readonly workspace: WorkspaceInfo | null
  readonly services: readonly ServiceSummary[]
  readonly pinned: readonly string[]
  readonly collapsed: readonly string[]
  readonly focused: string | null
  readonly tabs: readonly FileRef[]
  readonly activeTab: string | null
  readonly view: WorkspaceView
}

export type WorkspaceAction =
  | { type: 'workspaceOpened'; summary: WorkspaceSummary }
  | { type: 'workspaceCleared' }
  | { type: 'serviceOpened'; service: ServiceSummary }
  | { type: 'serviceClosed'; dir: string }
  | { type: 'serviceFocused'; dir: string }
  | { type: 'collapseToggled'; dir: string }
  | { type: 'collapsedCleared' }
  | { type: 'pinToggled'; dir: string }
  | { type: 'fileOpened'; ref: FileRef }
  | { type: 'tabActivated'; key: string }
  | { type: 'tabClosed'; key: string }
  | { type: 'viewChanged'; view: WorkspaceView }

export const emptyWorkspace: WorkspaceState = {
  workspace: null,
  services: [],
  pinned: [],
  collapsed: [],
  focused: null,
  tabs: [],
  activeTab: null,
  view: 'files',
}

/** Maps an `open_workspace` response into UI state: metadata plus services with their problems. */
export function mapWorkspace(summary: WorkspaceSummary): {
  workspace: WorkspaceInfo
  services: ServiceSummary[]
} {
  const problemsByServiceMap = new Map<string, Problem[]>()
  for (const problem of summary.problems) {
    const list = problemsByServiceMap.get(problem.service) ?? []
    list.push({
      message: problem.message,
      file: null,
      workflow: problem.workflow,
      step: problem.step,
    })
    problemsByServiceMap.set(problem.service, list)
  }
  return {
    workspace: {
      path: summary.path,
      environments: summary.environments,
      defaultEnvironment: summary.defaultEnvironment,
    },
    services: summary.services.map((service) => ({
      ...service,
      problems: problemsByServiceMap.get(service.name) ?? [],
    })),
  }
}

export function tabKey(ref: FileRef): string {
  return `${ref.serviceDir}::${ref.file}`
}

const toggle = (list: readonly string[], item: string) =>
  list.includes(item) ? list.filter((x) => x !== item) : [...list, item]

export function workspaceReducer(state: WorkspaceState, action: WorkspaceAction): WorkspaceState {
  switch (action.type) {
    case 'workspaceOpened': {
      const { workspace, services } = mapWorkspace(action.summary)
      const dirs = new Set(services.map((s) => s.dir))
      const tabs = state.tabs.filter((t) => dirs.has(t.serviceDir))
      const activeStillOpen = tabs.some((t) => tabKey(t) === state.activeTab)
      const last = tabs[tabs.length - 1]
      return {
        ...state,
        workspace,
        services,
        pinned: state.pinned.filter((d) => dirs.has(d)),
        collapsed: state.collapsed.filter((d) => dirs.has(d)),
        focused: state.focused && dirs.has(state.focused) ? state.focused : null,
        tabs,
        activeTab: activeStillOpen ? state.activeTab : last ? tabKey(last) : null,
      }
    }
    case 'workspaceCleared':
      return state.workspace === null ? state : { ...state, workspace: null }
    case 'serviceOpened': {
      const exists = state.services.some((s) => s.dir === action.service.dir)
      const services = exists
        ? state.services.map((s) => (s.dir === action.service.dir ? action.service : s))
        : [...state.services, action.service]
      return { ...state, services }
    }
    case 'serviceClosed': {
      const tabs = state.tabs.filter((t) => t.serviceDir !== action.dir)
      const activeStillOpen = tabs.some((t) => tabKey(t) === state.activeTab)
      const last = tabs.at(-1)
      return {
        ...state,
        services: state.services.filter((s) => s.dir !== action.dir),
        pinned: state.pinned.filter((d) => d !== action.dir),
        collapsed: state.collapsed.filter((d) => d !== action.dir),
        focused: state.focused === action.dir ? null : state.focused,
        tabs,
        activeTab: activeStillOpen ? state.activeTab : last ? tabKey(last) : null,
      }
    }
    case 'serviceFocused':
      return {
        ...state,
        focused: action.dir,
        collapsed: state.services.map((s) => s.dir).filter((d) => d !== action.dir),
      }
    case 'collapseToggled':
      return { ...state, collapsed: toggle(state.collapsed, action.dir) }
    case 'collapsedCleared':
      return state.collapsed.length === 0 ? state : { ...state, collapsed: [] }
    case 'pinToggled':
      return { ...state, pinned: toggle(state.pinned, action.dir) }
    case 'fileOpened': {
      const key = tabKey(action.ref)
      const open = state.tabs.some((t) => tabKey(t) === key)
      return {
        ...state,
        tabs: open ? state.tabs : [...state.tabs, action.ref],
        activeTab: key,
        view: 'files',
      }
    }
    case 'tabActivated':
      return { ...state, activeTab: action.key, view: 'files' }
    case 'viewChanged':
      return { ...state, view: action.view }
    case 'tabClosed': {
      const index = state.tabs.findIndex((t) => tabKey(t) === action.key)
      if (index < 0) return state
      const tabs = state.tabs.filter((_, i) => i !== index)
      if (state.activeTab !== action.key) return { ...state, tabs }
      const neighbour = tabs[Math.min(index, tabs.length - 1)]
      return { ...state, tabs, activeTab: neighbour ? tabKey(neighbour) : null }
    }
  }
}

/** Services with pinned ones first, each group in opening order. */
export function orderedServices(state: WorkspaceState): ServiceSummary[] {
  const pinned = state.pinned
    .map((dir) => state.services.find((s) => s.dir === dir))
    .filter((s): s is ServiceSummary => s !== undefined)
  return [...pinned, ...state.services.filter((s) => !state.pinned.includes(s.dir))]
}

/**
 * Sidebar filter across every service. A service whose name matches keeps all
 * its files; otherwise only matching requests/workflows are kept.
 */
export function filterServices(
  services: readonly ServiceSummary[],
  query: string,
): readonly ServiceSummary[] {
  const q = query.trim().toLowerCase()
  if (!q) return services
  const hit = (text: string) => text.toLowerCase().includes(q)
  return services.flatMap((s) => {
    if (hit(s.name)) return [s]
    const requests = s.requests.filter((r) => hit(r.name) || hit(r.file))
    const workflows = s.workflows.filter((w) => hit(w.name) || hit(w.file))
    return requests.length + workflows.length > 0 ? [{ ...s, requests, workflows }] : []
  })
}

export function initials(name: string): string {
  return name.replace(/[^a-z0-9]/gi, '').slice(0, 2).toUpperCase()
}

const SERVICE_HUES = [50, 245, 160, 300, 200, 80, 22, 120] as const

/** Workspace hue when known, else a stable hue derived from the service name. */
export function serviceHue(name: string, hue?: number): number {
  if (hue !== undefined) return hue
  let hash = 0
  for (const ch of name) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0
  return SERVICE_HUES[hash % SERVICE_HUES.length]
}

export type ResolvedFile =
  | { service: ServiceSummary; kind: 'request'; entry: RequestEntry }
  | { service: ServiceSummary; kind: 'workflow'; entry: WorkflowEntry }

/** Looks up what an editor tab points at; `null` when it no longer exists. */
export function resolveFile(services: readonly ServiceSummary[], ref: FileRef): ResolvedFile | null {
  const service = services.find((s) => s.dir === ref.serviceDir)
  if (!service) return null
  const request = service.requests.find((r) => r.file === ref.file)
  if (request) return { service, kind: 'request', entry: request }
  const workflow = service.workflows.find((w) => w.file === ref.file)
  return workflow ? { service, kind: 'workflow', entry: workflow } : null
}

/** Total validation problems across every open service. */
export function totalProblems(services: readonly ServiceSummary[]): number {
  return services.reduce((n, s) => n + s.problems.length, 0)
}

export interface ServiceProblems {
  readonly service: ServiceSummary
  readonly problems: readonly Problem[]
}

/** Problems grouped by owning service; every service is listed, even clean ones. */
export function problemsByService(services: readonly ServiceSummary[]): ServiceProblems[] {
  return services.map((service) => ({ service, problems: service.problems }))
}

/** The workflow file a problem points at, when it names one that exists. */
export function problemTarget(service: ServiceSummary, problem: Problem): FileRef | null {
  if (!problem.workflow) return null
  const workflow = service.workflows.find((w) => w.name === problem.workflow)
  return workflow ? { serviceDir: service.dir, file: workflow.file } : null
}

/** The file the active tab points at; `null` when there is no active tab or it is gone. */
export function activeFile(state: WorkspaceState): ResolvedFile | null {
  const ref = state.tabs.find((t) => tabKey(t) === state.activeTab)
  return ref ? resolveFile(state.services, ref) : null
}
