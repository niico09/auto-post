import type { JsonValue } from '../request/types'
import {
  isInputRequired,
  isValidRecoveryMax,
  isValidRecoveryThen,
  type RecoveryPolicy,
  type WorkflowDef,
  type WorkflowStep,
} from './model'
import type { WorkflowDocument, WorkflowInput, WorkflowProblem, WorkflowTarget } from './types'

export type TargetKind = 'request' | 'workflow'
export type ScopeName = 'globals' | 'inputs' | 'locals' | 'steps'

/** Common HTTP statuses offered by editors and recovery defaults. */
export const COMMON_HTTP_STATUSES = [
  '401',
  '403',
  '429',
  '500',
  '502',
  '503',
  '504',
  '400',
  '404',
  '409',
  '422',
] as const

export interface ResolvedTarget {
  readonly reference: string
  readonly service: string
  readonly name: string
  readonly cross: boolean
  readonly kind: TargetKind
  readonly serviceKnown: boolean
  readonly target: WorkflowTarget | null
  readonly ok: boolean
  readonly method: string | null
  readonly inputs: readonly WorkflowInput[]
  readonly outputs: readonly string[]
}

export interface ScopeOption {
  readonly group: string
  readonly value: string
  readonly scope: ScopeName
}

/** Splits `service:name` on the first `:`; unqualified refs use the current service. */
export function splitReference(reference: string, currentService: string): { service: string; name: string } {
  const colon = reference.indexOf(':')
  if (colon < 0) return { service: currentService, name: reference }
  return { service: reference.slice(0, colon), name: reference.slice(colon + 1) }
}

/** Cross-service references are written `service:name`; local ones keep the short name. */
export function formatReference(service: string, name: string, currentService: string): string {
  return service === currentService ? name : `${service}:${name}`
}

/**
 * Catalog with the current workflow replaced by the live draft so scope options
 * reflect edits before the workspace reloads.
 */
export function catalogWithDraft(doc: WorkflowDocument, workflow: WorkflowDef): WorkflowTarget[] {
  const live: WorkflowTarget = {
    service: doc.service,
    kind: 'workflow',
    name: doc.name,
    method: null,
    inputs: Object.entries(workflow.inputs).map(([name, input]) => ({
      name,
      required: isInputRequired(input),
    })),
    outputs: Object.keys(workflow.outputs),
  }
  let replaced = false
  const catalog = doc.catalog.map((item) => {
    if (item.service === doc.service && item.kind === 'workflow' && item.name === doc.name) {
      replaced = true
      return live
    }
    return item
  })
  if (!replaced) catalog.push(live)
  return catalog
}

/** Catalog with the live draft substituted when the caller did not pass one. */
export function effectiveCatalog(
  doc: WorkflowDocument,
  workflow: WorkflowDef,
  catalog?: readonly WorkflowTarget[],
): readonly WorkflowTarget[] {
  return catalog ?? catalogWithDraft(doc, workflow)
}

export function resolveTarget(
  reference: string,
  kind: TargetKind,
  currentService: string,
  catalog: readonly WorkflowTarget[],
): ResolvedTarget {
  const { service, name } = splitReference(reference, currentService)
  const target =
    catalog.find((item) => item.kind === kind && item.service === service && item.name === name) ?? null
  const serviceKnown = service === currentService || catalog.some((item) => item.service === service)
  return {
    reference,
    service,
    name,
    cross: service !== currentService,
    kind,
    serviceKnown,
    target,
    ok: target !== null,
    method: target?.method ?? null,
    inputs: target?.inputs ?? [],
    outputs: target?.outputs ?? [],
  }
}

function stepReference(step: WorkflowStep): { kind: TargetKind; reference: string } {
  return step.workflow !== undefined
    ? { kind: 'workflow', reference: step.workflow }
    : { kind: 'request', reference: step.request ?? '' }
}

/** Resolves a step target against the catalog with the live workflow substituted. */
export function resolveStepTarget(
  step: WorkflowStep,
  doc: WorkflowDocument,
  workflow: WorkflowDef,
  catalog?: readonly WorkflowTarget[],
): ResolvedTarget {
  const { kind, reference } = stepReference(step)
  return resolveTarget(reference, kind, doc.service, effectiveCatalog(doc, workflow, catalog))
}

function stepOutputs(step: WorkflowStep, doc: WorkflowDocument, catalog: readonly WorkflowTarget[]): string[] {
  const { kind, reference } = stepReference(step)
  const resolved = resolveTarget(reference, kind, doc.service, catalog)
  const declared = resolved.ok ? resolved.outputs : []
  if (kind === 'workflow') return [...declared]
  return [...new Set([...declared, ...Object.keys(step.extract)])]
}

/** Scope values visible to a step: globals, workflow inputs/locals and earlier step outputs. */
export function scopeOptions(
  workflow: WorkflowDef,
  stepIndex: number,
  doc: WorkflowDocument,
  catalog: readonly WorkflowTarget[] = catalogWithDraft(doc, workflow),
): ScopeOption[] {
  const options: ScopeOption[] = []
  for (const name of doc.globals) {
    options.push({ group: 'globals', value: `globals.${name}`, scope: 'globals' })
  }
  for (const name of Object.keys(workflow.inputs)) {
    options.push({ group: 'inputs', value: `inputs.${name}`, scope: 'inputs' })
  }
  for (const name of Object.keys(workflow.locals)) {
    options.push({ group: 'locals', value: `locals.${name}`, scope: 'locals' })
  }
  const earlier = workflow.steps.slice(0, Math.max(0, stepIndex))
  for (const step of earlier) {
    for (const output of stepOutputs(step, doc, catalog)) {
      options.push({
        group: `steps.${step.id}`,
        value: `steps.${step.id}.${output}`,
        scope: 'steps',
      })
    }
  }
  return options
}

const SCOPE_PATH = '(?:globals|inputs|locals|steps)\\.[A-Za-z0-9_-]+(?:\\.[A-Za-z0-9_-]+|\\[\\d+\\])*'
const WHOLE_PLACEHOLDER = new RegExp(`^\\{\\{\\s*(${SCOPE_PATH})\\s*\\}\\}$`)
const BARE_SCOPE_PATH = new RegExp(`^${SCOPE_PATH}$`)
const TEMPLATE_EXPR = /\{\{\s*([^{}]*?)\s*\}\}/g
const SCOPE_PREFIX = /^(globals|inputs|locals|steps)\./

function scopeOfExpression(expression: string): ScopeName | null {
  const match = SCOPE_PREFIX.exec(expression)
  if (!match || !BARE_SCOPE_PATH.test(expression)) return null
  return match[1] as ScopeName
}

/** Whole-placeholder scope reference expression, e.g. `globals.username`. */
export function scopeRefOf(value: JsonValue): string | null {
  if (typeof value !== 'string') return null
  const match = WHOLE_PLACEHOLDER.exec(value)
  return match ? match[1] : null
}

export function bindingScope(value: JsonValue): ScopeName | null {
  const ref = scopeRefOf(value)
  if (ref) return scopeOfExpression(ref)
  if (typeof value === 'string' && BARE_SCOPE_PATH.test(value)) {
    return scopeOfExpression(value)
  }
  return null
}

/** Display text for a binding: whole scope placeholders lose their braces. */
export function bindingDisplay(value: JsonValue): string {
  const ref = scopeRefOf(value)
  if (ref) return ref
  if (typeof value === 'string') return value
  return JSON.stringify(value)
}

/** Converts binding input text back to a manifest value, wrapping scope paths in `{{...}}`. */
export function bindingValue(text: string): string {
  const trimmed = text.trim()
  if (!trimmed) return ''
  if (BARE_SCOPE_PATH.test(trimmed)) return `{{${trimmed}}}`
  return text
}

function optionMatchesExpression(expression: string, options: readonly ScopeOption[]): boolean {
  if (!BARE_SCOPE_PATH.test(expression)) return false
  return options.some(
    (option) =>
      expression === option.value ||
      expression.startsWith(`${option.value}.`) ||
      expression.startsWith(`${option.value}[`),
  )
}

/** Unknown scope references inside a binding value (strings can hold mixed literals/templates). */
export function bindingUnknownReferences(value: JsonValue, options: readonly ScopeOption[]): string[] {
  if (typeof value !== 'string') return []
  const unknown: string[] = []
  for (const match of value.matchAll(TEMPLATE_EXPR)) {
    const expression = match[1].trim()
    if (!expression) {
      unknown.push(match[0])
      continue
    }
    if (!optionMatchesExpression(expression, options)) unknown.push(expression)
  }
  return unknown
}

export interface BindingValidation {
  readonly missing: string[]
  readonly unknown: Record<string, string[]>
}

export function bindingValidation(
  step: WorkflowStep,
  stepIndex: number,
  workflow: WorkflowDef,
  doc: WorkflowDocument,
  catalog?: readonly WorkflowTarget[],
): BindingValidation {
  const effective = effectiveCatalog(doc, workflow, catalog)
  const resolved = resolveStepTarget(step, doc, workflow, effective)
  const options = scopeOptions(workflow, stepIndex, doc, effective)
  const missing = resolved.ok
    ? resolved.inputs
        .filter((input) => input.required && !Object.hasOwn(step.with, input.name))
        .map((input) => input.name)
    : []
  const unknown: Record<string, string[]> = {}
  for (const [input, value] of Object.entries(step.with)) {
    const refs = bindingUnknownReferences(value, options)
    if (refs.length > 0) unknown[input] = refs
  }
  return { missing, unknown }
}

function replaceStep(workflow: WorkflowDef, stepIndex: number, step: WorkflowStep): WorkflowDef {
  return {
    ...workflow,
    steps: workflow.steps.map((item, index) => (index === stepIndex ? step : item)),
  }
}

/** Changes a step target, clearing workflow-incompatible fields and stale bindings. */
export function setStepTarget(
  workflow: WorkflowDef,
  stepIndex: number,
  kind: TargetKind,
  reference: string,
  doc: WorkflowDocument,
  catalog?: readonly WorkflowTarget[],
): WorkflowDef {
  const step = workflow.steps[stepIndex]
  if (!step) return workflow
  const next: WorkflowStep = {
    id: step.id,
    with: { ...step.with },
    extract: { ...step.extract },
    set_global: { ...step.set_global },
    on_status: { ...step.on_status },
  }
  if (kind === 'request') {
    next.request = reference
  } else {
    next.workflow = reference
    next.extract = {}
    next.on_status = {}
  }
  const effective = effectiveCatalog(doc, workflow, catalog)
  const resolved = resolveTarget(reference, kind, doc.service, effective)
  if (resolved.ok) {
    const declared = new Set(resolved.inputs.map((input) => input.name))
    const filtered: Record<string, JsonValue> = {}
    for (const [key, value] of Object.entries(next.with)) {
      if (declared.has(key)) filtered[key] = value
    }
    next.with = filtered
  }
  return replaceStep(workflow, stepIndex, next)
}

/** Edits one input binding; empty text removes it. */
export function setBinding(
  workflow: WorkflowDef,
  stepIndex: number,
  input: string,
  displayText: string,
): WorkflowDef {
  const step = workflow.steps[stepIndex]
  if (!step) return workflow
  const value = bindingValue(displayText)
  const withMap = { ...step.with }
  if (value === '') delete withMap[input]
  else withMap[input] = value
  return replaceStep(workflow, stepIndex, { ...step, with: withMap })
}

export function removeBinding(workflow: WorkflowDef, stepIndex: number, input: string): WorkflowDef {
  const step = workflow.steps[stepIndex]
  if (!step) return workflow
  const withMap = { ...step.with }
  delete withMap[input]
  return replaceStep(workflow, stepIndex, { ...step, with: withMap })
}

function nextRecoveryStatus(existing: Record<string, RecoveryPolicy>): string {
  for (const status of COMMON_HTTP_STATUSES) {
    if (!Object.hasOwn(existing, status)) return status
  }
  for (let status = 400; status <= 599; status++) {
    const key = String(status)
    if (!Object.hasOwn(existing, key)) return key
  }
  return '401'
}

function defaultRecoveryRun(
  doc: WorkflowDocument,
  catalog: readonly WorkflowTarget[],
): string {
  const currentKey = `${doc.service}:${doc.name}`
  const target = catalog.find(
    (item) => item.kind === 'workflow' && `${item.service}:${item.name}` !== currentKey,
  )
  return target ? formatReference(target.service, target.name, doc.service) : ''
}

/** Adds a recovery policy with a free status key and a valid workflow default. */
export function addRecoveryRule(
  workflow: WorkflowDef,
  stepIndex: number,
  doc: WorkflowDocument,
  catalog?: readonly WorkflowTarget[],
): { workflow: WorkflowDef; status: string } {
  const step = workflow.steps[stepIndex]
  if (!step) return { workflow, status: '401' }
  const existing = step.on_status
  const status = nextRecoveryStatus(existing)
  const run = defaultRecoveryRun(doc, effectiveCatalog(doc, workflow, catalog))
  const next = replaceStep(workflow, stepIndex, {
    ...step,
    on_status: { ...existing, [status]: { run, then: 'retry', max: 1 } },
  })
  return { workflow: next, status }
}

export function updateRecoveryRule(
  workflow: WorkflowDef,
  stepIndex: number,
  status: string,
  patch: Partial<RecoveryPolicy>,
): WorkflowDef {
  const step = workflow.steps[stepIndex]
  const current = step?.on_status[status]
  if (!step || !current) return workflow
  if (patch.max !== undefined && !isValidRecoveryMax(patch.max)) return workflow
  if (patch.then !== undefined && !isValidRecoveryThen(patch.then)) return workflow
  const then = patch.then ?? current.then
  const max = patch.max ?? current.max
  const nextPolicy: RecoveryPolicy = {
    run: patch.run ?? current.run,
    ...(then ? { then } : {}),
    ...(max !== undefined ? { max } : {}),
  }
  return replaceStep(workflow, stepIndex, {
    ...step,
    on_status: { ...step.on_status, [status]: nextPolicy },
  })
}

export function renameRecoveryRule(
  workflow: WorkflowDef,
  stepIndex: number,
  from: string,
  to: string,
): WorkflowDef {
  const step = workflow.steps[stepIndex]
  if (!step || !step.on_status[from] || from === to) return workflow
  if (!/^\d+$/.test(to)) return workflow
  const numeric = Number(to)
  if (!Number.isInteger(numeric) || numeric < 0 || numeric > 65535) return workflow
  if (Object.hasOwn(step.on_status, to)) return workflow
  const next: Record<string, RecoveryPolicy> = {}
  for (const [status, policy] of Object.entries(step.on_status)) {
    next[status === from ? to : status] = policy
  }
  return replaceStep(workflow, stepIndex, { ...step, on_status: next })
}

export function removeRecoveryRule(workflow: WorkflowDef, stepIndex: number, status: string): WorkflowDef {
  const step = workflow.steps[stepIndex]
  if (!step || !Object.hasOwn(step.on_status, status)) return workflow
  const next = { ...step.on_status }
  delete next[status]
  return replaceStep(workflow, stepIndex, { ...step, on_status: next })
}

/** Appends a step with a unique `stepN` id and a local default target. */
export function addStep(
  workflow: WorkflowDef,
  doc: WorkflowDocument,
  catalog?: readonly WorkflowTarget[],
): { workflow: WorkflowDef; stepId: string; index: number } {
  const ids = new Set(workflow.steps.map((step) => step.id))
  let count = 1
  while (ids.has(`step${count}`)) count += 1
  const stepId = `step${count}`
  const effective = effectiveCatalog(doc, workflow, catalog)
  const localRequest = effective.find((item) => item.service === doc.service && item.kind === 'request')
  const localWorkflow = effective.find(
    (item) =>
      item.service === doc.service &&
      item.kind === 'workflow' &&
      item.name !== doc.name,
  )
  const step: WorkflowStep = {
    id: stepId,
    ...(localRequest
      ? { request: formatReference(localRequest.service, localRequest.name, doc.service) }
      : localWorkflow
        ? { workflow: formatReference(localWorkflow.service, localWorkflow.name, doc.service) }
        : { request: '' }),
    with: {},
    extract: {},
    set_global: {},
    on_status: {},
  }
  const index = workflow.steps.length
  return {
    workflow: { ...workflow, steps: [...workflow.steps, step] },
    stepId,
    index,
  }
}

/**
 * Keeps problems owned by the current service/workflow (service-level problems
 * included) plus cross-service problems whose structured reference targets the
 * edited workflow, so neighbour breakage introduced by the candidate stays
 * visible in this editor.
 */
export function filterProblems(
  problems: readonly WorkflowProblem[],
  service: string,
  workflow: string,
): WorkflowProblem[] {
  const qualified = `${service}:${workflow}`
  const targetRefs = new Set([workflow, qualified])
  return problems.filter((problem) => {
    if (problem.kind === 'cycle') {
      if (!problem.cycle) {
        return problem.service === service && problem.workflow === workflow
      }
      return problem.cycle.some((member) => member === workflow || member === qualified)
    }
    if (problem.service === service) {
      if (problem.workflow === workflow || problem.workflow === null) return true
      return problem.reference !== null && targetRefs.has(problem.reference)
    }
    return problem.reference !== null && problem.reference === qualified
  })
}

/** Problems owned by one step of the edited workflow (external cascades excluded). */
export function stepProblems(
  problems: readonly WorkflowProblem[],
  stepId: string,
  service: string,
  workflow: string,
): WorkflowProblem[] {
  return problems.filter(
    (problem) =>
      problem.service === service && problem.workflow === workflow && problem.step === stepId,
  )
}

function addUnique(list: string[], value: string) {
  if (value && !list.includes(value)) list.push(value)
}

/** Broken references reported by the engine, for JSON highlighting. */
export function extractBadReferences(problems: readonly WorkflowProblem[]): string[] {
  const refs: string[] = []
  for (const problem of problems) {
    if (problem.step === null) continue
    addUnique(refs, problem.reference ?? '')
  }
  return refs
}
