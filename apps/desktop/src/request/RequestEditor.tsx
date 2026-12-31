import { AlertTriangle, Save, Send } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { toast } from 'sonner'
import { ServiceAvatar } from '../shared/identity'
import { serviceStyle } from '../shared/serviceStyle'
import type { WorkspaceGateway } from '../workspace/gateway'
import type { ResolvedFile } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { BodyPanel } from './BodyPanel'
import { HeadersPanel } from './HeadersPanel'
import { InputPrompt } from './InputPrompt'
import { InputsPanel } from './InputsPanel'
import { OutputsPanel } from './OutputsPanel'
import { ResponsePanel } from './ResponsePanel'
import { TabPanel, Tabs, type TabItem } from './Tabs'
import {
  declaredInputValues,
  draftFromDocument,
  missingInputs,
  parseInputValue,
  pathToName,
  serializeDraft,
  statusLabel,
  withMethod,
  type RequestDraft,
} from './editor'
import { TemplateInput } from './highlight'
import type { JsonValue, RequestDefinition, RequestDocument, RequestResponse } from './types'

type RequestFile = Extract<ResolvedFile, { kind: 'request' }>
type ConfigTab = 'params' | 'headers' | 'body' | 'inputs' | 'outputs'
type ResponseTab = 'body' | 'headers'

interface RequestEditorProps {
  file: RequestFile
  gateway: WorkspaceGateway
  announce(message: string, busy?: boolean): void
}

export function RequestEditor({ file, gateway, announce }: RequestEditorProps) {
  const { state, revalidate } = useWorkspace()
  const workspacePath = state.workspace?.path ?? null
  const [doc, setDoc] = useState<RequestDocument | null>(null)
  const [draft, setDraft] = useState<RequestDraft | null>(null)
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [configTab, setConfigTab] = useState<ConfigTab>('body')
  const [responseTab, setResponseTab] = useState<ResponseTab>('body')
  const [response, setResponse] = useState<RequestResponse | null>(null)
  const [sending, setSending] = useState(false)
  const [saving, setSaving] = useState(false)
  const [formError, setFormError] = useState<string | null>(null)
  const [sendError, setSendError] = useState<string | null>(null)
  const [selectedPath, setSelectedPath] = useState<string | null>(null)
  const [extractName, setExtractName] = useState('')
  const [inputValues, setInputValues] = useState<Record<string, JsonValue>>({})
  const [prompt, setPrompt] = useState<{ names: string[] } | null>(null)
  const [promptValues, setPromptValues] = useState<Record<string, string>>({})

  const service = file.service
  const fileName = file.entry.file
  const requestName = file.entry.name

  useEffect(() => {
    let cancelled = false
    void gateway
      .readRequest(service.dir, fileName, workspacePath)
      .then((loaded) => {
        if (cancelled) return
        setDoc(loaded)
        setDraft(draftFromDocument(loaded))
        setLoading(false)
      })
      .catch((err: unknown) => {
        if (cancelled) return
        setLoadError(String(err))
        setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [gateway, service.dir, fileName, workspacePath])

  function editDraft(next: RequestDraft) {
    setDraft(next)
    // Editing inputs while the prompt is open would leave stale names/values.
    if (prompt) {
      setPrompt(null)
      setPromptValues({})
    }
  }

  const save = useCallback(async () => {
    if (!draft || !doc || saving) return
    const serialized = serializeDraft(draft)
    if (!serialized.ok) {
      setFormError(serialized.error)
      announce(`Cannot save: ${serialized.error}`)
      return
    }
    setFormError(null)
    setSaving(true)
    try {
      const saved = await gateway.saveRequest(service.dir, fileName, workspacePath, serialized.request)
      setDoc(saved)
      setDraft(draftFromDocument(saved))
      announce(`Saved ${saved.name}.`)
      toast.success(`Saved ${saved.name}`)
      await revalidate()
    } catch (err) {
      const message = String(err)
      setFormError(message)
      toast.error('Could not save request', { description: message })
      announce(`Save failed: ${message}`)
    } finally {
      setSaving(false)
    }
  }, [announce, doc, draft, fileName, gateway, revalidate, saving, service.dir, workspacePath])

  const executeSend = useCallback(
    async (request: RequestDefinition, values: Record<string, JsonValue>) => {
      setSending(true)
      setSendError(null)
      setResponse(null)
      setSelectedPath(null)
      setExtractName('')
      announce(`Sending ${request.method} ${requestName}…`, true)
      try {
        const result = await gateway.sendRequest({
          serviceDir: service.dir,
          file: fileName,
          workspace: workspacePath,
          request,
          inputs: values,
        })
        setResponse(result)
        setResponseTab('body')
        const label = statusLabel(result.status)
        announce(`${requestName}: ${label} in ${result.durationMs} ms.`)
        toast.success(`${label} · ${result.durationMs} ms`, { description: requestName })
      } catch (err) {
        const message = String(err)
        setSendError(message)
        announce(`Send failed: ${message}`)
      } finally {
        setSending(false)
      }
    },
    [announce, fileName, gateway, requestName, service.dir, workspacePath],
  )

  const send = useCallback(() => {
    if (sending || !draft || !doc) return
    const serialized = serializeDraft(draft)
    if (!serialized.ok) {
      setFormError(serialized.error)
      announce(`Cannot send: ${serialized.error}`)
      return
    }
    setFormError(null)
    const values = declaredInputValues(serialized.request, inputValues)
    const missing = missingInputs(serialized.request, values, doc.injectedInputs)
    if (missing.length > 0) {
      setPrompt({ names: missing })
      setPromptValues(Object.fromEntries(missing.map((name) => [name, ''])))
      return
    }
    void executeSend(serialized.request, values)
  }, [announce, doc, draft, executeSend, inputValues, sending])

  const submitPrompt = useCallback(() => {
    if (!prompt || !draft || !doc) return
    if (prompt.names.some((name) => !(promptValues[name] ?? '').trim())) return
    const serialized = serializeDraft(draft)
    if (!serialized.ok) {
      setFormError(serialized.error)
      return
    }
    setFormError(null)
    const merged: Record<string, JsonValue> = { ...inputValues }
    for (const name of prompt.names) merged[name] = parseInputValue(promptValues[name] ?? '')
    const values = declaredInputValues(serialized.request, merged)
    setInputValues(values)
    setPrompt(null)
    void executeSend(serialized.request, values)
  }, [doc, draft, executeSend, inputValues, prompt, promptValues])

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (!(event.ctrlKey || event.metaKey)) return
      if (event.key.toLowerCase() === 's') {
        event.preventDefault()
        void save()
      } else if (event.key === 'Enter') {
        event.preventDefault()
        if (prompt) submitPrompt()
        else send()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [prompt, save, send, submitPrompt])

  function addExtractor() {
    if (!draft || !selectedPath) return
    const name = extractName.trim()
    if (!name) return
    if (draft.outputs.some((row) => row.name.trim() === name)) {
      announce(`Output ${name} already exists.`)
      return
    }
    const path = selectedPath
    editDraft({
      ...draft,
      outputs: [...draft.outputs, { name, from: 'body', path }],
    })
    setConfigTab('outputs')
    setSelectedPath(null)
    setExtractName('')
    announce(`Extractor ${name} added: body ${path}.`)
    toast.success('Extractor added', { description: `${name} ← body ${path}` })
  }

  const engineProblems = service.problems.filter((problem) => problem.file === fileName)
}
