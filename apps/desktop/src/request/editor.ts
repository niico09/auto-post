import type { ExtractSource, JsonValue, RequestDefinition, RequestDocument } from './types'

export const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE', 'HEAD', 'OPTIONS'] as const
export const BODY_METHODS: ReadonlySet<string> = new Set(['POST', 'PUT', 'PATCH'])
export const EXTRACT_SOURCES: readonly ExtractSource[] = ['body', 'header', 'status']

export interface HeaderDraft {
  name: string
  value: string
}

export interface InputDraft {
  name: string
  required: boolean
  defaultText: string
}

export interface OutputDraft {
  name: string
  from: ExtractSource
  path: string
}

/** Editable representation of a request file. */
export interface RequestDraft {
  method: string
  url: string
  headers: HeaderDraft[]
  bodyText: string
  inputs: InputDraft[]
  outputs: OutputDraft[]
}

export function draftFromDocument(doc: RequestDocument): RequestDraft {
  return draftFromRequest(doc.request)
}

export function draftFromRequest(request: RequestDefinition): RequestDraft {
  return {
    method: request.method,
    url: request.url,
    headers: Object.entries(request.headers ?? {}).map(([name, value]) => ({ name, value })),
    bodyText: request.body === undefined ? '' : JSON.stringify(request.body, null, 2),
    inputs: Object.entries(request.inputs ?? {}).map(([name, input]) => ({
      name,
      required: input.default === undefined,
      defaultText: input.default === undefined ? '' : JSON.stringify(input.default),
    })),
    outputs: Object.entries(request.outputs ?? {}).map(([name, output]) => ({
      name,
      from: output.from,
      path: output.path ?? '',
    })),
  }
}

export type SerializedDraft =
  | { ok: true; request: RequestDefinition }
  | { ok: false; error: string }

function isJsonValue(value: unknown): value is JsonValue {
  if (value === null) return true
  if (['boolean', 'number', 'string'].includes(typeof value)) return true
  if (Array.isArray(value)) return value.every(isJsonValue)
  if (typeof value === 'object') {
    return Object.values(value as Record<string, unknown>).every(isJsonValue)
  }
  return false
}

function parseJson(text: string, label: string): { ok: true; value: JsonValue } | { ok: false; error: string } {
  try {
    const value: unknown = JSON.parse(text)
    if (!isJsonValue(value)) return { ok: false, error: `${label} is not valid JSON.` }
    return { ok: true, value }
  } catch (err) {
    return { ok: false, error: `${label} is not valid JSON: ${err instanceof Error ? err.message : String(err)}` }
  }
}

/** Validates the editable draft and builds a manifest-shaped request. */
export function serializeDraft(draft: RequestDraft): SerializedDraft {
  const method = draft.method.trim().toUpperCase()
  if (!METHODS.includes(method as (typeof METHODS)[number])) {
    return { ok: false, error: `Unknown method "${draft.method}".` }
  }

  const headers: Record<string, string> = {}
  const seenHeaders = new Set<string>()
  for (let i = 0; i < draft.headers.length; i++) {
    const row = draft.headers[i]
    const name = row.name.trim()
    if (!name && !row.value) continue
    if (!name) return { ok: false, error: `Header ${i + 1} needs a name.` }
    const key = name.toLowerCase()
    if (seenHeaders.has(key)) return { ok: false, error: `Duplicate header "${name}".` }
    seenHeaders.add(key)
    headers[name] = row.value
  }

  let body: JsonValue | undefined
  if (BODY_METHODS.has(method) && draft.bodyText.trim()) {
    const parsed = parseJson(draft.bodyText, 'JSON body')
    if (!parsed.ok) return parsed
    body = parsed.value
  }

  const inputs: Record<string, { default?: JsonValue }> = {}
  for (let i = 0; i < draft.inputs.length; i++) {
    const row = draft.inputs[i]
    const name = row.name.trim()
    if (!name && row.required && !row.defaultText.trim()) continue
    if (!name) return { ok: false, error: `Input ${i + 1} needs a name.` }
    if (Object.hasOwn(inputs, name)) return { ok: false, error: `Duplicate input "${name}".` }
    if (row.required) {
      inputs[name] = {}
    } else {
      if (!row.defaultText.trim()) {
        return { ok: false, error: `Default for input "${name}" must be valid JSON.` }
      }
      const parsed = parseJson(row.defaultText, `Default for input "${name}"`)
      if (!parsed.ok) return parsed
      inputs[name] = { default: parsed.value }
    }
  }

  const outputs: Record<string, { from: ExtractSource; path?: string }> = {}
  for (let i = 0; i < draft.outputs.length; i++) {
    const row = draft.outputs[i]
    const name = row.name.trim()
    const path = row.path.trim()
    if (!name && !path) continue
    if (!name) return { ok: false, error: `Output ${i + 1} needs a name.` }
    if (Object.hasOwn(outputs, name)) return { ok: false, error: `Duplicate output "${name}".` }
    if (row.from === 'header' && !path) {
      return { ok: false, error: `Header output "${name}" needs a path.` }
    }
    outputs[name] =
      row.from === 'status' ? { from: 'status' } : path ? { from: row.from, path } : { from: row.from }
  }

  const request: RequestDefinition = {
    method,
    url: draft.url,
    ...(Object.keys(headers).length > 0 ? { headers } : {}),
    ...(body === undefined ? {} : { body }),
    ...(Object.keys(inputs).length > 0 ? { inputs } : {}),
    ...(Object.keys(outputs).length > 0 ? { outputs } : {}),
  }
  return { ok: true, request }
}

/** JSON tree path for an object key or array index, following the prototype. */
export function jsonChildPath(parent: string, key: string, array: boolean): string {
  return array ? `${parent}[${key}]` : `${parent}.${key}`
}

/** Default output name derived from a `$.path` expression. */
export function pathToName(path: string): string {
  return (
    path
      .replace(/^\$\.?/, '')
      .replace(/[.[\]]+/g, '_')
      .replace(/^_|_$/g, '') || 'value'
  )
}

/** Prompt inputs are parsed like CLI `--input`: JSON when valid, else string. */
export function parseInputValue(text: string): JsonValue {
  const trimmed = text.trim()
  if (!trimmed) return ''
  try {
    return JSON.parse(trimmed) as JsonValue
  } catch {
    return text
  }
}

/**
 * Required inputs that still need a value before sending: no current value,
 * no manifest default, and not satisfied by the `base_url` global fallback.
 */
export function missingInputs(
  request: RequestDefinition,
  values: Readonly<Record<string, JsonValue>>,
  injectedInputs: readonly string[],
): string[] {
  const injected = new Set(injectedInputs)
  const missing: string[] = []
  for (const [name, input] of Object.entries(request.inputs ?? {})) {
    if (input.default !== undefined || injected.has(name)) continue
    const value = values[name]
    const hasValue = Object.hasOwn(values, name) && !(typeof value === 'string' && value.length === 0)
    if (!hasValue) missing.push(name)
  }
  return missing
}

/** Drops values of inputs that no longer exist in the request definition. */
export function declaredInputValues(
  request: RequestDefinition,
  values: Readonly<Record<string, JsonValue>>,
): Record<string, JsonValue> {
  const declared = new Set(Object.keys(request.inputs ?? {}))
  const result: Record<string, JsonValue> = {}
  for (const [name, value] of Object.entries(values)) {
    if (declared.has(name)) result[name] = value
  }
  return result
}

export function canHaveBody(method: string): boolean {
  return BODY_METHODS.has(method)
}

export function withMethod(draft: RequestDraft, method: string): RequestDraft {
  const next = canHaveBody(method) && !draft.bodyText.trim() ? '{}' : draft.bodyText
  return { ...draft, method, bodyText: next }
}

export function updateHeader(
  draft: RequestDraft,
  index: number,
  field: keyof HeaderDraft,
  value: string,
): RequestDraft {
  return {
    ...draft,
    headers: draft.headers.map((row, i) => (i === index ? { ...row, [field]: value } : row)),
  }
}

export function addHeader(draft: RequestDraft): RequestDraft {
  return { ...draft, headers: [...draft.headers, { name: '', value: '' }] }
}

export function removeHeader(draft: RequestDraft, index: number): RequestDraft {
  return { ...draft, headers: draft.headers.filter((_, i) => i !== index) }
}

export function updateInput(
  draft: RequestDraft,
  index: number,
  patch: Partial<InputDraft>,
): RequestDraft {
  return {
    ...draft,
    inputs: draft.inputs.map((row, i) => (i === index ? { ...row, ...patch } : row)),
  }
}

export function addInput(draft: RequestDraft): RequestDraft {
  return { ...draft, inputs: [...draft.inputs, { name: '', required: true, defaultText: '' }] }
}

export function removeInput(draft: RequestDraft, index: number): RequestDraft {
  return { ...draft, inputs: draft.inputs.filter((_, i) => i !== index) }
}

export function updateOutput(
  draft: RequestDraft,
  index: number,
  patch: Partial<OutputDraft>,
): RequestDraft {
  return {
    ...draft,
    outputs: draft.outputs.map((row, i) => (i === index ? { ...row, ...patch } : row)),
  }
}

export function addOutput(draft: RequestDraft): RequestDraft {
  return { ...draft, outputs: [...draft.outputs, { name: '', from: 'body', path: '' }] }
}

export function removeOutput(draft: RequestDraft, index: number): RequestDraft {
  return { ...draft, outputs: draft.outputs.filter((_, i) => i !== index) }
}

const STATUS_TEXT: Record<number, string> = {
  200: 'OK',
  201: 'Created',
  202: 'Accepted',
  204: 'No Content',
  301: 'Moved Permanently',
  302: 'Found',
  304: 'Not Modified',
  400: 'Bad Request',
  401: 'Unauthorized',
  403: 'Forbidden',
  404: 'Not Found',
  405: 'Method Not Allowed',
  408: 'Request Timeout',
  409: 'Conflict',
  422: 'Unprocessable Entity',
  429: 'Too Many Requests',
  500: 'Internal Server Error',
  502: 'Bad Gateway',
  503: 'Service Unavailable',
  504: 'Gateway Timeout',
}

export function statusText(status: number): string {
  return STATUS_TEXT[status] ?? ''
}

export function statusLabel(status: number): string {
  const text = statusText(status)
  return text ? `${status} ${text}` : String(status)
}

export function statusTone(status: number): 'ok' | 'info' | 'err' {
  if (status >= 200 && status < 300) return 'ok'
  if (status >= 300 && status < 400) return 'info'
  return 'err'
}
