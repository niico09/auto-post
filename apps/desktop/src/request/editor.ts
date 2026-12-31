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
