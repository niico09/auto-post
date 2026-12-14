import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import type { WorkspaceGateway } from './gateway'
import type { ServiceSummary } from './types'

/** Adapter that talks to the Rust backend through Tauri commands. */
export const tauriGateway: WorkspaceGateway = {
  openService: (dir) => invoke<ServiceSummary>('open_service', { path: dir }),
  async pickServiceFolder() {
    const picked = await open({ directory: true, multiple: false, title: 'Add service folder' })
    return typeof picked === 'string' ? picked : null
  },
}
