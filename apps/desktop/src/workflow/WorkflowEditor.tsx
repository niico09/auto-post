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
  hue,
  workflowName,
}: {
  serviceName: string
  hue?: number
  workflowName: string
}) {
  return (
    <span className="path">
      <span className="svc-tag" style={serviceStyle(serviceName, hue)}>
        <ServiceAvatar name={serviceName} hue={hue} size="xs" />
        {serviceName}
      </span>
      <span>/ workflows/{workflowName}.json</span>
    </span>
  )
}

export function WorkflowEditor({ file, gateway, announce }: WorkflowEditorProps) {
  const { state, dispatch, revalidate } = useWorkspace()
  const workspacePath = state.workspace?.path ?? null
  const service = file.service
  const fileName = file.entry.file
  const entryName = file.entry.name

  const [doc, setDoc] = useState<WorkflowDocument | null>(null)
  const [workflow, setWorkflow] = useState<WorkflowDef | null>(null)
  const [jsonText, setJsonText] = useState('')
  const [jsonValue, setJsonValue] = useState<JsonValue | null>(null)
  const [parseError, setParseError] = useState<string | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [formError, setFormError] = useState<string | null>(null)
  const [validationError, setValidationError] = useState<string | null>(null)
  const [engineProblems, setEngineProblems] = useState<WorkflowProblem[]>([])
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [mode, setMode] = useState<EditorMode>('visual')
  const [selectedStep, setSelectedStep] = useState<string | null>(null)

  const validationSeq = useRef(0)
  const aliveRef = useRef(true)
  const draftSeq = useRef(0)
  const latestDraftRef = useRef<JsonValue | null>(null)
  const invalidDraftRef = useRef(false)

  const runValidation = useCallback(
    async (serviceName: string, workflowName: string, candidate: JsonValue) => {
      const seq = ++validationSeq.current
      try {
        const problems = await gateway.validateWorkflow(
          service.dir,
          fileName,
          workspacePath,
          candidate,
        )
        if (!aliveRef.current || seq !== validationSeq.current) return
        setEngineProblems(filterProblems(problems, serviceName, workflowName))
        setValidationError(null)
      } catch (err) {
        if (!aliveRef.current || seq !== validationSeq.current) return
        setValidationError(String(err))
      }
    },
    [gateway, service.dir, fileName, workspacePath],
  )

  useEffect(() => {
    aliveRef.current = true
    let cancelled = false
    validationSeq.current += 1

    void gateway
      .readWorkflow(service.dir, fileName, workspacePath)
      .then((loaded) => {
        if (cancelled) return
        setDoc(loaded)
        setJsonText(JSON.stringify(loaded.workflow, null, 2))
        const parsed = parseWorkflow(loaded.workflow)
        if (parsed.ok) {
          setWorkflow(parsed.workflow)
          setJsonValue(loaded.workflow)
          draftSeq.current += 1
          latestDraftRef.current = loaded.workflow
          invalidDraftRef.current = false
          setSelectedStep(parsed.workflow.steps[0]?.id ?? null)
          void runValidation(loaded.service, loaded.name, loaded.workflow)
        } else {
          latestDraftRef.current = null
          invalidDraftRef.current = true
          setParseError(parsed.error)
        }
        setLoading(false)
      })
      .catch((err: unknown) => {
        if (cancelled) return
        setLoadError(String(err))
        setLoading(false)
      })

    return () => {
      cancelled = true
      aliveRef.current = false
      validationSeq.current += 1
    }
  }, [gateway, service.dir, fileName, workspacePath, runValidation])

  const applyVisualEdit = useCallback(
    (next: WorkflowDef, message: string) => {
      // Never overwrite an invalid JSON draft with a stale visual model.
      if (!doc || parseError) return
      const serialized = serializeWorkflow(next)
      draftSeq.current += 1
      latestDraftRef.current = serialized
      invalidDraftRef.current = false
      setWorkflow(next)
      setJsonText(JSON.stringify(serialized, null, 2))
      setJsonValue(serialized)
      setParseError(null)
      setFormError(null)
      announce(message)
      void runValidation(doc.service, doc.name, serialized)
    },
    [announce, doc, parseError, runValidation],
  )

  const handleJsonChange = useCallback(
    (text: string) => {
      draftSeq.current += 1
      setJsonText(text)
      setFormError(null)
      if (!doc) return
      let parsedRaw: unknown
      try {
        parsedRaw = JSON.parse(text)
      } catch (err) {
        invalidDraftRef.current = true
        latestDraftRef.current = null
        setParseError(
          `Workflow JSON is not valid JSON: ${err instanceof Error ? err.message : String(err)}`,
        )
        setJsonValue(null)
        return
      }
      const parsed = parseWorkflow(parsedRaw)
      if (!parsed.ok) {
        invalidDraftRef.current = true
        latestDraftRef.current = null
        setParseError(parsed.error)
        setJsonValue(null)
        return
      }
      invalidDraftRef.current = false
      latestDraftRef.current = parsedRaw as JsonValue
      setParseError(null)
      setWorkflow(parsed.workflow)
      setJsonValue(parsedRaw as JsonValue)
      setSelectedStep((current) =>
        current && parsed.workflow.steps.some((step) => step.id === current)
          ? current
          : parsed.workflow.steps[0]?.id ?? null,
      )
      announce('Updated workflow JSON.')
      void runValidation(doc.service, doc.name, parsedRaw as JsonValue)
    },
    [announce, doc, runValidation],
  )

  const save = useCallback(async () => {
    if (!doc || !workflow || saving) return
    if (parseError) {
      const message = `Cannot save: ${parseError}`
      setFormError(message)
      announce(message)
      return
    }
    let candidate: JsonValue
    if (mode === 'json') {
      if (jsonValue === null) {
        const message = 'Cannot save: the workflow JSON is not valid.'
        setFormError(message)
        announce(message)
        return
      }
      candidate = jsonValue
    } else {
      candidate = serializeWorkflow(workflow)
    }
    setFormError(null)
    setSaving(true)
    const saveSeq = draftSeq.current
    validationSeq.current += 1
    try {
      const saved = await gateway.saveWorkflow(service.dir, fileName, workspacePath, candidate)
      if (!aliveRef.current) return
      if (draftSeq.current === saveSeq) {
        setDoc(saved)
        setJsonText(JSON.stringify(saved.workflow, null, 2))
        const parsed = parseWorkflow(saved.workflow)
        if (parsed.ok) {
          setWorkflow(parsed.workflow)
          setJsonValue(saved.workflow)
          setParseError(null)
          latestDraftRef.current = saved.workflow
          invalidDraftRef.current = false
          setSelectedStep((current) =>
            current && parsed.workflow.steps.some((step) => step.id === current)
              ? current
              : parsed.workflow.steps[0]?.id ?? null,
          )
        } else {
          setWorkflow(null)
          setJsonValue(null)
          latestDraftRef.current = null
          invalidDraftRef.current = true
          setParseError(parsed.error)
        }
      } else {
        // A newer edit was made while the save was in flight: keep the draft
        // and only refresh workspace metadata (catalog/globals).
        setDoc((current) =>
          current ? { ...current, catalog: saved.catalog, globals: saved.globals } : saved,
        )
      }
      announce(`Saved ${saved.name}.`)
      toast.success(`Saved ${saved.name}`)
      await revalidate()
    } catch (err) {
      const message = String(err)
      setFormError(message)
      toast.error('Could not save workflow', { description: message })
      announce(`Save failed: ${message}`)
    } finally {
      if (aliveRef.current) {
        const latest = latestDraftRef.current
        if (!invalidDraftRef.current && latest !== null) {
          void runValidation(doc.service, doc.name, latest)
        }
      }
      setSaving(false)
    }
  }, [
    announce,
    doc,
    fileName,
    gateway,
    jsonValue,
    mode,
    parseError,
    revalidate,
    runValidation,
    saving,
    service.dir,
    workflow,
    workspacePath,
  ])

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey)) return
      if (event.key.toLowerCase() === 's') {
        event.preventDefault()
        void save()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [save])

  const effectiveCatalog = useMemo(
    () => (doc && workflow ? catalogWithDraft(doc, workflow) : []),
    [doc, workflow],
  )
  const badReferences = useMemo(() => extractBadReferences(engineProblems), [engineProblems])

  if (loading) {
    return (
      <section className="view enter" aria-labelledby="wf-h">
        <div className="view-head">
          <ServiceAvatar name={service.name} hue={service.hue} size="lg" />
          <div>
            <h1 id="wf-h" tabIndex={-1} className="mono">
              {entryName}
            </h1>
            <WorkflowPath
              serviceName={service.name}
              hue={service.hue}
              workflowName={entryName}
            />
          </div>
        </div>
        <div className="panel">
          <div className="empty">Loading workflow…</div>
        </div>
      </section>
    )
  }

  if (loadError || !doc) {
    return (
      <section className="view enter" aria-labelledby="wf-h">
        <div className="view-head">
          <ServiceAvatar name={service.name} hue={service.hue} size="lg" />
          <div>
            <h1 id="wf-h" tabIndex={-1} className="mono">
              {entryName}
            </h1>
            <WorkflowPath
              serviceName={service.name}
              hue={service.hue}
              workflowName={entryName}
            />
          </div>
        </div>
        <div className="panel">
          <div className="panel-body">
            <ErrorLine message={loadError ?? 'The workflow file could not be loaded.'} />
          </div>
        </div>
      </section>
    )
  }

  const selectedIndex =
    workflow && selectedStep
      ? workflow.steps.findIndex((step) => step.id === selectedStep)
      : -1
  const selected =
    workflow && selectedIndex >= 0 ? workflow.steps[selectedIndex] : undefined

  return (
    <section className="view enter" aria-labelledby="wf-h">
      <div className="view-head">
        <ServiceAvatar name={service.name} hue={service.hue} size="lg" />
        <div>
          <h1 id="wf-h" tabIndex={-1} className="mono">
            {doc.name}
          </h1>
          <WorkflowPath serviceName={service.name} hue={service.hue} workflowName={doc.name} />
        </div>
        <div className="seg" role="group" aria-label="Editor mode">
          <button
            type="button"
            aria-pressed={mode === 'visual'}
            disabled={parseError !== null}
            onClick={() => setMode('visual')}
          >
            Visual
          </button>
          <button
            type="button"
            aria-pressed={mode === 'json'}
            onClick={() => setMode('json')}
          >
            JSON
          </button>
        </div>
        <div className="actions">
          <button
            type="button"
            className="btn"
            aria-keyshortcuts="Control+S"
            disabled={saving}
            onClick={() => void save()}
          >
            <Save className="ico" aria-hidden="true" />
            {saving ? 'Saving…' : 'Save'} <kbd>Ctrl S</kbd>
          </button>
        </div>
      </div>

      {engineProblems.length > 0 && (
        <div className="gate" role="alert">
          <span className="gate-ico tone err" aria-hidden="true">
            <X className="ico" />
          </span>
          <span>
            <b>Run blocked.</b>{' '}
            {`${doc.name} has ${engineProblems.length} validation problem${engineProblems.length === 1 ? '' : 's'}, including cross-service references. Fix them before running.`}
          </span>
          <button
            type="button"
            className="btn"
            style={{ marginLeft: 'auto' }}
            onClick={() => dispatch({ type: 'viewChanged', view: 'problems' })}
          >
            View problems
            <ArrowRight className="ico" aria-hidden="true" />
          </button>
        </div>
      )}

      {parseError && <ErrorLine message={parseError} />}
      {validationError && <ErrorLine message={validationError} />}
      {formError && <ErrorLine message={formError} />}

      <div className="wf-grid">
        <div className={mode === 'visual' ? 'panel canvas' : 'panel wf-json'}>
          {mode === 'visual' ? (
            workflow ? (
              <Pipeline
                doc={doc}
                workflow={workflow}
                catalog={effectiveCatalog}
                problems={engineProblems}
                selectedStep={selectedStep}
                services={state.services}
                onSelect={setSelectedStep}
                onAddStep={() => {
                  const added = addStep(workflow, doc, effectiveCatalog)
                  applyVisualEdit(added.workflow, `Added step ${added.stepId}.`)
                  setSelectedStep(added.stepId)
                }}
              />
            ) : (
              <div className="empty">
                <span>Fix the workflow JSON to use the visual editor.</span>
              </div>
            )
          ) : (
            <JsonMode
              value={jsonText}
              onChange={handleJsonChange}
              badReferences={badReferences}
              problems={engineProblems}
            />
          )}
        </div>
        <aside className="panel insp" aria-label="Step inspector">
          {parseError ? (
            <div className="empty">
              <span>Fix the workflow JSON to use the inspector.</span>
            </div>
          ) : workflow && selected && selectedIndex >= 0 ? (
            <Inspector
              doc={doc}
              workflow={workflow}
              catalog={effectiveCatalog}
              stepIndex={selectedIndex}
              step={selected}
              services={state.services}
              onEdit={applyVisualEdit}
            />
          ) : (
            <div className="empty">
              <span>Select a step to inspect it.</span>
            </div>
          )}
        </aside>
      </div>
    </section>
  )
}
