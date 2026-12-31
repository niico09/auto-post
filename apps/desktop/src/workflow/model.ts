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

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isJsonValue(value: unknown): value is JsonValue {
  if (value === null) return true
  if (typeof value === 'string' || typeof value === 'boolean') return true
  if (typeof value === 'number') return Number.isFinite(value)
  if (Array.isArray(value)) return value.every(isJsonValue)
  if (isPlainObject(value)) return Object.values(value).every(isJsonValue)
  return false
}

function cloneJson(value: JsonValue): JsonValue {
  if (Array.isArray(value)) return value.map(cloneJson)
  if (isPlainObject(value)) {
    const out: Record<string, JsonValue> = {}
    for (const [key, item] of Object.entries(value)) out[key] = cloneJson(item as JsonValue)
    return out
  }
  return value
}

function cloneMap(map: Record<string, JsonValue>): Record<string, JsonValue> {
  const out: Record<string, JsonValue> = {}
  for (const [key, value] of Object.entries(map)) out[key] = cloneJson(value)
  return out
}

function fail(error: string): ParseWorkflowResult {
  return { ok: false, error }
}

function parseInputs(raw: unknown): { ok: true; value: Record<string, InputDef> } | { ok: false; error: string } {
  if (raw === undefined) return { ok: true, value: {} }
  if (!isPlainObject(raw)) return { ok: false, error: 'workflow.inputs must be a JSON object' }
  const inputs: Record<string, InputDef> = {}
  for (const [name, entry] of Object.entries(raw)) {
    if (!isPlainObject(entry)) {
      return { ok: false, error: `workflow input \`${name}\` must be a JSON object` }
    }
    for (const key of Object.keys(entry)) {
      if (!INPUT_KEYS.has(key)) {
        return { ok: false, error: `unknown field \`${key}\` in workflow input \`${name}\`` }
      }
    }
    if (entry.default !== undefined && entry.default !== null) {
      if (!isJsonValue(entry.default)) {
        return { ok: false, error: `default of workflow input \`${name}\` must be a JSON value` }
      }
      inputs[name] = { default: cloneJson(entry.default) }
    } else {
      inputs[name] = {}
    }
  }
  return { ok: true, value: inputs }
}

function parseExtract(
  raw: unknown,
  stepId: string,
): { ok: true; value: Record<string, Extractor> } | { ok: false; error: string } {
  if (raw === undefined) return { ok: true, value: {} }
  if (!isPlainObject(raw)) {
    return { ok: false, error: `step \`${stepId}\` extract must be a JSON object` }
  }
  const extract: Record<string, Extractor> = {}
  for (const [name, entry] of Object.entries(raw)) {
    if (!isPlainObject(entry)) {
      return { ok: false, error: `extract \`${name}\` of step \`${stepId}\` must be a JSON object` }
    }
    for (const key of Object.keys(entry)) {
      if (!EXTRACT_KEYS.has(key)) {
        return { ok: false, error: `unknown field \`${key}\` in extract \`${name}\` of step \`${stepId}\`` }
      }
    }
    if (typeof entry.from !== 'string' || !EXTRACT_SOURCES.has(entry.from)) {
      return {
        ok: false,
        error: `extract \`${name}\` of step \`${stepId}\` must have from "body", "header" or "status"`,
      }
    }
    if (entry.path !== undefined && typeof entry.path !== 'string') {
      return { ok: false, error: `path of extract \`${name}\` in step \`${stepId}\` must be a string` }
    }
    const extractor: Extractor = { from: entry.from as ExtractSource }
    if (entry.path !== undefined) extractor.path = entry.path
    extract[name] = extractor
  }
  return { ok: true, value: extract }
}

function parseStatusKey(key: string): number | null {
  if (!/^\d+$/.test(key)) return null
  const status = Number(key)
  return Number.isInteger(status) && status >= 0 && status <= 65535 ? status : null
}

function parseRecovery(
  raw: unknown,
  status: string,
  stepId: string,
): { ok: true; value: RecoveryPolicy } | { ok: false; error: string } {
  if (!isPlainObject(raw)) {
    return { ok: false, error: `on_status \`${status}\` of step \`${stepId}\` must be a JSON object` }
  }
  for (const key of Object.keys(raw)) {
    if (!RECOVERY_KEYS.has(key)) {
      return {
        ok: false,
        error: `unknown field \`${key}\` in on_status \`${status}\` of step \`${stepId}\``,
      }
    }
  }
  if (typeof raw.run !== 'string') {
    return { ok: false, error: `on_status \`${status}\` of step \`${stepId}\` needs a string \`run\`` }
  }
  if (raw.then !== undefined && !isValidRecoveryThen(raw.then)) {
    return {
      ok: false,
      error: `on_status \`${status}\` of step \`${stepId}\`: then only supports "retry" (core has no other recovery action)`,
    }
  }
  if (raw.max !== undefined && !isValidRecoveryMax(raw.max)) {
    return {
      ok: false,
      error: `on_status \`${status}\` of step \`${stepId}\`: max must be a non-negative integer`,
    }
  }
  const policy: RecoveryPolicy = { run: raw.run }
  if (raw.then === 'retry') policy.then = 'retry'
  if (raw.max !== undefined) policy.max = raw.max
  return { ok: true, value: policy }
}

function parseStep(
  raw: unknown,
  index: number,
): { ok: true; value: WorkflowStep } | { ok: false; error: string } {
  if (!isPlainObject(raw)) return { ok: false, error: `step ${index + 1} must be a JSON object` }
  const label = typeof raw.id === 'string' ? raw.id : `#${index + 1}`
  for (const key of Object.keys(raw)) {
    if (!STEP_KEYS.has(key)) {
      return { ok: false, error: `unknown field \`${key}\` in step \`${label}\`` }
    }
  }
  if (typeof raw.id !== 'string') {
    return { ok: false, error: `step ${index + 1} must have a string \`id\`` }
  }
  const id = raw.id
  if (raw.request !== undefined && typeof raw.request !== 'string') {
    return { ok: false, error: `step \`${id}\` request must be a string` }
  }
  if (raw.workflow !== undefined && typeof raw.workflow !== 'string') {
    return { ok: false, error: `step \`${id}\` workflow must be a string` }
  }
  const hasRequest = raw.request !== undefined
  const hasWorkflow = raw.workflow !== undefined
  if (hasRequest && hasWorkflow) {
    return { ok: false, error: `step \`${id}\` must define exactly one of \`request\` or \`workflow\`, found both` }
  }
  if (!hasRequest && !hasWorkflow) {
    return { ok: false, error: `step \`${id}\` must define exactly one of \`request\` or \`workflow\`, found neither` }
  }

  const withMap: Record<string, JsonValue> = {}
  if (raw.with !== undefined) {
    if (!isPlainObject(raw.with)) return { ok: false, error: `step \`${id}\` with must be a JSON object` }
    for (const [key, value] of Object.entries(raw.with)) {
      if (!isJsonValue(value)) return { ok: false, error: `step \`${id}\` with.\`${key}\` must be a JSON value` }
      withMap[key] = cloneJson(value)
    }
  }

  const extract = parseExtract(raw.extract, id)
  if (!extract.ok) return extract

  const setGlobal: Record<string, JsonValue> = {}
  if (raw.set_global !== undefined) {
    if (!isPlainObject(raw.set_global)) {
      return { ok: false, error: `step \`${id}\` set_global must be a JSON object` }
    }
    for (const [key, value] of Object.entries(raw.set_global)) {
      if (!isJsonValue(value)) {
        return { ok: false, error: `step \`${id}\` set_global.\`${key}\` must be a JSON value` }
      }
      setGlobal[key] = cloneJson(value)
    }
  }

  const onStatus: Record<string, RecoveryPolicy> = {}
  if (raw.on_status !== undefined) {
    if (!isPlainObject(raw.on_status)) {
      return { ok: false, error: `step \`${id}\` on_status must be a JSON object` }
    }
    for (const [status, policy] of Object.entries(raw.on_status)) {
      if (parseStatusKey(status) === null) {
        return {
          ok: false,
          error: `on_status key \`${status}\` of step \`${id}\` must be a numeric HTTP status`,
        }
      }
      const parsed = parseRecovery(policy, status, id)
      if (!parsed.ok) return parsed
      onStatus[status] = parsed.value
    }
  }

  if (hasWorkflow && (Object.keys(extract.value).length > 0 || Object.keys(onStatus).length > 0)) {
    return {
      ok: false,
      error: `step \`${id}\` calls a workflow, so \`extract\` and \`on_status\` are not allowed`,
    }
  }

  const step: WorkflowStep = {
    id,
    with: withMap,
    extract: extract.value,
    set_global: setGlobal,
    on_status: onStatus,
  }
  if (hasRequest) step.request = raw.request as string
  if (hasWorkflow) step.workflow = raw.workflow as string
  return { ok: true, value: step }
}

/** Validates and normalizes raw workflow JSON into the manifest shape. */
export function parseWorkflow(value: unknown): ParseWorkflowResult {
  if (!isPlainObject(value)) return fail('workflow must be a JSON object')
  for (const key of Object.keys(value)) {
    if (!ROOT_KEYS.has(key)) return fail(`unknown field \`${key}\` in workflow`)
  }
  const inputs = parseInputs(value.inputs)
  if (!inputs.ok) return inputs

  const locals: Record<string, JsonValue> = {}
  if (value.locals !== undefined) {
    if (!isPlainObject(value.locals)) return fail('workflow.locals must be a JSON object')
    for (const [key, item] of Object.entries(value.locals)) {
      if (!isJsonValue(item)) return fail(`workflow.locals.\`${key}\` must be a JSON value`)
      locals[key] = cloneJson(item)
    }
  }

  if (value.steps === undefined) return fail('workflow.steps is required')
  if (!Array.isArray(value.steps)) return fail('workflow.steps must be an array')
  const steps: WorkflowStep[] = []
  for (let i = 0; i < value.steps.length; i++) {
    const parsed = parseStep(value.steps[i], i)
    if (!parsed.ok) return parsed
    steps.push(parsed.value)
  }

  const outputs: Record<string, JsonValue> = {}
  if (value.outputs !== undefined) {
    if (!isPlainObject(value.outputs)) return fail('workflow.outputs must be a JSON object')
    for (const [key, item] of Object.entries(value.outputs)) {
      if (!isJsonValue(item)) return fail(`workflow.outputs.\`${key}\` must be a JSON value`)
      outputs[key] = cloneJson(item)
    }
  }

  return {
    ok: true,
    workflow: { inputs: inputs.value, locals, steps, outputs },
  }
}

/** Serializes a workflow back to manifest JSON, omitting empty optional maps/fields. */
export function serializeWorkflow(workflow: WorkflowDef): Record<string, JsonValue> {
  const root: Record<string, JsonValue> = {}

  if (Object.keys(workflow.inputs).length > 0) {
    const inputs: Record<string, JsonValue> = {}
    for (const [name, input] of Object.entries(workflow.inputs)) {
      inputs[name] = isInputRequired(input) ? {} : { default: cloneJson(input.default as JsonValue) }
    }
    root.inputs = inputs
  }
  if (Object.keys(workflow.locals).length > 0) root.locals = cloneMap(workflow.locals)

  root.steps = workflow.steps.map((step) => {
    const out: Record<string, JsonValue> = { id: step.id }
    if (step.request !== undefined) out.request = step.request
    if (step.workflow !== undefined) out.workflow = step.workflow
    if (Object.keys(step.with).length > 0) out.with = cloneMap(step.with)
    if (Object.keys(step.extract).length > 0) {
      const extract: Record<string, JsonValue> = {}
      for (const [name, extractor] of Object.entries(step.extract)) {
        const item: Record<string, JsonValue> = { from: extractor.from }
        if (extractor.path !== undefined) item.path = extractor.path
        extract[name] = item
      }
      out.extract = extract
    }
    if (Object.keys(step.set_global).length > 0) out.set_global = cloneMap(step.set_global)
    if (Object.keys(step.on_status).length > 0) {
      const onStatus: Record<string, JsonValue> = {}
      for (const [status, policy] of Object.entries(step.on_status)) {
        const item: Record<string, JsonValue> = { run: policy.run }
        if (policy.then !== undefined) item.then = policy.then
        if (policy.max !== undefined) item.max = policy.max
        onStatus[status] = item
      }
      out.on_status = onStatus
    }
    return out
  })

  if (Object.keys(workflow.outputs).length > 0) root.outputs = cloneMap(workflow.outputs)
  return root
}
