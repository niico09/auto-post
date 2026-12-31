import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import type { JsonValue, RequestDefinition, RequestDocument, RequestResponse } from '../request/types'
import type { WorkflowDocument, WorkflowProblem } from '../workflow/types'
import type { WorkspaceGateway } from './gateway'
import type { ServiceSummary, WorkspaceSummary } from './types'

/** Adapter that talks to the Rust backend through Tauri commands. */
export const tauriGateway: WorkspaceGateway = {
  openService: (dir) => invoke<ServiceSummary>('open_service', { path: dir }),
  openWorkspace: (path) => invoke<WorkspaceSummary>('open_workspace', { path }),
  async pickServiceFolder() {
    const picked = await open({ directory: true, multiple: false, title: 'Add service folder' })
    return typeof picked === 'string' ? picked : null
  },
  async pickWorkspaceFile() {
    const picked = await open({
      directory: false,
      multiple: false,
      title: 'Open workspace file',
      filters: [{ name: 'auto-post workspace', extensions: ['json'] }],
    })
    return typeof picked === 'string' ? picked : null
  },
  readRequest: (serviceDir, file, workspace) =>
    invoke<RequestDocument>('read_request', { serviceDir, file, workspace }),
  saveRequest: (serviceDir, file, workspace, request: RequestDefinition) =>
    invoke<RequestDocument>('save_request', { serviceDir, file, workspace, request }),
  sendRequest: ({ serviceDir, file, workspace, request, inputs }) =>
    invoke<RequestResponse>('send_request', { serviceDir, file, workspace, request, inputs }),
  readWorkflow: (serviceDir, file, workspace) =>
    invoke<WorkflowDocument>('read_workflow', { serviceDir, file, workspace }),
  saveWorkflow: (serviceDir, file, workspace, workflow: JsonValue) =>
    invoke<WorkflowDocument>('save_workflow', { serviceDir, file, workspace, workflow }),
  validateWorkflow: (serviceDir, file, workspace, workflow: JsonValue) =>
    invoke<WorkflowProblem[]>('validate_workflow', { serviceDir, file, workspace, workflow }),
}
