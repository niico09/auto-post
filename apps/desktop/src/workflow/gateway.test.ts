import { invoke } from '@tauri-apps/api/core'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { WorkflowDocument, WorkflowProblem } from './types'
import { tauriGateway } from '../workspace/tauriGateway'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }))

const mockInvoke = vi.mocked(invoke)

const document: WorkflowDocument = {
  name: 'checkout',
  file: 'workflows/checkout.json',
  serviceDir: '/ws/orders',
  service: 'orders',
  workflow: { steps: [{ id: 'one', request: 'create_order' }] },
  catalog: [],
  globals: ['base_url'],
}

describe('tauri workflow gateway', () => {
  beforeEach(() => {
    mockInvoke.mockReset()
  })

  it('maps readWorkflow to read_workflow with camelCase arguments', async () => {
    mockInvoke.mockResolvedValueOnce(document)

    const result = await tauriGateway.readWorkflow(
      '/ws/orders',
      'workflows/checkout.json',
      '/ws/auto-post.workspace.json',
    )

    expect(result).toEqual(document)
    expect(mockInvoke).toHaveBeenCalledWith('read_workflow', {
      serviceDir: '/ws/orders',
      file: 'workflows/checkout.json',
      workspace: '/ws/auto-post.workspace.json',
    })
  })

  it('maps saveWorkflow to save_workflow with the manifest value', async () => {
    mockInvoke.mockResolvedValueOnce(document)

    await tauriGateway.saveWorkflow(
      '/ws/orders',
      'workflows/checkout.json',
      null,
      document.workflow,
    )

    expect(mockInvoke).toHaveBeenCalledWith('save_workflow', {
      serviceDir: '/ws/orders',
      file: 'workflows/checkout.json',
      workspace: null,
      workflow: document.workflow,
    })
  })

  it('maps validateWorkflow to validate_workflow and returns problems', async () => {
    const problems: WorkflowProblem[] = [
      {
        service: 'orders',
        workflow: 'checkout',
        step: 'one',
        kind: 'reference',
        reference: 'create_order',
        cycle: null,
        message: 'unknown request "create_order"',
      },
    ]
    mockInvoke.mockResolvedValueOnce(problems)

    const result = await tauriGateway.validateWorkflow(
      '/ws/orders',
      'workflows/checkout.json',
      '/ws/auto-post.workspace.json',
      document.workflow,
    )

    expect(result).toEqual(problems)
    expect(mockInvoke).toHaveBeenCalledWith('validate_workflow', {
      serviceDir: '/ws/orders',
      file: 'workflows/checkout.json',
      workspace: '/ws/auto-post.workspace.json',
      workflow: document.workflow,
    })
  })
})
