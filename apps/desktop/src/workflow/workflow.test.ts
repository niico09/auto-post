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
