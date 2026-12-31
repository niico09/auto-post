import { invoke } from '@tauri-apps/api/core'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { RequestDocument, RequestResponse } from './types'
import { tauriGateway } from '../workspace/tauriGateway'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))

const mockInvoke = vi.mocked(invoke)

const document: RequestDocument = {
  name: 'login',
  file: 'requests/login.json',
  serviceDir: '/ws/auth',
  request: { method: 'POST', url: '{{inputs.base_url}}/auth/login', inputs: { base_url: {} } },
  baseUrl: { value: 'http://auth', source: 'service' },
  injectedInputs: ['base_url'],
}

describe('tauri request gateway', () => {
  beforeEach(() => {
    mockInvoke.mockReset()
  })

  it('maps readRequest to the read_request command with camelCase arguments', async () => {
    mockInvoke.mockResolvedValueOnce(document)

    const result = await tauriGateway.readRequest(
      '/ws/auth',
      'requests/login.json',
      '/ws/auto-post.workspace.json',
    )

    expect(result).toEqual(document)
    expect(mockInvoke).toHaveBeenCalledWith('read_request', {
      serviceDir: '/ws/auth',
      file: 'requests/login.json',
      workspace: '/ws/auto-post.workspace.json',
    })
  })

  it('maps saveRequest to the save_request command', async () => {
    mockInvoke.mockResolvedValueOnce(document)

    await tauriGateway.saveRequest(
      '/ws/auth',
      'requests/login.json',
      null,
      document.request,
    )

    expect(mockInvoke).toHaveBeenCalledWith('save_request', {
      serviceDir: '/ws/auth',
      file: 'requests/login.json',
      workspace: null,
      request: document.request,
    })
  })

  it('maps sendRequest to the send_request command with the whole payload', async () => {
    const response: RequestResponse = {
      status: 200,
      durationMs: 12,
      sizeBytes: 2,
      headers: { 'content-type': 'application/json' },
      body: '{}',
      json: {},
    }
    mockInvoke.mockResolvedValueOnce(response)
    const payload = {
      serviceDir: '/ws/auth',
      file: 'requests/login.json',
      workspace: '/ws/auto-post.workspace.json',
      request: document.request,
      inputs: { username: 'demo', remember: true },
    }

    const result = await tauriGateway.sendRequest(payload)

    expect(result).toEqual(response)
    expect(mockInvoke).toHaveBeenCalledWith('send_request', {
      serviceDir: '/ws/auth',
      file: 'requests/login.json',
      workspace: '/ws/auto-post.workspace.json',
      request: document.request,
      inputs: { username: 'demo', remember: true },
    })
  })
})
