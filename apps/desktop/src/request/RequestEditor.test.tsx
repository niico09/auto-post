import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { App } from '../App'
import type { WorkspaceGateway } from '../workspace/gateway'
import type { Problem, ServiceSummary } from '../workspace/types'
import type {
  RequestDefinition,
  RequestDocument,
  RequestResponse,
  SendRequestPayload,
} from './types'

function service(problems: Problem[] = []): ServiceSummary {
  return {
    name: 'auth',
    dir: '/ws/auth',
    hue: 265,
    enabled: true,
    requests: [
      { name: 'login', file: 'requests/login.json', method: 'POST', url: '{{inputs.base_url}}/auth/login' },
    ],
    workflows: [],
    problems,
  }
}

function documentOf(
  request: RequestDefinition,
  doc: Partial<RequestDocument> = {},
): RequestDocument {
  return {
    name: 'login',
    file: 'requests/login.json',
    serviceDir: '/ws/auth',
    request,
    baseUrl: { value: 'https://auth.dev', source: 'service' },
    injectedInputs: [],
    ...doc,
  }
}

const response: RequestResponse = {
  status: 201,
  durationMs: 64,
  sizeBytes: 32,
  headers: {
    'content-type': 'application/json',
    'set-cookie': '***',
  },
  body: '{"id":"ord_1","items":[{"sku":"SKU-9"}],"total":49.9}',
  json: { id: 'ord_1', items: [{ sku: 'SKU-9' }], total: 49.9 },
}

async function openRequest(
  doc: RequestDocument,
  options: {
    problems?: Problem[]
    sendRequest?: WorkspaceGateway['sendRequest']
    saveRequest?: WorkspaceGateway['saveRequest']
  } = {},
) {
  localStorage.setItem('auto-post.services', JSON.stringify(['/ws/auth']))
  const saveRequest = vi.fn(
    options.saveRequest ??
      (async (_serviceDir, _file, _workspace, request: RequestDefinition) => ({
        ...doc,
        request,
      })),
  )
  const sendRequest = vi.fn(options.sendRequest ?? (async () => response))
  const gateway: WorkspaceGateway = {
    openService: async () => service(options.problems),
    openWorkspace: async () => {
      throw new Error('no workspace')
    },
    pickServiceFolder: async () => null,
    pickWorkspaceFile: async () => null,
    readRequest: async () => doc,
    saveRequest,
    sendRequest,
    readWorkflow: async (serviceDir, file) => ({
      name: file.replace(/^workflows\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      service: 'auth',
      workflow: { steps: [] },
      catalog: [],
      globals: [],
    }),
    saveWorkflow: async (serviceDir, file, _workspace, workflow) => ({
      name: file.replace(/^workflows\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      service: 'auth',
      workflow,
      catalog: [],
      globals: [],
    }),
    validateWorkflow: async () => [],
  }
  const user = userEvent.setup()
  render(<App gateway={gateway} />)
  const nav = await screen.findByRole('navigation', { name: 'Workspace' })
  await user.click(within(nav).getByRole('button', { name: /login/ }))
  await screen.findByLabelText('URL')
  return { user, saveRequest, sendRequest }
}

function changeValue(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
}

describe('RequestEditor', () => {
  it('highlights templates, shows the resolved base_url, and surfaces engine problems for the file', async () => {
    const doc = documentOf(
      {
        method: 'POST',
        url: '{{inputs.base_url}}/auth/login',
        headers: { Authorization: 'Bearer {{inputs.token}}', 'Content-Type': 'application/json' },
        body: { qty: '{{inputs.qty}}' },
        inputs: { base_url: {}, token: {}, qty: { default: '1' } },
        outputs: {},
      },
      { baseUrl: { value: 'https://auth.dev', source: 'service' } },
    )
    await openRequest(doc, {
      problems: [{ message: 'workflow main, step login: broken binding', file: 'requests/login.json' }],
    })

    expect(screen.getByLabelText('URL')).toHaveValue('{{inputs.base_url}}/auth/login')
    const urlTemplate = screen.getByText('{{inputs.base_url}}')
    expect(urlTemplate).toHaveClass('tpl', 'ref-inputs')
    expect(screen.getByText(/broken binding/)).toBeInTheDocument()
    expect(screen.getByLabelText('JSON body')).toHaveValue('{\n  "qty": "{{inputs.qty}}"\n}')
    const bodyTemplate = screen.getByText('{{inputs.qty}}')
    expect(bodyTemplate).toHaveClass('tpl', 'ref-inputs')

    const requestTabs = screen.getByRole('tablist', { name: 'Request parts' })
    await userEvent.click(within(requestTabs).getByRole('tab', { name: /Headers/ }))
    expect(screen.getByText('{{inputs.token}}')).toHaveClass('tpl', 'ref-inputs')
    expect(screen.getByText(/Authorization and Cookie values print as/)).toHaveTextContent(
      'Authorization and Cookie values print as *** in run logs.',
    )

    await userEvent.click(within(requestTabs).getByRole('tab', { name: /Inputs/ }))
    expect(screen.getByText('https://auth.dev')).toBeInTheDocument()
    expect(screen.getByText(/service override/)).toBeInTheDocument()
  })

  it('edits method, url, headers, body, inputs and outputs and saves with Ctrl+S', async () => {
    const doc = documentOf({
      method: 'GET',
      url: 'http://old',
      headers: { 'X-Old': '1' },
      inputs: { qty: { default: 1 }, username: {} },
      outputs: { existing: { from: 'status' } },
    })
    const { user, saveRequest } = await openRequest(doc)

    await user.selectOptions(screen.getByLabelText('Method'), 'POST')
    changeValue('URL', '{{inputs.base_url}}/v2')
    expect(screen.getByLabelText('JSON body')).toHaveValue('{}')

    const requestTabs = screen.getByRole('tablist', { name: 'Request parts' })
    await user.click(within(requestTabs).getByRole('tab', { name: /Headers/ }))
    changeValue('Header name 1', 'Content-Type')
    changeValue('Header value 1', 'application/json')
    await user.click(screen.getByRole('button', { name: /Add header/ }))
    changeValue('Header name 2', 'X-Demo')
    changeValue('Header value 2', '{{inputs.demo}}')

    await user.click(within(requestTabs).getByRole('tab', { name: 'Body' }))
    changeValue('JSON body', '{"username":"{{inputs.username}}"}')

    await user.click(within(requestTabs).getByRole('tab', { name: /Inputs/ }))
    changeValue('Default for qty', '2')
    await user.click(screen.getByRole('button', { name: /Add input/ }))
    changeValue('Input name 3', 'demo')
    await user.click(screen.getByLabelText('Required for demo'))
    changeValue('Default for demo', '"hello"')

    await user.click(within(requestTabs).getByRole('tab', { name: /Outputs/ }))
    await user.click(screen.getByRole('button', { name: /Add output/ }))
    changeValue('Output name 2', 'token')
    changeValue('Output path token', '$.token')

    await user.keyboard('{Control>}s{/Control}')

    await waitFor(() => expect(saveRequest).toHaveBeenCalledTimes(1))
    expect(saveRequest).toHaveBeenCalledWith('/ws/auth', 'requests/login.json', null, {
      method: 'POST',
      url: '{{inputs.base_url}}/v2',
      headers: {
        'Content-Type': 'application/json',
        'X-Demo': '{{inputs.demo}}',
      },
      body: { username: '{{inputs.username}}' },
      inputs: {
        qty: { default: 2 },
        username: {},
        demo: { default: 'hello' },
      },
      outputs: {
        existing: { from: 'status' },
        token: { from: 'body', path: '$.token' },
      },
    })
  })

  it('prompts for missing inputs, sends with current values, renders a JSON tree and adds an extractor', async () => {
    const doc = documentOf(
      {
        method: 'POST',
        url: '{{inputs.base_url}}/orders',
        headers: { 'Content-Type': 'application/json' },
        body: { sku: '{{inputs.sku}}' },
        inputs: { base_url: {}, token: {}, sku: {} },
        outputs: {},
      },
      {
        baseUrl: { value: 'https://api.workspace', source: 'workspace' },
        injectedInputs: ['base_url'],
      },
    )
    let resolveSend!: (value: RequestResponse) => void
    const sendRequest = vi.fn(
      (_payload: SendRequestPayload) =>
        new Promise<RequestResponse>((resolve) => {
          resolveSend = resolve
        }),
    )
    const { user, saveRequest } = await openRequest(doc, { sendRequest })

    await user.click(screen.getByRole('button', { name: /^Send / }))

    const prompt = screen.getByRole('dialog', { name: 'Inputs needed' })
    expect(within(prompt).getByLabelText('Value for token')).toBeInTheDocument()
    expect(within(prompt).getByLabelText('Value for sku')).toBeInTheDocument()
    expect(within(prompt).queryByLabelText('Value for base_url')).not.toBeInTheDocument()
    await user.type(within(prompt).getByLabelText('Value for token'), 'tok')
    await user.type(within(prompt).getByLabelText('Value for sku'), 'SKU-9')
    await user.click(within(prompt).getByRole('button', { name: 'Send request' }))

    expect(screen.getByText('Sending…')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Response' }).closest('.panel')).toHaveAttribute(
      'aria-busy',
      'true',
    )
    await waitFor(() => expect(sendRequest).toHaveBeenCalledTimes(1))
    expect(sendRequest).toHaveBeenCalledWith({
      serviceDir: '/ws/auth',
      file: 'requests/login.json',
      workspace: null,
      request: {
        method: 'POST',
        url: '{{inputs.base_url}}/orders',
        headers: { 'Content-Type': 'application/json' },
        body: { sku: '{{inputs.sku}}' },
        inputs: { base_url: {}, token: {}, sku: {} },
      },
      inputs: { token: 'tok', sku: 'SKU-9' },
    })

    await act(async () => {
      resolveSend(response)
    })

    expect(screen.getByText('201 Created')).toBeInTheDocument()
    expect(screen.getByText('64 ms')).toBeInTheDocument()
    expect(screen.getByText('32 B')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Response' }).closest('.panel')).toHaveAttribute(
      'aria-busy',
      'false',
    )

    const valueButton = screen.getByRole('button', {
      name: '$.id equals "ord_1". Create extractor',
    })
    await user.click(valueButton)
    expect(screen.getByText('$.id')).toBeInTheDocument()
    expect(screen.getByLabelText('Output name')).toHaveValue('id')
    changeValue('Output name', 'order_id')
    await user.click(screen.getByRole('button', { name: /Add extractor/ }))

    const requestTabs = screen.getByRole('tablist', { name: 'Request parts' })
    expect(within(requestTabs).getByRole('tab', { name: /Outputs/ })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByLabelText('Output name 1')).toHaveValue('order_id')
    expect(screen.getByLabelText('Output path order_id')).toHaveValue('$.id')

    const responseTabs = screen.getByRole('tablist', { name: 'Response parts' })
    await user.click(within(responseTabs).getByRole('tab', { name: /Headers/ }))
    expect(screen.getByText('set-cookie')).toBeInTheDocument()
    expect(screen.getByText('***')).toBeInTheDocument()
    expect(screen.queryByText('session=secret')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /^Save / }))
    await waitFor(() => expect(saveRequest).toHaveBeenCalledTimes(1))
    expect(saveRequest.mock.calls[0][3].outputs).toEqual({
      order_id: { from: 'body', path: '$.id' },
    })
  })

  it('drops stale input values and recomputes the prompt after editing inputs between sends', async () => {
    const doc = documentOf({
      method: 'GET',
      url: 'http://x/{{inputs.token}}',
      inputs: { token: {} },
      outputs: {},
    })
    const sendRequest = vi.fn(async (_payload: SendRequestPayload) => ({
      ...response,
      status: 200,
      json: {},
    }))
    const { user } = await openRequest(doc, { sendRequest })

    await user.click(screen.getByRole('button', { name: /^Send / }))
    let prompt = screen.getByRole('dialog', { name: 'Inputs needed' })
    await user.type(within(prompt).getByLabelText('Value for token'), 'tok')
    await user.click(within(prompt).getByRole('button', { name: 'Send request' }))
    await waitFor(() => expect(sendRequest).toHaveBeenCalledTimes(1))
    expect(sendRequest.mock.calls[0][0].inputs).toEqual({ token: 'tok' })

    const requestTabs = screen.getByRole('tablist', { name: 'Request parts' })
    await user.click(within(requestTabs).getByRole('tab', { name: /Inputs/ }))
    changeValue('Input name 1', 'key')
    await user.click(screen.getByRole('button', { name: /^Send / }))

    prompt = screen.getByRole('dialog', { name: 'Inputs needed' })
    expect(within(prompt).getByLabelText('Value for key')).toBeInTheDocument()
    expect(within(prompt).queryByLabelText('Value for token')).not.toBeInTheDocument()
    await user.type(within(prompt).getByLabelText('Value for key'), 'new')
    await user.click(within(prompt).getByRole('button', { name: 'Send request' }))

    await waitFor(() => expect(sendRequest).toHaveBeenCalledTimes(2))
    expect(sendRequest.mock.calls[1][0].inputs).toEqual({ key: 'new' })
  })

  it('shows controlled validation and transport errors and never calls send for an invalid body', async () => {
    const doc = documentOf({
      method: 'POST',
      url: 'http://x/orders',
      body: {},
      inputs: {},
      outputs: {},
    })
    const { user, sendRequest, saveRequest } = await openRequest(doc, {
      sendRequest: async () => {
        throw new Error('request to `http://x/orders` failed: connection refused')
      },
    })

    changeValue('JSON body', '{ nope')
    await user.click(screen.getByRole('button', { name: /^Send / }))
    expect(screen.getByRole('alert')).toHaveTextContent('JSON body is not valid JSON')
    expect(sendRequest).not.toHaveBeenCalled()

    await user.click(screen.getByRole('button', { name: /^Save / }))
    expect(saveRequest).not.toHaveBeenCalled()

    changeValue('JSON body', '{}')
    await user.click(screen.getByRole('button', { name: /^Send / }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'request to `http://x/orders` failed: connection refused',
    )
  })

  it('shows engine save errors as controlled messages', async () => {
    const doc = documentOf({ method: 'GET', url: 'http://x', inputs: {}, outputs: {} })
    const { user } = await openRequest(doc, {
      saveRequest: async () => {
        throw new Error('invalid request: unknown field `surprise`')
      },
    })

    await user.click(screen.getByRole('button', { name: /^Save / }))

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'invalid request: unknown field `surprise`',
    )
  })
})
