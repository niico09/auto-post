import type { JsonValue } from '../request/types'

export type ExtractSource = 'body' | 'header' | 'status'

export interface Extractor {
  from: ExtractSource
  path?: string
}

export interface InputDef {
  default?: JsonValue
}

/** Core `InputDef` treats an absent or `null` default as required. */
export function isInputRequired(input: InputDef): boolean {
  return input.default === undefined || input.default === null
}

export function isValidRecoveryThen(value: unknown): value is 'retry' {
  return value === 'retry'
}

export function isValidRecoveryMax(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0
}

/** Core only supports `then: "retry"`; keep this the only allowed value. */
export interface RecoveryPolicy {
  run: string
  then?: 'retry'
  max?: number
}

export interface WorkflowStep {
  id: string
  request?: string
  workflow?: string
  with: Record<string, JsonValue>
  extract: Record<string, Extractor>
  set_global: Record<string, JsonValue>
  on_status: Record<string, RecoveryPolicy>
}

/** Mirrors `auto_post_core::manifest::Workflow` (camelCase JSON). */
export interface WorkflowDef {
  inputs: Record<string, InputDef>
  locals: Record<string, JsonValue>
  steps: WorkflowStep[]
  outputs: Record<string, JsonValue>
}

export type ParseWorkflowResult =
  | { ok: true; workflow: WorkflowDef }
  | { ok: false; error: string }

const ROOT_KEYS = new Set(['inputs', 'locals', 'steps', 'outputs'])
const STEP_KEYS = new Set(['id', 'request', 'workflow', 'with', 'extract', 'set_global', 'on_status'])
const INPUT_KEYS = new Set(['default'])
const EXTRACT_KEYS = new Set(['from', 'path'])
const RECOVERY_KEYS = new Set(['run', 'then', 'max'])
const EXTRACT_SOURCES = new Set<string>(['body', 'header', 'status'])

