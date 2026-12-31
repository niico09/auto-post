import type {
  JsonValue,
  RequestDefinition,
  RequestDocument,
  RequestResponse,
  SendRequestPayload,
} from '../request/types'
import type {
  WorkflowDocument,
  WorkflowProblem,
} from '../workflow/types'
import type { ServiceSummary, WorkspaceSummary } from './types'

/** Port to the backend. The UI depends on this, never on Tauri directly. */
export interface WorkspaceGateway {
  openService(dir: string): Promise<ServiceSummary>
  openWorkspace(path: string): Promise<WorkspaceSummary>
  /** Asks the user for a project folder; `null` when the dialog is cancelled. */
  pickServiceFolder(): Promise<string | null>
  /** Asks the user for a workspace file; `null` when the dialog is cancelled. */
  pickWorkspaceFile(): Promise<string | null>
  /** Loads one request file (and its resolved base_url) for the editor. */
  readRequest(serviceDir: string, file: string, workspace: string | null): Promise<RequestDocument>
  /** Validates and writes one request file; rejects invalid manifests. */
  saveRequest(
    serviceDir: string,
    file: string,
    workspace: string | null,
    request: RequestDefinition,
  ): Promise<RequestDocument>
  /** Sends one request through the engine with globals and current inputs. */
  sendRequest(payload: SendRequestPayload): Promise<RequestResponse>
  /** Loads one workflow file plus workspace catalog and global names. */
  readWorkflow(serviceDir: string, file: string, workspace: string | null): Promise<WorkflowDocument>
  /** Validates and writes one workflow file; rejects invalid manifests. */
  saveWorkflow(
    serviceDir: string,
    file: string,
    workspace: string | null,
    workflow: JsonValue,
  ): Promise<WorkflowDocument>
  /** Validates a workflow draft against the workspace and returns engine problems. */
  validateWorkflow(
    serviceDir: string,
    file: string,
    workspace: string | null,
    workflow: JsonValue,
  ): Promise<WorkflowProblem[]>
}
