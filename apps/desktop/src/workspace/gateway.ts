import type { ServiceSummary, WorkspaceSummary } from './types'

/** Port to the backend. The UI depends on this, never on Tauri directly. */
export interface WorkspaceGateway {
  openService(dir: string): Promise<ServiceSummary>
  openWorkspace(path: string): Promise<WorkspaceSummary>
  /** Asks the user for a project folder; `null` when the dialog is cancelled. */
  pickServiceFolder(): Promise<string | null>
  /** Asks the user for a workspace file; `null` when the dialog is cancelled. */
  pickWorkspaceFile(): Promise<string | null>
}
