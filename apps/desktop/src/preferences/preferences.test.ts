import { applyPreferences, resolvePreferences } from './preferences'

describe('resolvePreferences', () => {
  it('defaults to dark, comfortable and the system motion setting', () => {
    expect(resolvePreferences(null, true)).toEqual({
      theme: 'dark',
      density: 'comfortable',
      motion: 'reduce',
    })
    expect(resolvePreferences(null, false).motion).toBe('full')
  })

  it('keeps stored values over the system setting', () => {
    const stored = JSON.stringify({ theme: 'light', density: 'compact', motion: 'full' })

    expect(resolvePreferences(stored, true)).toEqual({
      theme: 'light',
      density: 'compact',
      motion: 'full',
    })
  })

  it('ignores corrupt or unknown stored values', () => {
    expect(resolvePreferences('{nope', false).theme).toBe('dark')
    const stored = JSON.stringify({ theme: 'neon', density: 42 })

    expect(resolvePreferences(stored, false)).toEqual({
      theme: 'dark',
      density: 'comfortable',
      motion: 'full',
    })
  })
})

describe('applyPreferences', () => {
  it('writes the data attributes the stylesheet reads', () => {
    const el = document.createElement('html')

    applyPreferences(el, { theme: 'light', density: 'compact', motion: 'reduce' })

    expect(el.dataset.theme).toBe('light')
    expect(el.dataset.density).toBe('compact')
    expect(el.dataset.motion).toBe('reduce')
  })
})
