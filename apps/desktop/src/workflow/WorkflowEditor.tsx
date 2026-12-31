import { AlertTriangle, ArrowRight, Save, X } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'
import type { JsonValue } from '../request/types'
import type { WorkspaceGateway } from '../workspace/gateway'
import type { ResolvedFile } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { Inspector } from './Inspector'
import { JsonMode } from './JsonMode'
import { Pipeline } from './Pipeline'
import {
  addStep,
  catalogWithDraft,
  extractBadReferences,
  filterProblems,
} from './editor'
import { parseWorkflow, serializeWorkflow, type WorkflowDef } from './model'
import type { WorkflowDocument, WorkflowProblem } from './types'

type WorkflowFile = Extract<ResolvedFile, { kind: 'workflow' }>

interface WorkflowEditorProps {
  file: WorkflowFile
  gateway: WorkspaceGateway
  announce(message: string, busy?: boolean): void
}

type EditorMode = 'visual' | 'json'

function ErrorLine({ message }: { message: string }) {
  return (
    <p className="field-err" role="alert">
      <AlertTriangle className="ico" aria-hidden="true" />
      {message}
    </p>
  )
}

function WorkflowPath({
  serviceName,
