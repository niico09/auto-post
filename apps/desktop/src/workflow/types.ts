import type { JsonValue } from '../request/types'

export type { JsonValue }

/** Declared input of a workflow target in the workspace catalog. */
export interface WorkflowInput {
  readonly name: string
  readonly required: boolean
}

/** One request or workflow in the workspace, as reported by the backend catalog. */
export interface WorkflowTarget {
  readonly service: string
  readonly kind: 'request' | 'workflow'
  readonly name: string
  readonly method: string | null
  readonly inputs: readonly WorkflowInput[]
  readonly outputs: readonly string[]
}

/** Mirrors the workflow document returned by the Tauri backend. */
export interface WorkflowDocument {
  readonly name: string
  readonly file: string
  readonly serviceDir: string
  readonly service: string
  readonly workflow: JsonValue
  readonly catalog: readonly WorkflowTarget[]
  /** Global key names only (values stay in the engine). */
  readonly globals: readonly string[]
}

export type WorkflowProblemKind = 'reference' | 'binding' | 'duplicate' | 'cycle'

/** Mirrors `auto_post_core::workspace::WorkspaceProblem` filtered to one workflow. */
export interface WorkflowProblem {
  readonly service: string
  readonly workflow: string | null
  readonly step: string | null
  readonly kind: WorkflowProblemKind
  /** Step/recovery reference that produced the problem, when it has one. */
  readonly reference: string | null
  /** Cycle members for `kind === 'cycle'` (qualified in workspaces). */
  readonly cycle: readonly string[] | null
  readonly message: string
}
