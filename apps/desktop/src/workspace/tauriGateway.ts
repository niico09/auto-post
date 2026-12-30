import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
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
}
