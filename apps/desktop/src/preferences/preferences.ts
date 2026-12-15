/** Display preferences, persisted locally and mirrored as `<html data-*>` attributes. */
export type Theme = 'dark' | 'light'
export type Density = 'comfortable' | 'compact'
export type Motion = 'full' | 'reduce'

export interface Preferences {
  readonly theme: Theme
  readonly density: Density
  readonly motion: Motion
}

const THEMES: readonly Theme[] = ['dark', 'light']
const DENSITIES: readonly Density[] = ['comfortable', 'compact']
const MOTIONS: readonly Motion[] = ['full', 'reduce']

function pick<T extends string>(allowed: readonly T[], value: unknown, fallback: T): T {
  return allowed.includes(value as T) ? (value as T) : fallback
}

function parse(stored: string | null): Record<string, unknown> {
  if (!stored) return {}
  try {
    const value: unknown = JSON.parse(stored)
    return value && typeof value === 'object' ? (value as Record<string, unknown>) : {}
  } catch {
    return {}
  }
}

/**
 * Merges stored preferences over defaults. Motion follows the OS
 * `prefers-reduced-motion` setting until the user picks a value.
 */
export function resolvePreferences(stored: string | null, systemReducesMotion: boolean): Preferences {
  const raw = parse(stored)
  return {
    theme: pick(THEMES, raw.theme, 'dark'),
    density: pick(DENSITIES, raw.density, 'comfortable'),
    motion: pick(MOTIONS, raw.motion, systemReducesMotion ? 'reduce' : 'full'),
  }
}

export function applyPreferences(root: HTMLElement, prefs: Preferences): void {
  root.dataset.theme = prefs.theme
  root.dataset.density = prefs.density
  root.dataset.motion = prefs.motion
}
