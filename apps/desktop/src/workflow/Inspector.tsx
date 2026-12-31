import { ArrowUp, Plus, Trash2 } from 'lucide-react'
import { useMemo } from 'react'
import { FlowBadge, MethodBadge, ServiceAvatar } from '../shared/identity'
import { hueForService, serviceStyle } from '../shared/serviceStyle'
import { cn } from '../lib/cn'
import type { ServiceSummary } from '../workspace/types'
import { Combobox, type ComboOption } from './Combobox'
import {
  addRecoveryRule,
  bindingDisplay,
  bindingValidation,
  COMMON_HTTP_STATUSES,
  formatReference,
  removeRecoveryRule,
  renameRecoveryRule,
  resolveStepTarget,
  scopeOptions,
  setBinding,
  setStepTarget,
  updateRecoveryRule,
  type TargetKind,
} from './editor'
import type { WorkflowDef, WorkflowStep } from './model'
import type { WorkflowDocument, WorkflowTarget } from './types'

interface InspectorProps {
  doc: WorkflowDocument
  workflow: WorkflowDef
  catalog: readonly WorkflowTarget[]
  stepIndex: number
  step: WorkflowStep
  services: readonly ServiceSummary[]
  onEdit(next: WorkflowDef, message: string): void
}

function statusOptions(current: string): string[] {
  const all = new Set([...COMMON_HTTP_STATUSES, current])
  return [...all].sort((a, b) => Number(a) - Number(b))
}

function serviceGroupNode(service: string, services: readonly ServiceSummary[], known: boolean) {
  return (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
      <ServiceAvatar name={service} hue={hueForService(service, services, known)} size="xs" />
      <span className="mono">{service}</span>
    </span>
  )
}

interface PickerSpec {
  readonly doc: WorkflowDocument
  readonly catalog: readonly WorkflowTarget[]
  readonly services: readonly ServiceSummary[]
  readonly filter: (item: WorkflowTarget) => boolean
  readonly currentValue: string
  readonly currentResolved: boolean
  readonly brokenKind: TargetKind
  readonly brokenGroup: string
}

function serviceKnownIn(
  service: string,
  doc: WorkflowDocument,
  catalog: readonly WorkflowTarget[],
): boolean {
  return service === doc.service || catalog.some((item) => item.service === service)
}

function pickerOptions(spec: PickerSpec): ComboOption[] {
  const { doc, catalog, services, filter, currentValue, currentResolved, brokenKind, brokenGroup } =
    spec
  const groups = new Map<string, WorkflowTarget[]>()
  for (const item of catalog) {
    if (!filter(item)) continue
    const list = groups.get(item.service) ?? []
    list.push(item)
    groups.set(item.service, list)
  }
  const broken: ComboOption | null =
    currentValue !== '' && !currentResolved
      ? {
          value: currentValue,
          group: brokenGroup,
          groupNode: serviceGroupNode(
            brokenGroup,
            services,
            serviceKnownIn(brokenGroup, doc, catalog),
          ),
          label: (
            <span
              className="sref bad"
              style={serviceStyle(
                brokenGroup,
                hueForService(brokenGroup, services, serviceKnownIn(brokenGroup, doc, catalog)),
              )}
            >
              {currentValue}
            </span>
          ),
          search: currentValue,
          meta: brokenKind,
        }
      : null
  const options: ComboOption[] = []
  for (const [service, items] of groups) {
    if (broken && broken.group === service) options.push(broken)
    for (const item of items) {
      const value = formatReference(item.service, item.name, doc.service)
      options.push({
        value,
        group: item.service,
        groupNode: serviceGroupNode(item.service, services, true),
        label: (
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            {item.kind === 'request' ? <MethodBadge method={item.method} /> : <FlowBadge />}{' '}
            <span className="mono">{value}</span>
          </span>
        ),
        search: `${value} ${item.service} ${item.name} ${item.kind} ${item.method ?? 'flow'}`,
        meta: item.kind,
      })
    }
  }
  if (broken && !groups.has(broken.group)) options.push(broken)
  return options
}

export function Inspector({
  doc,
  workflow,
  catalog,
  stepIndex,
  step,
  services,
  onEdit,
}: InspectorProps) {
  const resolved = resolveStepTarget(step, doc, workflow, catalog)
  const rawReference = step.workflow !== undefined ? step.workflow : step.request ?? ''
  const validation = bindingValidation(step, stepIndex, workflow, doc, catalog)
  const scopeOptionsList = useMemo(
    () => scopeOptions(workflow, stepIndex, doc, catalog),
    [catalog, doc, stepIndex, workflow],
  )
  const bindingOptions = useMemo<ComboOption[]>(
    () =>
      scopeOptionsList.map((option) => ({
        value: option.value,
        group: option.group,
        label: <span className={cn('ref', `ref-${option.scope}`)}>{option.value}</span>,
        search: option.value,
      })),
    [scopeOptionsList],
  )
  const callsOptions = useMemo(
    () =>
      pickerOptions({
        doc,
        catalog,
        services,
        filter: (item) =>
          !(item.service === doc.service && item.kind === 'workflow' && item.name === doc.name),
        currentValue: rawReference,
        currentResolved: resolved.ok,
        brokenKind: resolved.kind,
        brokenGroup: resolved.service,
      }),
    [catalog, doc, rawReference, resolved.kind, resolved.ok, resolved.service, services],
  )

  const displayService = resolved.service
  const hue = hueForService(displayService, services, resolved.serviceKnown)

  function inferTargetKind(value: string): TargetKind {
    const matches = catalog.filter(
      (item) => formatReference(item.service, item.name, doc.service) === value,
    )
    const same = matches.find((item) => item.kind === resolved.kind)
    return same?.kind ?? matches[0]?.kind ?? resolved.kind
  }

  function commitTarget(value: string, option?: ComboOption) {
    const kind: TargetKind =
      option?.meta === 'request' || option?.meta === 'workflow'
        ? option.meta
        : inferTargetKind(value)
    if (value === rawReference && kind === resolved.kind) return
    const next = setStepTarget(workflow, stepIndex, kind, value, doc, catalog)
    onEdit(next, `${step.id} now calls ${value}.`)
  }

  function commitBinding(inputName: string, text: string) {
    const next = setBinding(workflow, stepIndex, inputName, text)
    onEdit(next, `${inputName} bound to ${text.trim() || 'nothing'}.`)
  }

  const recoveryEntries = Object.entries(step.on_status)
  const setGlobalEntries = Object.entries(step.set_global)
  const isWorkflowStep = resolved.kind === 'workflow'

  return (
    <>
      <section
        aria-label="Selected step"
        style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}
      >
        <ServiceAvatar name={displayService} hue={hue} size="lg" />
        <div>
          <h2 id="h-insp">
            Step <span className="mono">{step.id}</span>
          </h2>
          <span className="muted" style={{ fontSize: 12 }}>
            {resolved.cross ? `cross-service · ${resolved.service}` : `in ${doc.service}`}
          </span>
        </div>
      </section>

      <section aria-labelledby="h-target">
        <h3 id="h-target">Calls</h3>
        <Combobox
          id="wf-target"
          label={resolved.kind}
          ariaLabel="Calls"
          sublabel="any service"
          value={rawReference}
          placeholder={`Pick a ${resolved.kind}…`}
          options={callsOptions}
          onCommit={commitTarget}
          error={
            !resolved.ok
              ? rawReference.trim()
                ? `Unknown ${resolved.kind} "${rawReference}"`
                : 'Pick a target'
              : null
          }
        />
        <p className="muted" style={{ margin: 0, fontSize: 12 }}>
          Other services are written as <code>service:name</code>.
        </p>
      </section>

      <section aria-labelledby="h-with">
        <h3 id="h-with">with — input bindings</h3>
        {resolved.ok ? (
          <>
            <p className="muted" style={{ margin: 0, fontSize: 12, lineHeight: 1.9 }}>
              <span className="ref ref-globals">globals.</span>{' '}
              <span className="ref ref-inputs">inputs.</span>{' '}
              <span className="ref ref-locals">locals.</span>{' '}
              <span className="ref ref-steps">steps.</span> — <kbd>↑</kbd>
              <kbd>↓</kbd> move, <kbd>↵</kbd> pick.
            </p>
            {resolved.inputs.length === 0 ? (
              <span className="muted">No declared inputs.</span>
            ) : (
              resolved.inputs.map((input) => {
                const bound = Object.hasOwn(step.with, input.name)
                const sublabel =
                  input.name === 'base_url'
                    ? `default: ${resolved.service} globals`
                    : input.required
                      ? 'required'
                      : 'optional'
                const error = validation.missing.includes(input.name)
                  ? 'Missing binding — required input'
                  : validation.unknown[input.name]
                    ? 'Unknown reference'
                    : null
                return (
                  <Combobox
                    key={input.name}
                    id={`wf-bind-${stepIndex}-${input.name}`}
                    label={input.name}
                    sublabel={sublabel}
                    value={bound ? bindingDisplay(step.with[input.name]) : ''}
                    placeholder="Bind a value…"
                    options={bindingOptions}
                    onCommit={(text) => commitBinding(input.name, text)}
                    commitOnChange
                    error={error}
                  />
                )
              })
            )}
          </>
        ) : (
          <span className="muted">Fix the target to see its inputs.</span>
        )}
      </section>

      <section aria-labelledby="h-rec">
        <h3 id="h-rec">on_status — recovery</h3>
        {isWorkflowStep ? (
          <span className="muted">Nested workflow steps do not support recovery rules.</span>
        ) : (
          <>
            {recoveryEntries.length === 0 && <span className="muted">No recovery rule.</span>}
            {recoveryEntries.map(([status, policy]) => {
              const currentResolved = catalog.some((item) => {
                if (item.kind !== 'workflow') return false
                const value = formatReference(item.service, item.name, doc.service)
                return value === policy.run || `${item.service}:${item.name}` === policy.run
              })
              const runOptions = pickerOptions({
                doc,
                catalog,
                services,
                filter: (item) => item.kind === 'workflow',
                currentValue: policy.run,
                currentResolved,
                brokenKind: 'workflow',
                brokenGroup: policy.run.includes(':')
                  ? policy.run.slice(0, policy.run.indexOf(':'))
                  : doc.service,
              })
              return (
                <div key={status} style={{ display: 'grid', gap: 8 }}>
                  <div className="rule">
                    <label htmlFor={`rec-status-${stepIndex}-${status}`}>Status</label>
                    <select
                      id={`rec-status-${stepIndex}-${status}`}
                      value={status}
                      onChange={(event) => {
                        const to = event.target.value
                        const next = renameRecoveryRule(workflow, stepIndex, status, to)
                        if (next !== workflow) {
                          onEdit(next, `${step.id} recovery status ${status} → ${to}.`)
                        }
                      }}
                    >
                      {statusOptions(status).map((option) => (
                        <option key={option} value={option}>
                          {option}
                        </option>
                      ))}
                    </select>

                    <span id={`rec-then-${stepIndex}-${status}`} className="rule-label">
                      Then
                    </span>
                    <span className="mono" aria-labelledby={`rec-then-${stepIndex}-${status}`}>
                      retry
                    </span>

                    <label htmlFor={`rec-max-${stepIndex}-${status}`}>Max retries</label>
                    <input
                      id={`rec-max-${stepIndex}-${status}`}
                      type="number"
                      min={0}
                      step={1}
                      style={{ width: 76 }}
                      value={String(policy.max ?? 1)}
                      onChange={(event) => {
                        const raw = event.target.value
                        if (!/^\d+$/.test(raw)) return
                        const max = Number(raw)
                        if (max === (policy.max ?? 1)) return
                        const next = updateRecoveryRule(workflow, stepIndex, status, { max })
                        if (next !== workflow) {
                          onEdit(next, `${step.id} recovery max retries set to ${max}.`)
                        }
                      }}
                    />
                  </div>
                  <Combobox
                    id={`rec-run-${stepIndex}-${status}`}
                    label="Run"
                    sublabel="workflow"
                    value={policy.run}
                    placeholder="Pick a workflow…"
                    options={runOptions}
                    onCommit={(value) => {
                      if (value === policy.run) return
                      const next = updateRecoveryRule(workflow, stepIndex, status, { run: value })
                      onEdit(next, `${step.id} recovery on ${status} runs ${value}.`)
                    }}
                  />
                  <button
                    type="button"
                    className="btn btn-xs"
                    aria-label={`Remove recovery rule for ${status}`}
                    onClick={() =>
                      onEdit(
                        removeRecoveryRule(workflow, stepIndex, status),
                        `Removed recovery rule on ${status} from ${step.id}.`,
                      )
                    }
                  >
                    <Trash2 className="ico" aria-hidden="true" />
                  </button>
                </div>
              )
            })}
            <button
              type="button"
              className="btn"
              style={{ alignSelf: 'flex-start' }}
              onClick={() => {
                const added = addRecoveryRule(workflow, stepIndex, doc, catalog)
                if (added.workflow !== workflow) {
                  onEdit(added.workflow, `Added recovery rule on ${added.status} to ${step.id}.`)
                }
              }}
            >
              <Plus className="ico" aria-hidden="true" />
              Add rule
            </button>
            <p className="muted" style={{ margin: 0, fontSize: 12 }}>
              Recovery runs without inputs; <code>then</code> only supports <code>retry</code>.
            </p>
          </>
        )}
      </section>

      <section aria-labelledby="h-sg">
        <h3 id="h-sg">set_global</h3>
        {setGlobalEntries.length > 0 ? (
          setGlobalEntries.map(([name, value]) => (
            <span
              key={name}
              className="flag tone ref-globals"
              style={{ alignSelf: 'flex-start' }}
            >
              <ArrowUp className="ico" aria-hidden="true" />
              globals.{name} ← {bindingDisplay(value)}
            </span>
          ))
        ) : (
          <span className="muted">Does not write globals.</span>
        )}
      </section>
    </>
  )
}
