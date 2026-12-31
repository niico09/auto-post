import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { App } from '../App'
import { PreferencesProvider } from '../preferences/PreferencesContext'
import type { JsonValue } from '../request/types'
import type { WorkspaceGateway } from '../workspace/gateway'
import type { ServiceSummary, WorkspaceSummary } from '../workspace/types'
import { MethodBadge } from '../shared/identity'

function service(name: string, problems = 0): ServiceSummary {
  return {
    name,
    dir: `/ws/${name}`,
    requests: [{ name: `${name}_get`, file: `requests/${name}_get.json`, method: 'GET', url: '/x' }],
    workflows: [{ name: `${name}_flow`, file: `workflows/${name}_flow.json`, steps: 3 }],
    problems: Array.from({ length: problems }, (_, i) => ({ message: `problem ${i}`, file: null })),
  }
}

function fakeGateway(
  services: ServiceSummary[],
  overrides: Partial<WorkspaceGateway> = {},
): WorkspaceGateway {
  return {
    openService: async (dir) => {
      const hit = services.find((s) => s.dir === dir)
      if (!hit) throw new Error(`not a project: ${dir}`)
      return hit
    },
    openWorkspace: async (path) => {
      throw new Error(`not a workspace: ${path}`)
    },
    pickServiceFolder: async () => null,
    pickWorkspaceFile: async () => null,
    readRequest: async (serviceDir, file) => ({
      name: file.replace(/^requests\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      request: { method: 'GET', url: '/x', headers: {}, inputs: {}, outputs: {} },
      baseUrl: { value: null, source: null },
      injectedInputs: [],
    }),
    saveRequest: async (serviceDir, file, _workspace, request) => ({
      name: file.replace(/^requests\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      request,
      baseUrl: { value: null, source: null },
      injectedInputs: [],
    }),
    sendRequest: async () => ({
      status: 200,
      durationMs: 1,
      sizeBytes: 2,
      headers: {},
      body: '{}',
      json: {},
    }),
    readWorkflow: async (serviceDir, file) => ({
      name: file.replace(/^workflows\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      service: serviceDir.split('/').pop() ?? '',
      workflow: { steps: [] },
      catalog: [],
      globals: [],
    }),
    saveWorkflow: async (serviceDir, file, _workspace, workflow: JsonValue) => ({
      name: file.replace(/^workflows\//, '').replace(/\.json$/, ''),
      file,
      serviceDir,
      service: serviceDir.split('/').pop() ?? '',
      workflow,
      catalog: [],
      globals: [],
    }),
    validateWorkflow: async () => [],
    ...overrides,
  }
}

function workspaceSummary(): WorkspaceSummary {
  return {
    path: '/ws/auto-post.workspace.json',
    services: [
      {
        name: 'auth',
        dir: '/ws/auth',
        hue: 265,
        enabled: true,
        requests: [{ name: 'auth_get', file: 'requests/auth_get.json', method: 'GET', url: '/x' }],
        workflows: [{ name: 'auth_flow', file: 'workflows/auth_flow.json', steps: 3 }],
      },
      {
        name: 'orders',
        dir: '/ws/orders',
        hue: 195,
        enabled: true,
        requests: [{ name: 'orders_get', file: 'requests/orders_get.json', method: 'GET', url: '/x' }],
        workflows: [{ name: 'orders_flow', file: 'workflows/orders_flow.json', steps: 3 }],
      },
    ],
    problems: [
      {
        service: 'orders',
        workflow: 'orders_flow',
        step: 'ghost',
        message: 'unknown service "billing" in reference "billing:charge"',
      },
    ],
    environments: ['dev', 'prod'],
    defaultEnvironment: 'dev',
  }
}

async function renderWith(services: ServiceSummary[]) {
  localStorage.setItem('auto-post.services', JSON.stringify(services.map((s) => s.dir)))
  render(<App gateway={fakeGateway(services)} />)
  await screen.findByRole('button', { name: /Switch to orders/ })
}

beforeEach(() => localStorage.clear())

describe('AppShell', () => {
  it('shows the welcome screen when no service is open', () => {
    render(<App gateway={fakeGateway([])} />)

    expect(screen.getByRole('heading', { name: 'Every service, one workspace.' })).toBeInTheDocument()
  })

  it('reopens stored services and lists them all in the sidebar', async () => {
    await renderWith([service('auth', 2), service('orders')])

    const nav = screen.getByRole('navigation', { name: 'Workspace' })
    expect(within(nav).getByText('auth_get')).toBeInTheDocument()
    expect(within(nav).getByText('orders_flow')).toBeInTheDocument()
    expect(within(nav).getByText('2 services · 2 problems')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Switch to auth, 2 problems' })).toBeInTheDocument()
  })

  it('opens files of different services as tabs', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.click(screen.getByRole('button', { name: /auth_get/ }))
    await user.click(screen.getByRole('button', { name: /orders_flow/ }))

    const tabs = screen.getAllByRole('tab')
    expect(tabs.map((t) => t.textContent)).toEqual(['AUauth_getin auth', 'ORorders_flowin orders'])
    expect(tabs[1]).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('heading', { level: 1, name: 'orders_flow' })).toBeInTheDocument()
  })

  it('filters files across every service', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.type(screen.getByLabelText('Filter requests and workflows in all services'), 'orders_g')

    const nav = screen.getByRole('navigation', { name: 'Workspace' })
    expect(within(nav).getByText('orders_get')).toBeInTheDocument()
    expect(within(nav).queryByText('auth_get')).not.toBeInTheDocument()
  })

  it('Alt+2 focuses the second service and collapses the others', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.keyboard('{Alt>}2{/Alt}')

    expect(screen.getByRole('button', { name: 'Switch to orders' })).toHaveAttribute('aria-pressed', 'true')
    const toggles = screen.getAllByRole('button', { expanded: false })
    expect(toggles.map((t) => t.textContent)).toEqual(['AUauth'])
    expect(screen.getByRole('status')).toHaveTextContent('Focused orders.')
  })

  it('toggles reduce motion and stores the choice', async () => {
    const user = userEvent.setup()
    render(<App gateway={fakeGateway([])} />)

    await user.click(screen.getByRole('button', { name: 'Reduce motion' }))

    expect(document.documentElement.dataset.motion).toBe('reduce')
    expect(JSON.parse(localStorage.getItem('auto-post.preferences')!)).toMatchObject({ motion: 'reduce' })
  })

  it('applies stored preferences before the tree renders', () => {
    localStorage.setItem('auto-post.preferences', JSON.stringify({ theme: 'light', density: 'compact', motion: 'reduce' }))
    let seen: string | undefined
    function Probe() {
      seen = document.documentElement.dataset.theme
      return null
    }

    render(<PreferencesProvider><Probe /></PreferencesProvider>)

    expect(seen).toBe('light')
  })

  it('keeps every stored directory when one service fails to reopen', async () => {
    localStorage.setItem('auto-post.services', JSON.stringify(['/ws/auth', '/ws/orders']))
    const gateway = fakeGateway([], {
      openService: async (dir) => {
        if (dir === '/ws/auth') throw new Error('folder gone')
        return service('orders')
      },
    })
    render(<App gateway={gateway} />)

    expect(await screen.findByText('Could not open service')).toBeInTheDocument()
    await screen.findByRole('button', { name: 'Switch to orders' })
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem('auto-post.services')!)).toEqual(['/ws/auth', '/ws/orders'])
    })
  })

  it('reports a picker failure instead of leaving an unhandled rejection', async () => {
    const user = userEvent.setup()
    const gateway = fakeGateway([], {
      pickServiceFolder: async () => {
        throw new Error('dialog crashed')
      },
    })
    render(<App gateway={gateway} />)

    await user.click(screen.getAllByRole('button', { name: 'Add service folder' })[0])

    expect(await screen.findByText('Could not pick a folder')).toBeInTheDocument()
  })

  it('Ctrl+K opens the palette and selecting a request and a workflow opens them', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.keyboard('{Control>}k{/Control}')
    expect(screen.getByRole('dialog')).toBeInTheDocument()

    await user.click(screen.getByRole('option', { name: /auth_get/ }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.getByRole('tab', { name: /auth_get/ })).toHaveAttribute('aria-selected', 'true')

    await user.keyboard('{Control>}k{/Control}')
    await user.click(screen.getByRole('option', { name: /orders_flow/ }))
    expect(screen.getByRole('tab', { name: /orders_flow/ })).toHaveAttribute('aria-selected', 'true')
  })

  it('Ctrl+P opens the palette in files-only mode', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.keyboard('{Control>}p{/Control}')

    expect(screen.getByPlaceholderText('Go to file in any service…')).toBeInTheDocument()
    expect(screen.queryByRole('option', { name: /Add service folder/ })).not.toBeInTheDocument()
  })

  it('Ctrl+W and the tab close button close the active tab', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])

    await user.click(screen.getByRole('button', { name: /auth_get/ }))
    await user.click(screen.getByRole('button', { name: /orders_flow/ }))
    const openTabs = () => within(screen.getByRole('tablist', { name: 'Open files' })).getAllByRole('tab')
    expect(openTabs()).toHaveLength(2)

    await user.keyboard('{Control>}w{/Control}')
    expect(openTabs().map((t) => t.textContent)).toEqual(['AUauth_getin auth'])

    await user.click(screen.getByRole('button', { name: 'Close auth_get' }))
    expect(screen.queryByRole('tab')).not.toBeInTheDocument()
  })

  it('/ focuses the filter unless typing in a field, and Escape clears it', async () => {
    const user = userEvent.setup()
    await renderWith([service('auth'), service('orders')])
    const filter = screen.getByLabelText('Filter requests and workflows in all services')

    filter.blur()
    await user.keyboard('/')
    expect(filter).toHaveFocus()

    await user.type(filter, 'auth/g')
    expect(filter).toHaveValue('auth/g')

    await user.keyboard('{Escape}')
    expect(filter).toHaveValue('')
  })

  it('Validate re-reads services and updates the problem count', async () => {
    const user = userEvent.setup()
    let problems = 0
    const auth = service('auth')
    const gateway = fakeGateway([], {
      openService: async () => ({
        ...auth,
        problems: Array.from({ length: problems }, (_, i) => ({ message: `p${i}`, file: null })),
      }),
    })
    localStorage.setItem('auto-post.services', JSON.stringify([auth.dir]))
    render(<App gateway={gateway} />)
    await screen.findByRole('button', { name: 'Switch to auth' })

    expect(screen.getByRole('button', { name: /^Valid/ })).toBeInTheDocument()

    problems = 1
    await user.click(screen.getByRole('button', { name: /^Valid/ }))

    expect(await screen.findByRole('button', { name: /^1 problem/ })).toBeInTheDocument()
  })

  it('loads a stored workspace and uses its hues and problems in rail, sidebar and palette', async () => {
    const user = userEvent.setup()
    localStorage.setItem('auto-post.workspace', '/ws/auto-post.workspace.json')
    render(<App gateway={fakeGateway([], { openWorkspace: async () => workspaceSummary() })} />)

    const orders = await screen.findByRole('button', { name: 'Switch to orders, 1 problem' })
    const auth = screen.getByRole('button', { name: 'Switch to auth' })
    expect(auth.getAttribute('style')).toContain('--sh: 265')
    expect(orders.getAttribute('style')).toContain('--sh: 195')
    const nav = screen.getByRole('navigation', { name: 'Workspace' })
    expect(within(nav).getByText('2 services · 1 problem')).toBeInTheDocument()
    await waitFor(() => {
      expect(localStorage.getItem('auto-post.workspace')).toBe('/ws/auto-post.workspace.json')
    })

    await user.keyboard('{Control>}k{/Control}')
    expect(screen.getByRole('option', { name: /orders_get/ })).toBeInTheDocument()
    expect(screen.getByRole('option', { name: /Show problems/ })).toBeInTheDocument()
  })

  it('groups problems by service and jumps to the offending workflow', async () => {
    const user = userEvent.setup()
    localStorage.setItem('auto-post.workspace', '/ws/auto-post.workspace.json')
    render(<App gateway={fakeGateway([], { openWorkspace: async () => workspaceSummary() })} />)
    await screen.findByRole('button', { name: 'Switch to orders, 1 problem' })

    await user.click(screen.getByRole('button', { name: /^Problems/ }))

    expect(screen.getByRole('heading', { level: 1, name: 'Problems' })).toBeInTheDocument()
    expect(screen.getByText('1 error in 1 of 2 services')).toBeInTheDocument()
    expect(screen.getByRole('table', { name: 'Validation problems grouped by service' })).toBeInTheDocument()
    expect(screen.getByText('No problems')).toBeInTheDocument()
    expect(screen.getByText('unknown service "billing" in reference "billing:charge"')).toBeInTheDocument()
    expect(screen.getByText('orders / orders_flow / ghost')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Jump to orders:orders_flow step ghost (problem 1)' }))

    expect(screen.getByRole('tab', { name: /orders_flow/ })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('heading', { level: 1, name: 'orders_flow' })).toBeInTheDocument()
  })

  it('Validate with an open workspace reloads it and updates the problems', async () => {
    const user = userEvent.setup()
    let broken = true
    let calls = 0
    localStorage.setItem('auto-post.workspace', '/ws/auto-post.workspace.json')
    const gateway = fakeGateway([], {
      openWorkspace: async () => {
        calls += 1
        const base = workspaceSummary()
        return broken ? base : { ...base, problems: [] }
      },
    })
    render(<App gateway={gateway} />)
    await screen.findByRole('button', { name: 'Switch to orders, 1 problem' })

    broken = false
    await user.click(screen.getByRole('button', { name: /^1 problem/ }))

    expect(await screen.findByRole('button', { name: 'Switch to orders' })).toBeInTheDocument()
    expect(calls).toBe(2)
    await user.click(screen.getByRole('button', { name: /^Problems/ }))
    expect(screen.getByText('No problems in 2 services')).toBeInTheDocument()
  })

  it('opens a workspace file picked from the welcome screen', async () => {
    const user = userEvent.setup()
    const gateway = fakeGateway([], {
      openWorkspace: async () => workspaceSummary(),
      pickWorkspaceFile: async () => '/ws/auto-post.workspace.json',
    })
    render(<App gateway={gateway} />)

    await user.click(screen.getByRole('button', { name: 'Open workspace…' }))

    expect(await screen.findByRole('button', { name: 'Switch to auth' })).toBeInTheDocument()
    expect(localStorage.getItem('auto-post.workspace')).toBe('/ws/auto-post.workspace.json')
  })

  it('gives OPTIONS requests their own method badge class', () => {
    render(<MethodBadge method="OPTIONS" />)

    const badge = screen.getByText('OPTIONS')
    expect(badge).toHaveClass('m', 'm-options')
  })
})
