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
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ with?: Record<string, JsonValue> }>
      }
      expect(candidate.steps[1].with?.sku).toBe('{{inputs.sku}}')
    })

    const token = screen.getByRole('combobox', { name: 'token' })
    await user.clear(token)
    await user.type(token, 'globals.nope')
    expect(screen.getByText('Unknown reference')).toBeInTheDocument()
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ with?: Record<string, JsonValue> }>
      }
      expect(candidate.steps[1].with?.token).toBe('{{globals.nope}}')
    })

    await user.clear(token)
    await user.type(token, 'globals.username')
    await waitFor(() => {
      expect(screen.queryByText('Unknown reference')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ with?: Record<string, JsonValue> }>
      }
      expect(candidate.steps[1].with?.token).toBe('{{globals.username}}')
    })
  })

  it('edits recovery rules (status, run, max) and adds/removes them', async () => {
    const { user, validateWorkflow } = await openWorkflow()
    await user.click(screen.getByRole('button', { name: /Step 2: order/ }))

    const status = screen.getByLabelText('Status')
    const max = screen.getByLabelText('Max retries')
    const run = screen.getByRole('combobox', { name: 'Run' })
    expect(status).toHaveValue('401')
    expect(screen.getByText('Then')).toBeInTheDocument()
    expect(screen.getByText('retry', { selector: '.rule .mono' })).toBeInTheDocument()
    expect(screen.queryByRole('combobox', { name: 'Then' })).not.toBeInTheDocument()
    expect(max).toHaveValue(1)
    expect(run).toHaveValue('auth:login')

    fireEvent.change(max, { target: { value: '3' } })
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ on_status?: Record<string, { max?: number }> }>
      }
      expect(candidate.steps[1].on_status?.['401'].max).toBe(3)
    })

    await user.click(run)
    await user.click(screen.getByRole('option', { name: /payments:pay/ }))
    expect(run).toHaveValue('payments:pay')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ on_status?: Record<string, { run?: string }> }>
      }
      expect(candidate.steps[1].on_status?.['401'].run).toBe('payments:pay')
    })

    await user.selectOptions(status, '403')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ on_status?: Record<string, { run?: string; max?: number }> }>
      }
      expect(candidate.steps[1].on_status?.['403']).toEqual({ run: 'payments:pay', then: 'retry', max: 3 })
    })
    await user.selectOptions(screen.getByLabelText('Status'), '401')

    await user.click(screen.getByRole('button', { name: /Add rule/ }))
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ on_status?: Record<string, { run?: string; max?: number }> }>
      }
      expect(Object.keys(candidate.steps[1].on_status ?? {})).toEqual(['401', '403'])
      expect(candidate.steps[1].on_status?.['403']).toEqual({ run: 'auth:login', then: 'retry', max: 1 })
    })

    await user.click(screen.getByRole('button', { name: 'Remove recovery rule for 403' }))
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ on_status?: Record<string, unknown> }>
      }
      expect(Object.keys(candidate.steps[1].on_status ?? {})).toEqual(['401'])
    })
  })

  it('adds steps with unique stepN ids and selects the new step', async () => {
    const { user, validateWorkflow } = await openWorkflow()

    await user.click(screen.getByRole('button', { name: /Add step/ }))
    expect(screen.getByRole('heading', { name: /Step step1/ })).toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'Calls' })).toHaveValue('create_order')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ id: string; request?: string }>
      }
      expect(candidate.steps).toHaveLength(5)
      expect(candidate.steps[4]).toEqual({ id: 'step1', request: 'create_order' })
    })

    await user.click(screen.getByRole('button', { name: /Add step/ }))
    expect(screen.getByRole('heading', { name: /Step step2/ })).toBeInTheDocument()
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as { steps: Array<{ id: string }> }
      expect(candidate.steps.map((step) => step.id)).toEqual([
        'auth',
        'order',
        'charge',
        'notify',
        'step1',
        'step2',
      ])
    })

    await user.click(screen.getByRole('button', { name: 'JSON' }))
    expect(jsonEditorText()).toContain('"id": "step2"')
  })

  it('saves the manifest-shaped workflow with Ctrl+S and revalidates the workspace', async () => {
    const { user, saveWorkflow, openWorkspace, validateWorkflow } = await openWorkflow()
    expect(validateWorkflow).toHaveBeenCalledWith(
      '/ws/orders',
      'workflows/checkout.json',
      '/ws/auto-post.workspace.json',
      checkoutManifest,
    )

    await user.keyboard('{Control>}s{/Control}')

    await waitFor(() => expect(saveWorkflow).toHaveBeenCalledTimes(1))
    expect(saveWorkflow).toHaveBeenCalledWith(
      '/ws/orders',
      'workflows/checkout.json',
      '/ws/auto-post.workspace.json',
      checkoutManifest,
    )
    await waitFor(() => expect(openWorkspace).toHaveBeenCalledTimes(2))
  })

  it('shows engine problems on the step card and gate, and View problems navigates to Problems', async () => {
    const problem: WorkflowProblem = {
      service: 'orders',
      workflow: 'checkout',
      step: 'order',
      kind: 'binding',
      reference: 'create_order',
      cycle: null,
      message: 'workflow `checkout`, step `order`: missing required input `sku` of `create_order`',
    }
    const { user } = await openWorkflow({
      validateWorkflow: async () => [problem],
    })

    const gate = await screen.findByText(/Run blocked\./)
    expect(gate.closest('.gate')).toHaveTextContent('checkout has 1 validation problem')
    expect(gate.closest('.gate')).toHaveTextContent(
      'including cross-service references. Fix them before running.',
    )
    expect(
      screen.getByRole('button', { name: 'Step 2: order, calls orders:create_order, 1 problem' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Step 2: order/ }).closest('article')).toHaveClass(
      'has-error',
    )
    expect(screen.getByText('1 problem')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /View problems/ }))
    expect(screen.getByRole('heading', { level: 1, name: 'Problems' })).toBeInTheDocument()
  })

  it('shows cross-service cascade problems that reference the edited workflow', async () => {
    const problem: WorkflowProblem = {
      service: 'auth',
      workflow: 'refresh',
      step: 'call_main',
      kind: 'binding',
      reference: 'orders:checkout',
      cycle: null,
      message:
        'workflow `refresh`, step `call_main`: missing required input `token` of `orders:checkout`',
    }
    await openWorkflow({ validateWorkflow: async () => [problem] })

    const gate = await screen.findByText(/Run blocked\./)
    expect(gate.closest('.gate')).toHaveTextContent('checkout has 1 validation problem')
  })

  it('syncs JSON edits with the visual model, shows parse errors and highlights broken refs', async () => {
    const problem: WorkflowProblem = {
      service: 'orders',
      workflow: 'checkout',
      step: 'auth',
      kind: 'reference',
      reference: 'auth:login',
      cycle: null,
      message: 'workflow `checkout`, step `auth`: unknown workflow `auth:login`',
    }
    const { user, saveWorkflow, validateWorkflow } = await openWorkflow({
      validateWorkflow: async () => [problem],
    })

    await user.click(screen.getByRole('button', { name: 'JSON' }))
    expect(screen.getByRole('button', { name: 'JSON' })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: 'Visual' })).toHaveAttribute('aria-pressed', 'false')
    const editor = screen.getByRole('textbox', { name: 'Workflow JSON' })
    expect(editor).toBeInTheDocument()
    expect(jsonEditorText()).toContain('"id": "auth"')

    await waitFor(() => {
      const marks = document.querySelectorAll('.cm-wf-bad')
      expect(marks.length).toBeGreaterThan(0)
      expect(Array.from(marks).some((mark) => mark.textContent?.includes('auth:login'))).toBe(true)
    })
    expect(
      screen.getByText('workflow `checkout`, step `auth`: unknown workflow `auth:login`'),
    ).toBeInTheDocument()
    expect(screen.getByText('auth', { selector: '.wf-json-problems .mono' })).toBeInTheDocument()

    const nextManifest = {
      inputs: { sku: {} },
      steps: [
        {
          id: 'jsonstep',
          request: 'payments:charge',
          with: { token: '{{globals.username}}' },
        },
      ],
      outputs: {},
    }
    await act(async () => {
      const view = cmView()
      view.dispatch({
        changes: {
          from: 0,
          to: view.state.doc.length,
          insert: JSON.stringify(nextManifest, null, 2),
        },
      })
    })
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow)
      expect(candidate).toEqual(nextManifest)
    })
    await user.click(screen.getByRole('button', { name: 'Visual' }))
    expect(screen.getByRole('button', { name: /Step 1: jsonstep/ })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Step jsonstep/ })).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'JSON' }))
    await act(async () => {
      const view = cmView()
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: '{ nope' },
      })
    })
    expect(screen.getByText(/Workflow JSON is not valid JSON/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Visual' })).toBeDisabled()
    expect(screen.queryByRole('combobox', { name: 'Calls' })).not.toBeInTheDocument()
    expect(screen.getByText('Fix the workflow JSON to use the inspector.')).toBeInTheDocument()
    expect(jsonEditorText()).toBe('{ nope')
    await user.click(screen.getByRole('button', { name: 'Visual' }))
    expect(jsonEditorText()).toBe('{ nope')
    await user.click(screen.getByRole('button', { name: /^Save / }))
    expect(saveWorkflow).not.toHaveBeenCalled()

    await act(async () => {
      const view = cmView()
      view.dispatch({
        changes: {
          from: 0,
          to: view.state.doc.length,
          insert: '{"steps":[],"surprise":true}',
        },
      })
    })
    expect(screen.getByText(/unknown field `surprise`/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Save / }))
    expect(saveWorkflow).not.toHaveBeenCalled()
  })

  it('ignores stale validation responses', async () => {
    const pending: Array<(problems: WorkflowProblem[]) => void> = []
    const validateWorkflow: WorkspaceGateway['validateWorkflow'] = () =>
      new Promise<WorkflowProblem[]>((resolve) => {
        pending.push(resolve)
      })
    const { user } = await openWorkflow({ validateWorkflow })

    await user.click(screen.getByRole('button', { name: /Add step/ }))
    await waitFor(() => expect(pending.length).toBe(2))

    await act(async () => {
      pending[1]([
        {
          service: 'orders',
          workflow: 'checkout',
          step: 'step1',
          kind: 'reference',
          reference: 'ghost',
          cycle: null,
          message: 'unknown workflow "ghost"',
        },
      ])
    })
    expect(await screen.findByText(/Run blocked\./)).toBeInTheDocument()

    await act(async () => {
      pending[0]([])
    })
    expect(screen.getByText(/Run blocked\./)).toBeInTheDocument()
  })

  it('keeps concurrent edits made while a save is in flight and revalidates the kept draft', async () => {
    let resolveSave: (() => void) | undefined
    const saveWorkflow: WorkspaceGateway['saveWorkflow'] = vi.fn(
      (serviceDir, file, _workspace, workflow) =>
        new Promise<WorkflowDocument>((resolve) => {
          resolveSave = () =>
            resolve({
              ...workflowDocument(serviceDir, file),
              workflow,
            })
        }),
    )
    const { user, validateWorkflow } = await openWorkflow({ saveWorkflow })
    await user.click(screen.getByRole('button', { name: /Step 2: order/ }))

    await user.keyboard('{Control>}s{/Control}')
    await waitFor(() => expect(saveWorkflow).toHaveBeenCalledTimes(1))
    const mockSave = vi.mocked(saveWorkflow)
    const savedSnapshot = mockSave.mock.calls[0][3] as {
      steps: Array<{ with?: Record<string, JsonValue> }>
    }
    expect(savedSnapshot.steps[1].with?.sku).toBeUndefined()

    const sku = screen.getByRole('combobox', { name: 'sku' })
    await user.type(sku, 'inputs.sku')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ with?: Record<string, JsonValue> }>
      }
      expect(candidate.steps[1].with?.sku).toBe('{{inputs.sku}}')
    })
    const callsBeforeResolve = validateWorkflow.mock.calls.length

    await act(async () => {
      if (!resolveSave) throw new Error('save promise was not created')
      resolveSave()
    })

    await waitFor(() => expect(validateWorkflow.mock.calls.length).toBeGreaterThan(callsBeforeResolve))
    expect(sku).toHaveValue('inputs.sku')
    await waitFor(() => {
      const candidate = lastValidated(validateWorkflow) as {
        steps: Array<{ with?: Record<string, JsonValue> }>
      }
      expect(candidate.steps[1].with?.sku).toBe('{{inputs.sku}}')
    })
    await waitFor(() => expect(screen.getByRole('button', { name: /^Save / })).not.toBeDisabled())
  })

  it('shows save errors without losing the editor', async () => {
    const { user } = await openWorkflow({
      saveWorkflow: async () => {
        throw new Error('workflow failed validation: unknown field `surprise`')
      },
    })

    await user.keyboard('{Control>}s{/Control}')

    await waitFor(() => {
      expect(
        within(screen.getByRole('main')).getByText(
          /workflow failed validation: unknown field `surprise`/,
        ),
      ).toBeInTheDocument()
    })
    expect(screen.getByRole('heading', { level: 1, name: 'checkout' })).toBeInTheDocument()
  })

  it('shows a workflow load error', async () => {
    const mocks = fakeGateway({
      readWorkflow: async () => {
        throw new Error('cannot read workflow: missing file')
      },
    })
    localStorage.setItem('auto-post.workspace', '/ws/auto-post.workspace.json')
    const user = userEvent.setup()
    render(<App gateway={mocks.gateway} />)
    await screen.findByRole('button', { name: /Switch to orders/ })
    const nav = screen.getByRole('navigation', { name: 'Workspace' })
    await user.click(within(nav).getByRole('button', { name: /checkout/ }))

    expect(await screen.findByText(/cannot read workflow: missing file/)).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1, name: 'checkout' })).toBeInTheDocument()
  })
})
