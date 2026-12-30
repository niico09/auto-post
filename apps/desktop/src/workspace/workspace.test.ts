import type { ServiceSummary, WorkspaceSummary } from './types'
import {
  activeFile,
  emptyWorkspace,
  filterServices,
  initials,
  mapWorkspace,
  orderedServices,
  problemTarget,
  problemsByService,
  resolveFile,
  serviceHue,
  tabKey,
  totalProblems,
  workspaceReducer,
  type WorkspaceState,
} from './workspace'

function service(name: string, overrides: Partial<ServiceSummary> = {}): ServiceSummary {
  return {
    name,
    dir: `/ws/${name}`,
    requests: [{ name: 'login', file: 'requests/login.json', method: 'POST', url: '/auth/login' }],
    workflows: [{ name: `${name}-flow`, file: `workflows/${name}-flow.json`, steps: 2 }],
    problems: [],
    ...overrides,
  }
}

function withServices(...names: string[]): WorkspaceState {
  return names.reduce(
    (state, name) => workspaceReducer(state, { type: 'serviceOpened', service: service(name) }),
    emptyWorkspace,
  )
}

describe('workspaceReducer', () => {
  it('adds services in opening order and refreshes one opened twice', () => {
    let state = withServices('auth', 'orders')
    const refreshed = service('auth', { problems: [{ message: 'boom', file: null }] })

    state = workspaceReducer(state, { type: 'serviceOpened', service: refreshed })

    expect(state.services.map((s) => s.name)).toEqual(['auth', 'orders'])
    expect(state.services[0].problems).toHaveLength(1)
  })

  it('focusing a service collapses every other one and expands it', () => {
    let state = withServices('auth', 'orders', 'payments')
    state = workspaceReducer(state, { type: 'collapseToggled', dir: '/ws/orders' })

    state = workspaceReducer(state, { type: 'serviceFocused', dir: '/ws/orders' })

    expect(state.focused).toBe('/ws/orders')
    expect(state.collapsed).toEqual(['/ws/auth', '/ws/payments'])
  })

  it('pinned services are listed first', () => {
    let state = withServices('auth', 'orders', 'payments')

    state = workspaceReducer(state, { type: 'pinToggled', dir: '/ws/payments' })

    expect(orderedServices(state).map((s) => s.name)).toEqual(['payments', 'auth', 'orders'])
    state = workspaceReducer(state, { type: 'pinToggled', dir: '/ws/payments' })
    expect(orderedServices(state).map((s) => s.name)).toEqual(['auth', 'orders', 'payments'])
  })

  it('opening a file adds one tab and activates it', () => {
    let state = withServices('auth')
    const ref = { serviceDir: '/ws/auth', file: 'requests/login.json' }

    state = workspaceReducer(state, { type: 'fileOpened', ref })
    state = workspaceReducer(state, { type: 'fileOpened', ref })

    expect(state.tabs).toEqual([ref])
    expect(state.activeTab).toBe(tabKey(ref))
  })

  it('closing the active tab activates its neighbour', () => {
    let state = withServices('auth', 'orders')
    const a = { serviceDir: '/ws/auth', file: 'requests/login.json' }
    const b = { serviceDir: '/ws/orders', file: 'requests/login.json' }
    state = workspaceReducer(state, { type: 'fileOpened', ref: a })
    state = workspaceReducer(state, { type: 'fileOpened', ref: b })

    state = workspaceReducer(state, { type: 'tabClosed', key: tabKey(b) })

    expect(state.tabs).toEqual([a])
    expect(state.activeTab).toBe(tabKey(a))
    state = workspaceReducer(state, { type: 'tabClosed', key: tabKey(a) })
    expect(state.activeTab).toBeNull()
  })

  it('clearing collapsed expands every service at once', () => {
    let state = withServices('auth', 'orders')
    state = workspaceReducer(state, { type: 'serviceFocused', dir: '/ws/auth' })

    state = workspaceReducer(state, { type: 'collapsedCleared' })

    expect(state.collapsed).toEqual([])
  })

  it('closing a service drops its tabs, pin and focus', () => {
    let state = withServices('auth', 'orders')
    state = workspaceReducer(state, { type: 'fileOpened', ref: { serviceDir: '/ws/auth', file: 'x.json' } })
    state = workspaceReducer(state, { type: 'pinToggled', dir: '/ws/auth' })
    state = workspaceReducer(state, { type: 'serviceFocused', dir: '/ws/auth' })

    state = workspaceReducer(state, { type: 'serviceClosed', dir: '/ws/auth' })

    expect(state.services.map((s) => s.name)).toEqual(['orders'])
    expect(state.tabs).toEqual([])
    expect(state.activeTab).toBeNull()
    expect(state.pinned).toEqual([])
    expect(state.focused).toBeNull()
  })
})

describe('filterServices', () => {
  it('keeps only matching files, case-insensitively, across services', () => {
    const services = [service('auth'), service('orders')]

    const result = filterServices(services, 'ORDERS-F')

    expect(result).toHaveLength(1)
    expect(result[0].name).toBe('orders')
    expect(result[0].requests).toEqual([])
    expect(result[0].workflows.map((w) => w.name)).toEqual(['orders-flow'])
  })

  it('keeps every file of a service whose name matches', () => {
    const result = filterServices([service('payments')], 'pay')

    expect(result[0].requests).toHaveLength(1)
  })

  it('returns services untouched for a blank query', () => {
    const services = [service('auth')]

    expect(filterServices(services, '  ')).toBe(services)
  })
})

describe('initials', () => {
  it('uses the first two letters of the name, uppercased', () => {
    expect(initials('auth-service')).toBe('AU')
    expect(initials('x')).toBe('X')
  })
})

describe('totalProblems', () => {
  it('adds up the problems of every service', () => {
    const services = [
      service('auth', { problems: [{ message: 'a', file: null }, { message: 'b', file: null }] }),
      service('orders'),
      service('payments', { problems: [{ message: 'c', file: null }] }),
    ]

    expect(totalProblems(services)).toBe(3)
  })
})

describe('activeFile', () => {
  it('resolves the file of the active tab', () => {
    let state = withServices('auth')
    const ref = { serviceDir: '/ws/auth', file: 'requests/login.json' }
    state = workspaceReducer(state, { type: 'fileOpened', ref })

    expect(activeFile(state)?.entry.name).toBe('login')
    state = workspaceReducer(state, { type: 'tabClosed', key: tabKey(ref) })
    expect(activeFile(state)).toBeNull()
  })
})

describe('resolveFile', () => {
  it('finds the service and entry of an open file', () => {
    const services = [service('auth')]

    const hit = resolveFile(services, { serviceDir: '/ws/auth', file: 'workflows/auth-flow.json' })

    expect(hit?.service.name).toBe('auth')
    expect(hit?.kind).toBe('workflow')
    expect(hit?.entry.name).toBe('auth-flow')
  })

  it('returns null when the file or service is gone', () => {
    expect(resolveFile([service('auth')], { serviceDir: '/ws/auth', file: 'nope.json' })).toBeNull()
    expect(resolveFile([], { serviceDir: '/ws/auth', file: 'requests/login.json' })).toBeNull()
  })
})

describe('mapWorkspace', () => {
  const summary: WorkspaceSummary = {
    path: '/ws/auto-post.workspace.json',
    services: [
      {
        name: 'auth',
        dir: '/ws/auth',
        hue: 265,
        enabled: true,
        requests: [{ name: 'login', file: 'requests/login.json', method: 'POST', url: '/login' }],
        workflows: [{ name: 'refresh', file: 'workflows/refresh.json', steps: 1 }],
      },
      {
        name: 'orders',
        dir: '/ws/orders',
        hue: 195,
        enabled: false,
        requests: [{ name: 'place', file: 'requests/place.json', method: 'POST', url: '/place' }],
        workflows: [{ name: 'main', file: 'workflows/main.json', steps: 2 }],
      },
    ],
    problems: [
      {
        service: 'orders',
        workflow: 'main',
        step: 'ghost',
        message: 'unknown service "billing" in reference "billing:charge"',
      },
    ],
    environments: ['dev', 'prod'],
    defaultEnvironment: 'dev',
  }

  it('keeps service identity and attaches each workspace problem to its service', () => {
    const mapped = mapWorkspace(summary)

    expect(mapped.workspace).toEqual({
      path: '/ws/auto-post.workspace.json',
      environments: ['dev', 'prod'],
      defaultEnvironment: 'dev',
    })
    expect(mapped.services.map((s) => [s.name, s.hue, s.enabled])).toEqual([
      ['auth', 265, true],
      ['orders', 195, false],
    ])
    expect(mapped.services[0].problems).toEqual([])
    expect(mapped.services[1].problems).toEqual([
      {
        message: 'unknown service "billing" in reference "billing:charge"',
        file: null,
        workflow: 'main',
        step: 'ghost',
      },
    ])
  })

  it('opening a workspace replaces stale services and drops tabs of missing ones', () => {
    let state = workspaceReducer(emptyWorkspace, {
      type: 'serviceOpened',
      service: service('old'),
    })
    state = workspaceReducer(state, {
      type: 'fileOpened',
      ref: { serviceDir: '/ws/old', file: 'requests/login.json' },
    })

    state = workspaceReducer(state, { type: 'workspaceOpened', summary })

    expect(state.workspace?.path).toBe('/ws/auto-post.workspace.json')
    expect(state.services.map((s) => s.name)).toEqual(['auth', 'orders'])
    expect(state.tabs).toEqual([])
    expect(state.activeTab).toBeNull()
  })

  it('keeps tabs and layout of surviving services and drops orphaned ones', () => {
    const ref = { serviceDir: '/ws/auth', file: 'requests/login.json' }
    let state = withServices('auth', 'orders', 'old')
    state = workspaceReducer(state, { type: 'fileOpened', ref })
    state = workspaceReducer(state, { type: 'pinToggled', dir: '/ws/orders' })
    state = workspaceReducer(state, { type: 'pinToggled', dir: '/ws/old' })
    state = workspaceReducer(state, { type: 'collapseToggled', dir: '/ws/orders' })
    state = workspaceReducer(state, { type: 'collapseToggled', dir: '/ws/old' })
    state = workspaceReducer(state, { type: 'serviceFocused', dir: '/ws/auth' })

    state = workspaceReducer(state, { type: 'workspaceOpened', summary })

    expect(state.workspace?.path).toBe('/ws/auto-post.workspace.json')
    expect(state.services.map((s) => s.name)).toEqual(['auth', 'orders'])
    expect(state.tabs).toEqual([ref])
    expect(state.activeTab).toBe(tabKey(ref))
    expect(state.pinned).toEqual(['/ws/orders'])
    expect(state.collapsed).toEqual(['/ws/orders'])
    expect(state.focused).toBe('/ws/auth')
  })

  it('workspaceCleared forgets workspace metadata but keeps the services', () => {
    let state = workspaceReducer(emptyWorkspace, { type: 'workspaceOpened', summary })
    const services = state.services

    state = workspaceReducer(state, { type: 'workspaceCleared' })

    expect(state.workspace).toBeNull()
    expect(state.services).toBe(services)
    expect(state.services.map((s) => s.name)).toEqual(['auth', 'orders'])
  })
})

describe('serviceHue', () => {
  it('prefers the workspace hue and falls back to a stable name-derived hue', () => {
    expect(serviceHue('auth', 265)).toBe(265)
    const derived = serviceHue('auth')
    expect(derived).toBeGreaterThanOrEqual(0)
    expect(derived).toBeLessThanOrEqual(359)
    expect(serviceHue('auth', undefined)).toBe(derived)
  })
})

describe('problemsByService', () => {
  it('lists every service in order, including clean ones', () => {
    const services = [
      service('auth'),
      service('orders', { problems: [{ message: 'boom', file: null, workflow: 'main', step: 'ghost' }] }),
    ]

    const groups = problemsByService(services)

    expect(groups.map((g) => [g.service.name, g.problems.length])).toEqual([
      ['auth', 0],
      ['orders', 1],
    ])
  })
})

describe('problemTarget', () => {
  const auth = service('auth')

  it('points a workflow problem at its workflow file', () => {
    expect(
      problemTarget(auth, {
        message: 'boom',
        file: null,
        workflow: 'auth-flow',
        step: 's1',
      }),
    ).toEqual({ serviceDir: '/ws/auth', file: 'workflows/auth-flow.json' })
  })

  it('returns null when the problem has no matching workflow', () => {
    expect(problemTarget(auth, { message: 'boom', file: null })).toBeNull()
    expect(
      problemTarget(auth, { message: 'boom', file: null, workflow: 'missing' }),
    ).toBeNull()
  })
})
