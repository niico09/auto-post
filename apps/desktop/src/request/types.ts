export type JsonValue =
  | null
  | boolean
  | number
  | string
  | JsonValue[]
  | { [key: string]: JsonValue }

export type ExtractSource = 'body' | 'header' | 'status'

export interface ExtractorDefinition {
  readonly from: ExtractSource
  readonly path?: string
}

export interface InputDefinition {
  readonly default?: JsonValue
}

/** Mirrors `auto_post_core::manifest::RequestDef` (camelCase JSON). */
export interface RequestDefinition {
  readonly method: string
  readonly url: string
  readonly headers?: Readonly<Record<string, string>>
  readonly body?: JsonValue
  readonly inputs?: Readonly<Record<string, InputDefinition>>
  readonly outputs?: Readonly<Record<string, ExtractorDefinition>>
}

export interface BaseUrlInfo {
  readonly value: string | null
  readonly source: 'workspace' | 'service' | null
}

/** Mirrors `request::RequestDocument` in the Tauri backend. */
export interface RequestDocument {
  readonly name: string
  readonly file: string
  readonly serviceDir: string
  readonly request: RequestDefinition
  readonly baseUrl: BaseUrlInfo
  /** Declared inputs the backend fills from globals when left empty. */
  readonly injectedInputs: readonly string[]
}

/** Mirrors `request::RequestResponse` in the Tauri backend. */
export interface RequestResponse {
  readonly status: number
  readonly durationMs: number
  readonly sizeBytes: number
  readonly headers: Readonly<Record<string, string>>
  readonly body: string
  /** Missing when the body is not JSON; present (possibly null) for JSON bodies. */
  readonly json?: JsonValue
}

export interface SendRequestPayload {
  readonly serviceDir: string
  readonly file: string
  readonly workspace: string | null
  readonly request: RequestDefinition
  readonly inputs: Record<string, JsonValue>
}
