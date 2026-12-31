import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { EditorView } from '@codemirror/view'
import { App } from '../App'
import type { JsonValue } from '../request/types'
import type { WorkspaceGateway } from '../workspace/gateway'
import type { ServiceSummary, WorkspaceSummary } from '../workspace/types'
import type { WorkflowDocument, WorkflowProblem, WorkflowTarget } from './types'

const checkoutManifest: JsonValue = {
  inputs: { sku: {}, qty: { default: 1 } },
  locals: { api: '{{globals.base_url}}' },
  steps: [
    {
      id: 'auth',
      workflow: 'auth:login',
      with: { username: '{{globals.username}}', password: '{{globals.password}}' },
    },
    {
      id: 'order',
      request: 'create_order',
      with: { base_url: '{{globals.base_url}}', token: '{{steps.auth.token}}' },
      extract: { order_id: { from: 'body', path: '$.id' } },
      on_status: { '401': { run: 'auth:login', then: 'retry', max: 1 } },
    },
    {
      id: 'charge',
      request: 'payments:charge',
      with: { token: '{{steps.auth.token}}' },
      extract: { charge_id: { from: 'body', path: '$.id' } },
    },
    {
      id: 'notify',
      request: 'notify:send_email',
      with: { token: '{{steps.auth.token}}' },
    },
  ],
  outputs: { order_id: '{{steps.order.order_id}}' },
}

const catalog: WorkflowTarget[] = [
  {
    service: 'auth',
    kind: 'workflow',
    name: 'login',
    method: null,
    inputs: [
      { name: 'username', required: true },
      { name: 'password', required: true },
    ],
    outputs: ['token'],
  },
  {
    service: 'auth',
    kind: 'request',
    name: 'refresh',
    method: 'POST',
    inputs: [{ name: 'token', required: true }],
    outputs: ['token'],
  },
  {
    service: 'orders',
    kind: 'request',
    name: 'create_order',
    method: 'POST',
    inputs: [
      { name: 'base_url', required: true },
      { name: 'token', required: true },
      { name: 'sku', required: true },
      { name: 'qty', required: false },
    ],
    outputs: ['order_id'],
  },
  {
    service: 'orders',
    kind: 'workflow',
    name: 'checkout',
    method: null,
    inputs: [{ name: 'stale_input', required: true }],
    outputs: ['stale_output'],
  },
  {
    service: 'payments',
    kind: 'request',
    name: 'charge',
    method: 'POST',
    inputs: [
      { name: 'token', required: true },
      { name: 'amount', required: true },
    ],
    outputs: ['charge_id'],
  },
  {
    service: 'payments',
    kind: 'workflow',
    name: 'pay',
    method: null,
    inputs: [],
    outputs: ['paid'],
  },
]

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

function workspaceSummary(): WorkspaceSummary {
  const service = (
    name: string,
    dir: string,
    hue: number,
    requests: ServiceSummary['requests'],
    workflows: ServiceSummary['workflows'],
  ) => ({
    name,
    dir,
    hue,
    enabled: true,
    requests,
    workflows,
  })
  return {
    path: '/ws/auto-post.workspace.json',
    services: [
      service(
        'orders',
        '/ws/orders',
        195,
        [{ name: 'create_order', file: 'requests/create_order.json', method: 'POST', url: '/orders' }],
        [{ name: 'checkout', file: 'workflows/checkout.json', steps: 4 }],
      ),
      service(
        'auth',
        '/ws/auth',
        265,
        [{ name: 'refresh', file: 'requests/refresh.json', method: 'POST', url: '/auth/refresh' }],
        [{ name: 'login', file: 'workflows/login.json', steps: 1 }],
      ),
      service(
        'payments',
        '/ws/payments',
        335,
        [{ name: 'charge', file: 'requests/charge.json', method: 'POST', url: '/charges' }],
        [{ name: 'pay', file: 'workflows/pay.json', steps: 1 }],
      ),
    ],
    problems: [],
    environments: ['dev'],
    defaultEnvironment: 'dev',
  }
}

function workflowDocument(
  serviceDir = '/ws/orders',
  file = 'workflows/checkout.json',
): WorkflowDocument {
  return {
    name: 'checkout',
    file,
    serviceDir,
    service: 'orders',
    workflow: clone(checkoutManifest),
    catalog: clone(catalog),
    globals: ['base_url', 'username', 'password'],
  }
}

interface GatewayOptions {
  readWorkflow?: WorkspaceGateway['readWorkflow']
  saveWorkflow?: WorkspaceGateway['saveWorkflow']
  validateWorkflow?: WorkspaceGateway['validateWorkflow']
}

function fakeGateway(options: GatewayOptions = {}) {
  const openWorkspace = vi.fn(async () => workspaceSummary())
  const readWorkflow = vi.fn(
    options.readWorkflow ??
      (async (serviceDir: string, file: string) => workflowDocument(serviceDir, file)),
  )
  const saveWorkflow = vi.fn(
    options.saveWorkflow ??
      (async (serviceDir: string, file: string, _workspace: string | null, workflow: JsonValue) => ({
        ...workflowDocument(serviceDir, file),
        workflow,
      })),
  )
  const validateWorkflow = vi.fn(
    options.validateWorkflow ??
      (async (): Promise<WorkflowProblem[]> => []),
  )
  const gateway: WorkspaceGateway = {
    openService: async () => {
      throw new Error('not used')
    },
    openWorkspace,
    pickServiceFolder: async () => null,
    pickWorkspaceFile: async () => null,
    readRequest: async () => {
      throw new Error('not used')
    },
    saveRequest: async () => {
      throw new Error('not used')
    },
    sendRequest: async () => {
      throw new Error('not used')
    },
    readWorkflow,
    saveWorkflow,
    validateWorkflow,
  }
  return { gateway, openWorkspace, readWorkflow, saveWorkflow, validateWorkflow }
}

async function openWorkflow(options: GatewayOptions = {}) {
  const mocks = fakeGateway(options)
  localStorage.setItem('auto-post.workspace', '/ws/auto-post.workspace.json')
  const user = userEvent.setup()
  render(<App gateway={mocks.gateway} />)
  await screen.findByRole('button', { name: /Switch to orders/ })
  const nav = screen.getByRole('navigation', { name: 'Workspace' })
  await user.click(within(nav).getByRole('button', { name: /checkout/ }))
  await screen.findByRole('button', { name: /Step 1: auth/ })
  return { user, ...mocks }
}

function lastValidated(validateWorkflow: ReturnType<typeof fakeGateway>['validateWorkflow']) {
  return validateWorkflow.mock.calls.at(-1)?.[3] as Record<string, unknown> | undefined
}

function cmView(): EditorView {
  const content = screen.getByRole('textbox', { name: 'Workflow JSON' })
  const view = EditorView.findFromDOM(content)
  if (!view) throw new Error('CodeMirror view not found')
  return view
}

function jsonEditorText(): string {
  return cmView().state.doc.toString()
}

describe('WorkflowEditor', () => {
  beforeEach(() => localStorage.clear())

  it('opens a workflow from the sidebar and renders steps, cross-service identity and recovery loop', async () => {
    await openWorkflow()

    expect(screen.getByRole('heading', { level: 1, name: 'checkout' })).toBeInTheDocument()
    expect(screen.getByText('/ workflows/checkout.json')).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Editor mode' })).toBeInTheDocument()

    const authButton = screen.getByRole('button', { name: /Step 1: auth/ })
    expect(authButton).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: /Step 2: order/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Step 3: charge/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Step 4: notify/ })).toBeInTheDocument()

    expect(screen.getByText('crosses into payments')).toBeInTheDocument()
    expect(screen.getByText(/STEP 3/).closest('article')).toHaveTextContent('CROSS-SERVICE')

    const chargeCard = screen.getByRole('button', { name: /Step 3: charge/ }).closest('article')!
    expect(chargeCard).toHaveClass('is-cross')
    expect(chargeCard.getAttribute('style')).toContain('--sh: 335')
    expect(within(chargeCard).getByText('PA')).toBeInTheDocument()
    expect(within(chargeCard).getByText('payments:charge')).toBeInTheDocument()

    const notifyCard = screen.getByRole('button', { name: /Step 4: notify/ }).closest('article')!
    expect(within(notifyCard).getByText('notify:send_email')).toHaveClass('sref', 'bad')

    expect(screen.getByText('on 401')).toBeInTheDocument()
    expect(screen.getAllByText(/run auth:login/).length).toBeGreaterThan(0)
    expect(screen.getAllByText(/retry ×1/).length).toBeGreaterThan(0)
    expect(screen.getByText('Outputs')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Add step/ })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Run workflow/ })).not.toBeInTheDocument()
  })

  it('selects steps, groups the Calls picker across services and writes service:name for cross-service picks', async () => {
    const { user, validateWorkflow } = await openWorkflow()

    await user.click(screen.getByRole('button', { name: /Step 2: order/ }))
    expect(screen.getByRole('heading', { name: /Step order/ })).toBeInTheDocument()
    expect(
      within(screen.getByRole('complementary', { name: 'Step inspector' })).getByText('in orders'),
    ).toBeInTheDocument()

    const calls = screen.getByRole('combobox', { name: 'Calls' })
    expect(calls).toHaveValue('create_order')
    await user.click(calls)
    const listbox = screen.getByRole('listbox')
    expect(within(listbox).getAllByRole('option').length).toBeGreaterThan(4)
    const chargeOption = within(listbox).getByRole('option', { name: /payments:charge/ })
    expect(chargeOption).toHaveTextContent('POST')
    const payOption = within(listbox).getByRole('option', { name: /payments:pay/ })
    expect(payOption).toHaveTextContent('FLOW')
    const refreshOption = within(listbox).getByRole('option', { name: /refresh/ })
    expect(refreshOption).toHaveTextContent('POST')
    expect(within(listbox).queryByRole('option', { name: /checkout/ })).not.toBeInTheDocument()
    expect(within(listbox).getByText('auth')).toBeInTheDocument()
    expect(within(listbox).getByText('payments')).toBeInTheDocument()

    await user.click(within(listbox).getByRole('option', { name: /payments:charge/ }))
    expect(calls).toHaveValue('payments:charge')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ request?: string; with?: Record<string, JsonValue>; on_status?: unknown; extract?: unknown }>
      }
      expect(candidate.steps[1].request).toBe('payments:charge')
      expect(candidate.steps[1].with).toEqual({ token: '{{steps.auth.token}}' })
      expect(candidate.steps[1].on_status).toBeDefined()
      expect(candidate.steps[1].extract).toBeDefined()
    })

    await user.click(screen.getByRole('combobox', { name: 'Calls' }))
    await user.click(screen.getByRole('option', { name: /payments:pay/ }))
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ request?: string; workflow?: string; with?: unknown; on_status?: unknown; extract?: unknown }>
      }
      expect(candidate.steps[1].workflow).toBe('payments:pay')
      expect(candidate.steps[1].request).toBeUndefined()
      expect(candidate.steps[1].with).toBeUndefined()
      expect(candidate.steps[1].on_status).toBeUndefined()
      expect(candidate.steps[1].extract).toBeUndefined()
    })
    const orderCard = screen.getByRole('button', { name: /Step 2: order/ }).closest('article')!
    expect(within(orderCard).getByText('nested workflow')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Step 4: notify/ }))
    expect(screen.getByRole('heading', { name: /Step notify/ })).toBeInTheDocument()
    expect(screen.getByText('cross-service · notify')).toBeInTheDocument()
    expect(screen.getByText('Fix the target to see its inputs.')).toBeInTheDocument()
    const brokenCalls = screen.getByRole('combobox', { name: 'Calls' })
    expect(brokenCalls).toHaveValue('notify:send_email')
    await user.click(brokenCalls)
    expect(screen.getByRole('option', { name: /notify:send_email/ })).toBeInTheDocument()
  })

  it('validates required bindings locally and edits bindings into real templates while revalidating', async () => {
    const { user, validateWorkflow } = await openWorkflow()
    await user.click(screen.getByRole('button', { name: /Step 2: order/ }))

    expect(screen.getByText('Missing binding — required input')).toBeInTheDocument()

    const sku = screen.getByRole('combobox', { name: 'sku' })
    await user.type(sku, 'inputs.sku')
    await waitFor(() => {
      expect(screen.queryByText('Missing binding — required input')).not.toBeInTheDocument()
    })
