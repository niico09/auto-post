/** Mirrors `catalog::ServiceSummary` in the Tauri backend (camelCase JSON). */
export interface ServiceSummary {
  readonly name: string
  readonly dir: string
  /** Workspace-configured hue; absent for services opened via `open_service`. */
  readonly hue?: number
  /** Workspace `enabled` flag; absent for services opened via `open_service`. */
  readonly enabled?: boolean
  readonly requests: readonly RequestEntry[]
  readonly workflows: readonly WorkflowEntry[]
  readonly problems: readonly Problem[]
}

export interface RequestEntry {
  readonly name: string
  readonly file: string
  readonly method: string | null
  readonly url: string | null
}

export interface WorkflowEntry {
  readonly name: string
  readonly file: string
  readonly steps: number | null
}

export interface Problem {
  readonly message: string
  readonly file: string | null
  /** Workflow that owns a workspace validation problem. */
  readonly workflow?: string | null
  /** Step that owns a workspace validation problem. */
  readonly step?: string | null
}

/** Mirrors `workspace::WorkspaceProblemEntry` in the Tauri backend. */
export interface WorkspaceProblem {
  readonly service: string
  readonly workflow: string | null
  readonly step: string | null
  readonly message: string
}

/** One service in the `open_workspace` response, before problems are attached. */
export interface WorkspaceServiceSummary {
  readonly name: string
  readonly dir: string
  readonly hue: number
  readonly enabled: boolean
  readonly requests: readonly RequestEntry[]
  readonly workflows: readonly WorkflowEntry[]
}

/** Mirrors `workspace::WorkspaceSummary` in the Tauri backend (camelCase JSON). */
export interface WorkspaceSummary {
  readonly path: string
  readonly services: readonly WorkspaceServiceSummary[]
  readonly problems: readonly WorkspaceProblem[]
  readonly environments: readonly string[]
  readonly defaultEnvironment: string | null
}

/** Workspace-level metadata kept in the UI state. */
export interface WorkspaceInfo {
  readonly path: string
  readonly environments: readonly string[]
  readonly defaultEnvironment: string | null
}

/** A file inside a service, identified by the service directory and its relative path. */
export interface FileRef {
  readonly serviceDir: string
  readonly file: string
}
