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
