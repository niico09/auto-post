import { describe, expect, it } from 'vitest'
import {
  addRecoveryRule,
  addStep,
  bindingDisplay,
  bindingScope,
  bindingUnknownReferences,
  bindingValidation,
  bindingValue,
  catalogWithDraft,
  extractBadReferences,
  filterProblems,
  formatReference,
  removeBinding,
  removeRecoveryRule,
  renameRecoveryRule,
  resolveTarget,
  scopeOptions,
  setBinding,
  setStepTarget,
  splitReference,
  stepProblems,
  updateRecoveryRule,
  type ScopeOption,
} from './editor'
import { isInputRequired, parseWorkflow, serializeWorkflow, type WorkflowDef } from './model'
import type { WorkflowDocument, WorkflowProblem, WorkflowTarget } from './types'

function target(overrides: Partial<WorkflowTarget> & Pick<WorkflowTarget, 'service' | 'kind' | 'name'>): WorkflowTarget {
  return {
    method: overrides.kind === 'request' ? 'POST' : null,
    inputs: [],
    outputs: [],
    ...overrides,
  }
}

const catalog: WorkflowTarget[] = [
  target({ service: 'auth', kind: 'workflow', name: 'login', inputs: [{ name: 'username', required: true }], outputs: ['token'] }),
  target({ service: 'orders', kind: 'request', name: 'create_order', method: 'POST', inputs: [{ name: 'token', required: true }, { name: 'sku', required: true }], outputs: ['order_id'] }),
  target({ service: 'orders', kind: 'workflow', name: 'checkout', inputs: [{ name: 'sku', required: true }, { name: 'qty', required: false }], outputs: ['order_id'] }),
  target({ service: 'payments', kind: 'request', name: 'charge', method: 'POST', inputs: [{ name: 'amount', required: true }], outputs: ['charge_id'] }),
  target({ service: 'payments', kind: 'workflow', name: 'pay', inputs: [], outputs: ['paid'] }),
]

const documentWith = (
  workflow: unknown = { steps: [] },
  overrides: Partial<WorkflowDocument> = {},
): WorkflowDocument => ({
  name: 'checkout',
  file: 'workflows/checkout.json',
  serviceDir: '/ws/orders',
  service: 'orders',
  workflow: workflow as WorkflowDocument['workflow'],
  catalog,
  globals: ['base_url', 'username'],
  ...overrides,
})

function parseOk(value: unknown): WorkflowDef {
  const parsed = parseWorkflow(value)
  if (!parsed.ok) throw new Error(parsed.error)
  return parsed.workflow
}

describe('workflow manifest model', () => {
  const manifest = {
    inputs: { sku: {}, qty: { default: 1 } },
    locals: { api: '{{globals.base_url}}' },
    steps: [
      {
        id: 'auth',
        workflow: 'auth:login',
        with: { username: '{{globals.username}}' },
      },
      {
        id: 'order',
        request: 'create_order',
        with: { token: '{{steps.auth.token}}', sku: '{{inputs.sku}}' },
        extract: { order_id: { from: 'body', path: '$.id' }, code: { from: 'status' } },
        set_global: { last_order: '{{steps.order.order_id}}' },
        on_status: { '401': { run: 'auth:login', then: 'retry', max: 1 } },
      },
    ],
    outputs: { order_id: '{{steps.order.order_id}}' },
  }

  it('round-trips a full manifest and omits empty optional maps', () => {
    const workflow = parseOk(manifest)
    expect(serializeWorkflow(workflow)).toEqual(manifest)

    expect(serializeWorkflow(parseOk({ steps: [{ id: 'one', request: 'create_order' }] }))).toEqual({
      steps: [{ id: 'one', request: 'create_order' }],
    })
    expect(serializeWorkflow(parseOk({ inputs: {}, locals: {}, steps: [], outputs: {} }))).toEqual({
      steps: [],
    })
  })

  it('treats a null input default as required like the core', () => {
    const workflow = parseOk({
      inputs: { token: { default: null }, limit: { default: 5 } },
      steps: [],
    })
    expect(isInputRequired(workflow.inputs.token)).toBe(true)
    expect(isInputRequired(workflow.inputs.limit)).toBe(false)
    expect(serializeWorkflow(workflow)).toEqual({
      inputs: { limit: { default: 5 }, token: {} },
      steps: [],
    })
    const doc = documentWith(serializeWorkflow(workflow), {
      catalog: [target({ service: 'orders', kind: 'workflow', name: 'checkout' })],
    })
    const live = catalogWithDraft(doc, workflow).find(
      (entry) => entry.service === 'orders' && entry.kind === 'workflow' && entry.name === 'checkout',
    )
    expect(live?.inputs).toEqual([
      { name: 'token', required: true },
      { name: 'limit', required: false },
    ])
  })

  it('omits default recovery fields when they were absent and rejects unsupported then values', () => {
    const workflow = parseOk({ steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'login' } } }] })
    expect(serializeWorkflow(workflow)).toEqual({
      steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'login' } } }],
    })
    expect(parseWorkflow({ steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'login', then: 'fail' } } }] })).toEqual({
      ok: false,
      error: expect.stringContaining('then'),
    })
  })

  it('rejects unknown fields everywhere', () => {
    const errors = [
      parseWorkflow({ steps: [], surprise: true }),
      parseWorkflow({ inputs: { sku: { default: 1, extra: true } }, steps: [] }),
      parseWorkflow({ steps: [{ id: 'a', request: 'x', bogus: true }] }),
      parseWorkflow({ steps: [{ id: 'a', request: 'x', extract: { t: { from: 'body', extra: 1 } } }] }),
      parseWorkflow({ steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'r', extra: 1 } } }] }),
    ]
    for (const result of errors) {
      expect(result.ok).toBe(false)
      if (!result.ok) expect(result.error).toMatch(/unknown field/)
    }
  })

  it('rejects step shapes, invalid extraction, status keys, max values and workflow-only fields', () => {
    const cases: Array<[unknown, RegExp]> = [
      [{ steps: 'nope' }, /steps.*array/],
      [{ steps: [{ id: 'a', request: 'x', workflow: 'y' }] }, /exactly one/],
      [{ steps: [{ id: 'a' }] }, /exactly one/],
      [{ steps: [{ id: 'a', workflow: 'y', extract: { t: { from: 'body' } } }] }, /not allowed/],
      [{ steps: [{ id: 'a', workflow: 'y', on_status: { '401': { run: 'r' } } }] }, /not allowed/],
      [{ steps: [{ id: 'a', request: 'x', extract: { t: { from: 'cookie' } } }] }, /from|source/],
      [{ steps: [{ id: 'a', request: 'x', on_status: { ok: { run: 'r' } } }] }, /status/],
      [{ steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'r', max: -1 } } }] }, /max/],
      [{ steps: [{ id: 'a', request: 'x', on_status: { '401': { run: 'r', max: 1.5 } } }] }, /max/],
    ]
    for (const [value, pattern] of cases) {
      const result = parseWorkflow(value)
      expect(result.ok).toBe(false)
      if (!result.ok) expect(result.error).toMatch(pattern)
    }
  })

  it('allows empty optional maps on workflow steps and duplicate step ids', () => {
    const workflow = parseOk({
      steps: [
        { id: 'dup', workflow: 'auth:login', extract: {}, on_status: {} },
        { id: 'dup', request: 'create_order' },
      ],
    })
    expect(workflow.steps).toHaveLength(2)
    expect(serializeWorkflow(workflow)).toEqual({
      steps: [
        { id: 'dup', workflow: 'auth:login' },
        { id: 'dup', request: 'create_order' },
      ],
    })
  })
})

describe('workflow references and scope', () => {
  it('formats and splits references according to the current service', () => {
    expect(formatReference('orders', 'create_order', 'orders')).toBe('create_order')
    expect(formatReference('auth', 'login', 'orders')).toBe('auth:login')
    expect(splitReference('auth:login', 'orders')).toEqual({ service: 'auth', name: 'login' })
    expect(splitReference('create_order', 'orders')).toEqual({ service: 'orders', name: 'create_order' })
    expect(splitReference('a:b:c', 'orders')).toEqual({ service: 'a', name: 'b:c' })
  })

  it('resolves local, cross-service and broken targets against the catalog', () => {
    const local = resolveTarget('create_order', 'request', 'orders', catalog)
    expect(local).toMatchObject({ service: 'orders', name: 'create_order', cross: false, ok: true, method: 'POST' })
    const cross = resolveTarget('auth:login', 'workflow', 'orders', catalog)
    expect(cross).toMatchObject({ service: 'auth', name: 'login', cross: true, ok: true, serviceKnown: true })
    const wrongKind = resolveTarget('auth:login', 'request', 'orders', catalog)
    expect(wrongKind).toMatchObject({ ok: false, serviceKnown: true })
    const unknownService = resolveTarget('billing:charge', 'request', 'orders', catalog)
    expect(unknownService).toMatchObject({ ok: false, serviceKnown: false, cross: true })
  })

  it('overrides the stale catalog entry of the current workflow with the live draft', () => {
    const workflow = parseOk({
      inputs: { sku: {} },
      steps: [],
      outputs: { order_id: '{{steps.order.order_id}}' },
    })
    const doc = documentWith(serializeWorkflow(workflow))
    const effective = catalogWithDraft(doc, workflow)
    const current = effective.find((t) => t.service === 'orders' && t.kind === 'workflow' && t.name === 'checkout')
    expect(current?.inputs).toEqual([{ name: 'sku', required: true }])
    expect(current?.outputs).toEqual(['order_id'])
    expect(effective).toHaveLength(catalog.length)
  })

  it('lists scope options in order from globals, inputs, locals and earlier step outputs', () => {
    const workflow = parseOk({
      inputs: { sku: {}, qty: { default: 1 } },
      locals: { api: '{{globals.base_url}}' },
      steps: [
        { id: 'auth', workflow: 'auth:login' },
        { id: 'order', request: 'create_order', extract: { order_id: { from: 'body', path: '$.id' } } },
        { id: 'notify', request: 'send_email' },
      ],
    })
    const doc = documentWith(serializeWorkflow(workflow))
    const options = scopeOptions(workflow, 2, doc)
    expect(options).toEqual<ScopeOption[]>([
      { group: 'globals', value: 'globals.base_url', scope: 'globals' },
      { group: 'globals', value: 'globals.username', scope: 'globals' },
      { group: 'inputs', value: 'inputs.sku', scope: 'inputs' },
      { group: 'inputs', value: 'inputs.qty', scope: 'inputs' },
      { group: 'locals', value: 'locals.api', scope: 'locals' },
      { group: 'steps.auth', value: 'steps.auth.token', scope: 'steps' },
      { group: 'steps.order', value: 'steps.order.order_id', scope: 'steps' },
    ])
    expect(scopeOptions(workflow, 1, doc).some((o) => o.value === 'steps.order.order_id')).toBe(false)
  })

  it('includes declared request outputs in scope options even without extract', () => {
    const workflow = parseOk({
      steps: [
        { id: 'login', request: 'auth:refresh_token' },
        { id: 'notify', request: 'create_order' },
      ],
    })
    const doc = documentWith(serializeWorkflow(workflow), {
      catalog: [
        ...catalog,
        target({ service: 'auth', kind: 'request', name: 'refresh_token', outputs: ['token'] }),
      ],
    })
    const options = scopeOptions(workflow, 1, doc)
    expect(options).toContainEqual({
      group: 'steps.login',
      value: 'steps.login.token',
      scope: 'steps',
    })
    expect(bindingUnknownReferences('{{steps.login.token}}', options)).toEqual([])
  })
})

describe('workflow bindings', () => {
  it('displays whole scope placeholders without braces and wraps scope paths on edit', () => {
    expect(bindingDisplay('{{globals.username}}')).toBe('globals.username')
    expect(bindingDisplay('{{ steps.auth.token }}')).toBe('steps.auth.token')
    expect(bindingDisplay('Bearer {{inputs.token}}')).toBe('Bearer {{inputs.token}}')
    expect(bindingDisplay('literal')).toBe('literal')
    expect(bindingDisplay(42)).toBe('42')

    expect(bindingValue('globals.username')).toBe('{{globals.username}}')
    expect(bindingValue('  inputs.sku ')).toBe('{{inputs.sku}}')
    expect(bindingValue('steps.auth.token')).toBe('{{steps.auth.token}}')
    expect(bindingValue('Bearer {{inputs.token}}')).toBe('Bearer {{inputs.token}}')
    expect(bindingValue('{{globals.username}}')).toBe('{{globals.username}}')
    expect(bindingValue('   ')).toBe('')
    expect(bindingValue('globals.obj.a[1]')).toBe('{{globals.obj.a[1]}}')
    expect(bindingScope('globals.obj.a[1]')).toBe('globals')
    expect(bindingScope('{{steps.auth.items[0]}}')).toBe('steps')
  })

  it('reports unknown template references while allowing literals and nested paths', () => {
    const options: ScopeOption[] = [
      { group: 'globals', value: 'globals.obj', scope: 'globals' },
      { group: 'inputs', value: 'inputs.sku', scope: 'inputs' },
      { group: 'steps.auth', value: 'steps.auth.token', scope: 'steps' },
    ]
    expect(bindingUnknownReferences('{{globals.obj.deep}}', options)).toEqual([])
    expect(bindingUnknownReferences('{{inputs.sku}}', options)).toEqual([])
    expect(bindingUnknownReferences('{{steps.auth.token}}', options)).toEqual([])
    expect(bindingUnknownReferences('plain text', options)).toEqual([])
    expect(bindingUnknownReferences('Bearer {{inputs.sku}}', options)).toEqual([])
    expect(bindingUnknownReferences('{{globals.username}}', options)).toEqual(['globals.username'])
    expect(bindingUnknownReferences('{{foo.bar}}', options)).toEqual(['foo.bar'])
    expect(bindingUnknownReferences('x {{globals.obj}} y {{missing.x}}', options)).toEqual(['missing.x'])
  })

  it('validates required bindings and unknown references for a step', () => {
    const workflow = parseOk({
      inputs: { sku: {} },
      steps: [
        {
          id: 'order',
          request: 'create_order',
          with: { token: '{{globals.user}}', sku: '{{inputs.sku}}' },
        },
      ],
    })
    const doc = documentWith(serializeWorkflow(workflow))
    const result = bindingValidation(workflow.steps[0], 0, workflow, doc)
    expect(result.missing).toEqual([])
    expect(result.unknown).toEqual({ token: ['globals.user'] })

    const empty = parseOk({ steps: [{ id: 'order', request: 'create_order' }] })
    const doc2 = documentWith(serializeWorkflow(empty))
    expect(bindingValidation(empty.steps[0], 0, empty, doc2).missing).toEqual(['token', 'sku'])
  })
})

describe('workflow editing helpers', () => {
  const base = () =>
    parseOk({
      inputs: { sku: {} },
      steps: [
        {
          id: 'order',
          request: 'create_order',
          with: { token: '{{globals.username}}', sku: '{{inputs.sku}}', stale: 'x' },
          extract: { order_id: { from: 'body', path: '$.id' } },
          on_status: { '401': { run: 'auth:login', then: 'retry', max: 1 } },
        },
      ],
    })

  it('changes targets between request and workflow, clearing incompatible fields and filtering bindings', () => {
    const workflow = base()
    const doc = documentWith(serializeWorkflow(workflow))
    const toWorkflow = setStepTarget(workflow, 0, 'workflow', 'checkout', doc)
    expect(toWorkflow.steps[0].workflow).toBe('checkout')
    expect(toWorkflow.steps[0].request).toBeUndefined()
    expect(toWorkflow.steps[0].extract).toEqual({})
    expect(toWorkflow.steps[0].on_status).toEqual({})
    expect(toWorkflow.steps[0].with).toEqual({ sku: '{{inputs.sku}}' })

    const back = setStepTarget(workflow, 0, 'request', 'payments:charge', doc)
    expect(back.steps[0].request).toBe('payments:charge')
    expect(back.steps[0].workflow).toBeUndefined()
    expect(back.steps[0].extract).toEqual({ order_id: { from: 'body', path: '$.id' } })
    expect(back.steps[0].with).toEqual({})
  })

  it('edits and removes bindings using display/value conversion', () => {
    const workflow = base()
    const wrapped = setBinding(workflow, 0, 'token', 'globals.base_url')
    expect(wrapped.steps[0].with.token).toBe('{{globals.base_url}}')
    const raw = setBinding(wrapped, 0, 'token', 'Bearer {{inputs.sku}}')
    expect(raw.steps[0].with.token).toBe('Bearer {{inputs.sku}}')
    const removed = removeBinding(raw, 0, 'stale')
    expect(removed.steps[0].with).not.toHaveProperty('stale')
    expect(removeBinding(removed, 0, 'token').steps[0].with).not.toHaveProperty('token')
    expect(setBinding(removed, 0, 'token', '   ').steps[0].with).not.toHaveProperty('token')
  })

  it('adds, edits, renames and removes recovery rules', () => {
    const workflow = parseOk({
      steps: [{ id: 'order', request: 'create_order' }],
    })
    const doc = documentWith(serializeWorkflow(workflow))
    const first = addRecoveryRule(workflow, 0, doc)
    expect(first.status).toBe('401')
    expect(first.workflow.steps[0].on_status?.['401']).toEqual({ run: 'auth:login', then: 'retry', max: 1 })

    const second = addRecoveryRule(first.workflow, 0, doc)
    expect(second.status).toBe('403')
    expect(Object.keys(second.workflow.steps[0].on_status ?? {})).toEqual(['401', '403'])

    const edited = updateRecoveryRule(second.workflow, 0, '401', { run: 'payments:pay', max: 3 })
    expect(edited.steps[0].on_status?.['401']).toEqual({ run: 'payments:pay', then: 'retry', max: 3 })
    const renamed = renameRecoveryRule(edited, 0, '401', '429')
    expect(Object.keys(renamed.steps[0].on_status ?? {})).toEqual(['403', '429'])
    expect(renameRecoveryRule(renamed, 0, '429', '403')).toBe(renamed)
    expect(renameRecoveryRule(renamed, 0, '429', 'nope')).toBe(renamed)

    const removed = removeRecoveryRule(renamed, 0, '429')
    expect(Object.keys(removed.steps[0].on_status ?? {})).toEqual(['403'])
    const cleared = removeRecoveryRule(removed, 0, '403')
    expect(cleared.steps[0].on_status).toEqual({})
  })

  it('adds a step with a unique id and a local default target', () => {
    const workflow = parseOk({
      steps: [{ id: 'step1', request: 'create_order' }],
    })
    const doc = documentWith(serializeWorkflow(workflow))
    const added = addStep(workflow, doc)
    expect(added.stepId).toBe('step2')
    expect(added.index).toBe(1)
    expect(added.workflow.steps[1]).toEqual({
      id: 'step2',
      request: 'create_order',
      with: {},
      extract: {},
      set_global: {},
      on_status: {},
    })

    const onlyWorkflow = parseOk({ steps: [] })
    const workflowDoc = documentWith(serializeWorkflow(onlyWorkflow), {
      catalog: [
        target({ service: 'auth', kind: 'request', name: 'login' }),
        target({ service: 'orders', kind: 'workflow', name: 'checkout' }),
        target({ service: 'orders', kind: 'workflow', name: 'other' }),
      ],
    })
    const nested = addStep(onlyWorkflow, workflowDoc)
    expect(nested.workflow.steps[0].workflow).toBe('other')

    const noTargets = documentWith(serializeWorkflow(onlyWorkflow), {
      catalog: [target({ service: 'orders', kind: 'workflow', name: 'checkout' })],
    })
    const empty = addStep(onlyWorkflow, noTargets)
    expect(empty.workflow.steps[0].request).toBe('')
    expect(empty.workflow.steps[0].workflow).toBeUndefined()
  })
})

describe('workflow problems', () => {
  const problems: WorkflowProblem[] = [
    { service: 'orders', workflow: 'checkout', step: 'order', kind: 'binding', reference: 'create_order', cycle: null, message: 'missing required input `token`' },
    { service: 'orders', workflow: 'checkout', step: 'charge', kind: 'reference', reference: 'billing:charge', cycle: null, message: 'unknown service "billing" in reference "billing:charge"' },
    { service: 'orders', workflow: 'other', step: 'x', kind: 'reference', reference: null, cycle: null, message: 'elsewhere' },
    { service: 'orders', workflow: null, step: null, kind: 'reference', reference: null, cycle: null, message: 'service level' },
    { service: 'auth', workflow: 'login', step: null, kind: 'reference', reference: null, cycle: null, message: 'auth problem' },
    {
      service: 'auth',
      workflow: 'refresh',
      step: 'call_main',
      kind: 'binding',
      reference: 'orders:checkout',
      cycle: null,
      message: 'workflow `refresh`, step `call_main`: missing required input `token` of `orders:checkout`',
    },
    {
      service: 'auth',
      workflow: 'refresh',
      step: null,
      kind: 'cycle',
      reference: null,
      cycle: ['auth:refresh', 'orders:checkout', 'auth:refresh'],
      message: 'workflow cycle detected: auth:refresh -> orders:checkout -> auth:refresh',
    },
    {
      service: 'orders',
      workflow: 'helper',
      step: 'call',
      kind: 'binding',
      reference: 'checkout',
      cycle: null,
      message: 'workflow `helper`, step `call`: missing required input `token` of `checkout`',
    },
    {
      service: 'orders',
      workflow: 'helper2',
      step: 'call',
      kind: 'binding',
      reference: 'orders:checkout',
      cycle: null,
      message: 'workflow `helper2`, step `call`: missing required input `token` of `orders:checkout`',
    },
    {
      service: 'auth',
      workflow: 'other',
      step: null,
      kind: 'cycle',
      reference: null,
      cycle: ['auth:other', 'orders:checkout2'],
      message: 'workflow cycle detected: auth:other -> orders:checkout2',
    },
  ]

  it('filters problems to the current service/workflow, sibling and neighbour breakage referencing it', () => {
    const filtered = filterProblems(problems, 'orders', 'checkout')
    expect(filtered.map((p) => p.message)).toEqual([
      'missing required input `token`',
      'unknown service "billing" in reference "billing:charge"',
      'service level',
      'workflow `refresh`, step `call_main`: missing required input `token` of `orders:checkout`',
      'workflow cycle detected: auth:refresh -> orders:checkout -> auth:refresh',
      'workflow `helper`, step `call`: missing required input `token` of `checkout`',
      'workflow `helper2`, step `call`: missing required input `token` of `orders:checkout`',
    ])
    expect(stepProblems(filtered, 'charge', 'orders', 'checkout').map((p) => p.message)).toEqual([
      'unknown service "billing" in reference "billing:charge"',
    ])
  })

  it('keeps standalone cycle problems only when the cycle includes the edited workflow', () => {
    const cycle: WorkflowProblem = {
      service: 'orders',
      workflow: 'a',
      step: null,
      kind: 'cycle',
      reference: null,
      cycle: ['a', 'main', 'a'],
      message: 'workflow cycle detected: a -> main -> a',
    }
    expect(filterProblems([cycle], 'orders', 'main').map((p) => p.message)).toEqual([
      'workflow cycle detected: a -> main -> a',
    ])
    expect(filterProblems([cycle], 'orders', 'other')).toEqual([])
  })

  it('does not attach external cascade problems sharing a step id to the edited workflow cards', () => {
    const neighbor: WorkflowProblem = {
      service: 'auth',
      workflow: 'refresh',
      step: 'call',
      kind: 'binding',
      reference: 'orders:checkout',
      cycle: null,
      message: 'workflow `refresh`, step `call`: missing required input `token` of `orders:checkout`',
    }
    const filtered = filterProblems([neighbor], 'orders', 'checkout')
    expect(filtered).toHaveLength(1)
    expect(stepProblems(filtered, 'call', 'orders', 'checkout')).toEqual([])
  })

  it('extracts structured broken references only from step problems for JSON highlighting', () => {
    const disabled: WorkflowProblem = {
      service: 'orders',
      workflow: 'checkout',
      step: 'charge',
      kind: 'reference',
      reference: 'auth:login',
      cycle: null,
      message: 'service "auth" is disabled (reference "auth:login")',
    }
    expect(extractBadReferences([disabled])).toEqual(['auth:login'])
    expect(
      extractBadReferences([
        { ...disabled, reference: 'billing:charge', message: 'unknown service "billing" in reference "billing:charge"' },
        disabled,
        { ...disabled, reference: 'ghost', message: 'workflow `checkout`, step `c`: unknown workflow `ghost`' },
        { ...disabled, reference: 'billing:charge', message: 'duplicate ref' },
        { ...disabled, step: null, reference: 'orders:checkout', kind: 'cycle', cycle: ['orders:checkout'] },
        { ...disabled, reference: null, kind: 'duplicate', message: 'duplicate step id' },
      ]),
    ).toEqual(['billing:charge', 'auth:login', 'ghost'])
  })
})
