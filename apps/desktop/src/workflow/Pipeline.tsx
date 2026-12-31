import { Fragment, type ReactNode } from 'react'
import { AlertTriangle, ArrowRight, ArrowUp, Check, FileJson, Plus, RefreshCw, Workflow, X } from 'lucide-react'
import { FlowBadge, MethodBadge, ServiceAvatar } from '../shared/identity'
import { hueForService, serviceStyle } from '../shared/serviceStyle'
import { plural } from '../lib/plural'
import { cn } from '../lib/cn'
import type { ServiceSummary } from '../workspace/types'
import type { JsonValue } from '../request/types'
import type { Extractor, WorkflowDef, WorkflowStep } from './model'
import {
  bindingDisplay,
  bindingScope,
  bindingValidation,
  extractBadReferences,
  resolveStepTarget,
  stepProblems,
  type ResolvedTarget,
} from './editor'
import type { WorkflowDocument, WorkflowProblem, WorkflowTarget } from './types'

interface PipelineProps {
  doc: WorkflowDocument
  workflow: WorkflowDef
  catalog: readonly WorkflowTarget[]
  problems: readonly WorkflowProblem[]
  selectedStep: string | null
  services: readonly ServiceSummary[]
  onSelect(stepId: string): void
  onAddStep(): void
}

function ScopePill({ value, unknown }: { value: JsonValue; unknown?: boolean }) {
  const display = bindingDisplay(value)
  const scope = bindingScope(value)
  if (scope || unknown) {
    return (
      <span className={cn('ref', `ref-${scope ?? 'bad'}`, unknown && 'ref-bad')}>{display}</span>
    )
  }
  return <code>{display}</code>
}

function extractLabel(extractor: Extractor): string {
  return extractor.path ? `${extractor.from} ${extractor.path}` : extractor.from
}

function crossingServices(services: readonly string[], initial: string): Array<string | null> {
  const crossings: Array<string | null> = []
  let previous = initial
  services.forEach((service, index) => {
    crossings.push(index > 0 && service !== previous ? service : null)
    previous = service
  })
  return crossings
}

function StepCard({
  doc,
  workflow,
  catalog,
  problems,
  services,
  step,
  index,
  selected,
  onSelect,
}: {
  doc: WorkflowDocument
  workflow: WorkflowDef
  catalog: readonly WorkflowTarget[]
  problems: readonly WorkflowProblem[]
  services: readonly ServiceSummary[]
  step: WorkflowStep
  index: number
  selected: boolean
  onSelect(): void
}) {
  const resolved: ResolvedTarget = resolveStepTarget(step, doc, workflow, catalog)
  const serviceHue = hueForService(resolved.service, services, resolved.serviceKnown)
  const cardStyle = serviceStyle(resolved.service, serviceHue)
  const probs = stepProblems(problems, step.id, doc.service, doc.name)
  const validation = bindingValidation(step, index, workflow, doc, catalog)
  const toneClass =
    resolved.kind === 'request'
      ? `m-${(resolved.method ?? 'post').toLowerCase()}`
      : 'm-flow'
  const onStatus = Object.entries(step.on_status)
  const hasLoop = onStatus.length > 0

  const chips: ReactNode[] = []
  for (const [key, value] of Object.entries(step.with)) {
    const unknownRefs = validation.unknown[key]
    const pill = <ScopePill value={value} unknown={unknownRefs !== undefined} />
    if (unknownRefs) {
      chips.push(
        <span className="chip bad" key={`with-${key}`}>
          <X className="ico" aria-hidden="true" />
          {pill}
          <i>→</i>
          {key}
          <span className="sr-only"> (unknown reference)</span>
        </span>,
      )
    } else {
      chips.push(
        <span className="chip" key={`with-${key}`}>
          {pill}
          <i>→</i>
          {key}
        </span>,
      )
    }
  }
  for (const input of validation.missing) {
    chips.push(
      <span className="chip bad" key={`missing-${input}`}>
        <X className="ico" aria-hidden="true" />
        unbound
        <i>→</i>
        {input}
        <span className="sr-only"> (missing required binding)</span>
      </span>,
    )
  }

  const targetLabel = `${resolved.service}:${resolved.name}`

  return (
    <li className="step-wrap">
      <article
        className={cn(
          'step',
          selected && 'is-selected',
          probs.length > 0 && 'has-error',
          resolved.cross && 'is-cross',
        )}
        style={cardStyle}
        aria-labelledby={`sid-${index}`}
        onClick={(event) => {
          if ((event.target as HTMLElement).closest('button')) return
          onSelect()
        }}
      >
        <div className="step-head">
          <span className={cn('step-ico tone', toneClass)} aria-hidden="true">
            {resolved.kind === 'request' ? (
              <FileJson className="ico" />
            ) : (
              <Workflow className="ico" />
            )}
          </span>
          <div style={{ display: 'grid' }}>
            <span className="step-n">
              STEP {index + 1}
              {resolved.cross ? ' · CROSS-SERVICE' : ''}
            </span>
            <button
              type="button"
              className="step-id"
              id={`sid-${index}`}
              aria-pressed={selected}
              aria-label={`Step ${index + 1}: ${step.id}, calls ${targetLabel}${probs.length ? `, ${plural(probs.length, 'problem')}` : ''}`}
              onClick={onSelect}
            >
              {step.id}
            </button>
          </div>
          <span className="kind">
            {resolved.kind === 'request' ? <MethodBadge method={resolved.method} /> : <FlowBadge />}
            <span>{resolved.kind === 'request' ? 'request' : 'nested workflow'}</span>
            {resolved.cross ? (
              <span
                className={cn('sref', !resolved.ok && 'bad')}
                style={serviceStyle(resolved.service, serviceHue)}
              >
                {resolved.serviceKnown && (
                  <ServiceAvatar name={resolved.service} hue={serviceHue} size="xs" />
                )}
                {targetLabel}
              </span>
            ) : (
              <code className={cn(!resolved.ok && 'ref-bad')}>{resolved.name || resolved.reference}</code>
            )}
          </span>
          {probs.length > 0 && (
            <span className="pill err" style={{ marginLeft: 'auto' }}>
              <X className="ico" aria-hidden="true" />
              {plural(probs.length, 'problem')}
            </span>
          )}
        </div>

        <div className="row">
          <span className="row-label">with</span>
          {chips.length > 0 ? (
            chips
          ) : (
            <span className="muted" style={{ fontSize: 12 }}>
              —
            </span>
          )}
        </div>

        {Object.keys(step.extract).length > 0 && (
          <div className="row">
            <span className="row-label">extract</span>
            {Object.entries(step.extract).map(([name, extractor]) => (
              <span className="chip" key={name}>
                {extractLabel(extractor)}
                <i>→</i>
                <span className="ref ref-steps">{`steps.${step.id}.${name}`}</span>
              </span>
            ))}
          </div>
        )}

        {Object.keys(step.set_global).length > 0 && (
          <div className="row">
            <span className="row-label">set_global</span>
            {Object.entries(step.set_global).map(([name, value]) => (
              <span className="flag tone ref-globals" key={name}>
                <ArrowUp className="ico" aria-hidden="true" />
                globals.{name} ← {bindingDisplay(value)}
              </span>
            ))}
          </div>
        )}

        {onStatus.length > 0 && (
          <div className="row">
            <span className="row-label">on_status</span>
            {onStatus.map(([status, policy]) => (
              <span className="chip" key={status}>
                <span className="pill warn">
                  <AlertTriangle className="ico" aria-hidden="true" />
                  {status}
                </span>
                <i>→</i>
                run {policy.run}
                <i>→</i>
                {policy.then ?? 'retry'} ×{policy.max ?? 1}
              </span>
            ))}
          </div>
        )}
      </article>
      <div className="loop-col">
        {hasLoop && (
          <>
            <svg
              className="loop-svg"
              aria-hidden="true"
              viewBox="0 0 64 100"
              preserveAspectRatio="none"
            >
              <defs>
                <marker
                  id={`lp-arr-${index}`}
                  viewBox="0 0 10 10"
                  refX="6"
                  refY="5"
                  markerWidth="7"
                  markerHeight="7"
                  orient="auto-start-reverse"
                >
                  <path d="M0 0 10 5 0 10z" />
                </marker>
              </defs>
              <path
                className="lp"
                d="M0 78 C 60 78, 60 22, 6 22"
                markerEnd={`url(#lp-arr-${index})`}
              />
            </svg>
            <div className="loop-label">
              {onStatus.map(([status, policy]) => (
                <div className="loop-rule" key={status}>
                  <b>
                    <AlertTriangle className="ico" aria-hidden="true" />
                    on {status}
                  </b>
                  <span>
                    <ArrowRight className="ico" aria-hidden="true" />
                    run {policy.run}
                  </span>
                  <span>
                    <RefreshCw className="ico" aria-hidden="true" />
                    {policy.then ?? 'retry'} ×{policy.max ?? 1}
                  </span>
                </div>
              ))}
            </div>
          </>
        )}
      </div>
    </li>
  )
}

export function Pipeline({
  doc,
  workflow,
  catalog,
  problems,
  selectedStep,
  services,
  onSelect,
  onAddStep,
}: PipelineProps) {
  const currentHue = hueForService(doc.service, services, true)
  const inputNames = Object.keys(workflow.inputs)
  const localNames = Object.keys(workflow.locals)
  const outputEntries = Object.entries(workflow.outputs)
  const badRefs = new Set(extractBadReferences(problems))
  const crossings = crossingServices(
    workflow.steps.map((step) => resolveStepTarget(step, doc, workflow, catalog).service),
    doc.service,
  )

  return (
    <div className="pipeline">
      <div className="io">
        <span className="chip">
          <i>inputs</i>
          {inputNames.length > 0
            ? inputNames.map((name) => (
                <span key={name} className="ref ref-inputs">{`inputs.${name}`}</span>
              ))
            : 'none'}
        </span>
        <span className="chip">
          <i>locals</i>
          {localNames.length > 0 ? localNames.join(', ') : 'none'}
        </span>
        <span className="chip">
          <i>runs in</i>
          <span className="svc-tag" style={serviceStyle(doc.service, currentHue)}>
            <ServiceAvatar name={doc.service} hue={currentHue} size="xs" />
            {doc.service}
          </span>
        </span>
      </div>

      <h2 className="sr-only">Steps</h2>
      <ol className="steps">
        {workflow.steps.map((step, index) => {
          const crossService = crossings[index]
          return (
            <Fragment key={`wrap-${index}-${step.id}`}>
              {index > 0 && (
                <li className="connector">
                  {crossService && (
                    <span className="cross">
                      <ArrowRight className="ico" aria-hidden="true" />
                      crosses into {crossService}
                    </span>
                  )}
                </li>
              )}
              <StepCard
                doc={doc}
                workflow={workflow}
                catalog={catalog}
                problems={problems}
                services={services}
                step={step}
                index={index}
                selected={selectedStep === step.id}
                onSelect={() => onSelect(step.id)}
              />
            </Fragment>
          )
        })}
        <Fragment>
          <li className="connector" aria-hidden="true" />
          <li className="step-wrap">
            <div
              className="step"
              style={{ cursor: 'default', background: 'var(--bg-2)' }}
            >
              <div className="step-head">
                <span className="step-ico tone ok" aria-hidden="true">
                  <Check className="ico" />
                </span>
                <h3>Outputs</h3>
                <span className="muted" style={{ fontSize: 12 }}>
                  printed as JSON after the run
                </span>
              </div>
              <div className="row">
                {outputEntries.length > 0 ? (
                  outputEntries.map(([name, value]) => (
                    <span className="chip" key={name}>
                      <ScopePill value={value} unknown={badRefs.has(bindingDisplay(value))} />
                      <i>→</i>
                      {name}
                    </span>
                  ))
                ) : (
                  <span className="muted" style={{ fontSize: 12 }}>—</span>
                )}
              </div>
            </div>
            <div className="loop-col" />
          </li>
        </Fragment>
      </ol>

      <button type="button" className="btn add-step" onClick={onAddStep}>
        <Plus className="ico" aria-hidden="true" />
        Add step
      </button>
    </div>
  )
}
