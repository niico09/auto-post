/** Mirrors `catalog::ServiceSummary` in the Tauri backend (camelCase JSON). */
export interface ServiceSummary {
  readonly name: string
  readonly dir: string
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
}

/** A file inside a service, identified by the service directory and its relative path. */
export interface FileRef {
  readonly serviceDir: string
  readonly file: string
}
