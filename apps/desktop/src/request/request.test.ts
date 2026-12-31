import {
  canHaveBody,
  declaredInputValues,
  draftFromRequest,
  jsonChildPath,
  missingInputs,
  parseInputValue,
  pathToName,
  serializeDraft,
  statusLabel,
  statusTone,
  withMethod,
} from './editor'
import type { RequestDefinition } from './types'

describe('request editor draft serialization', () => {
  const request: RequestDefinition = {
    method: 'POST',
    url: '{{inputs.base_url}}/orders',
    headers: {
      Authorization: 'Bearer {{inputs.token}}',
      'Content-Type': 'application/json',
    },
    body: { sku: '{{inputs.sku}}', qty: '{{inputs.qty}}' },
    inputs: {
      base_url: {},
      token: {},
      sku: {},
      qty: { default: 1 },
      note: { default: 'priority' },
    },
    outputs: {
      id: { from: 'body', path: '$.id' },
      status: { from: 'status' },
    },
  }

  it('round-trips a request definition through the editable draft', () => {
    const draft = draftFromRequest(request)

    expect(draft.headers).toEqual([
      { name: 'Authorization', value: 'Bearer {{inputs.token}}' },
      { name: 'Content-Type', value: 'application/json' },
    ])
    expect(draft.bodyText).toContain('"sku": "{{inputs.sku}}"')
    expect(draft.inputs).toEqual([
      { name: 'base_url', required: true, defaultText: '' },
      { name: 'token', required: true, defaultText: '' },
      { name: 'sku', required: true, defaultText: '' },
      { name: 'qty', required: false, defaultText: '1' },
      { name: 'note', required: false, defaultText: '"priority"' },
    ])
    expect(draft.outputs).toEqual([
      { name: 'id', from: 'body', path: '$.id' },
      { name: 'status', from: 'status', path: '' },
    ])

    const restored = serializeDraft(draft)
    expect(restored).toEqual({ ok: true, request })
  })

  it('round-trips a POST without a body as an absent body', () => {
    const postWithoutBody: RequestDefinition = {
      method: 'POST',
      url: '{{inputs.base_url}}/auth/refresh',
      headers: { Authorization: 'Bearer {{inputs.token}}' },
      inputs: { base_url: {}, token: {} },
    }

    const draft = draftFromRequest(postWithoutBody)
    expect(draft.bodyText).toBe('')
    expect(serializeDraft(draft)).toEqual({ ok: true, request: postWithoutBody })
    const serialized = serializeDraft(draft)
    expect(serialized.ok && serialized.request).not.toHaveProperty('body')
    expect(serializeDraft({ ...draft, bodyText: '   \n ' })).toEqual({
      ok: true,
      request: postWithoutBody,
    })
  })

  it('omits absent body, headers, inputs and outputs and body for bodyless methods', () => {
    const result = serializeDraft({
      method: 'GET',
      url: 'http://x/ping',
      headers: [{ name: '', value: '' }],
      bodyText: '{ invalid but ignored',
      inputs: [{ name: '', required: true, defaultText: '' }],
      outputs: [{ name: '', from: 'body', path: '' }],
    })

    expect(result).toEqual({ ok: true, request: { method: 'GET', url: 'http://x/ping' } })
  })

  it('reports controlled errors for invalid fields before saving', () => {
    const base = {
      method: 'POST',
      url: 'http://x',
      headers: [],
      bodyText: '{"ok": true}',
      inputs: [],
      outputs: [],
    }

    expect(serializeDraft({ ...base, method: 'TRACE' })).toEqual({
      ok: false,
      error: 'Unknown method "TRACE".',
    })
    expect(serializeDraft({ ...base, bodyText: '{ nope' })).toMatchObject({ ok: false })
    expect(serializeDraft({ ...base, headers: [{ name: 'X', value: '1' }, { name: 'x', value: '2' }] })).toEqual({
      ok: false,
      error: 'Duplicate header "x".',
    })
    expect(
      serializeDraft({
        ...base,
        inputs: [{ name: 'qty', required: false, defaultText: '' }],
      }),
    ).toEqual({ ok: false, error: 'Default for input "qty" must be valid JSON.' })
    expect(
      serializeDraft({
        ...base,
        outputs: [{ name: 'token', from: 'header', path: '' }],
      }),
    ).toEqual({ ok: false, error: 'Header output "token" needs a path.' })
  })

  it('converts methods and enables a JSON body for body-capable methods', () => {
    const draft = { method: 'GET', url: 'http://x', headers: [], bodyText: '', inputs: [], outputs: [] }

    expect(canHaveBody('POST')).toBe(true)
    expect(canHaveBody('DELETE')).toBe(false)
    expect(withMethod(draft, 'POST')).toEqual({ ...draft, method: 'POST', bodyText: '{}' })
    const existing = { ...draft, method: 'POST', bodyText: '{"a":1}' }
    expect(withMethod(existing, 'PUT')).toEqual({ ...existing, method: 'PUT' })
  })
})
