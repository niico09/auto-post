import type { ServiceSummary } from './types'

/** Port to the backend. The UI depends on this, never on Tauri directly. */
export interface WorkspaceGateway {
  openService(dir: string): Promise<ServiceSummary>
  /** Asks the user for a project folder; `null` when the dialog is cancelled. */
  pickServiceFolder(): Promise<string | null>
}
