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
