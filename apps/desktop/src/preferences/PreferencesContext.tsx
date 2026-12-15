import { MotionConfig } from 'motion/react'
import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import { applyPreferences, resolvePreferences, type Preferences } from './preferences'

const STORAGE_KEY = 'auto-post.preferences'

interface PreferencesApi {
  readonly prefs: Preferences
  update(patch: Partial<Preferences>): void
}

const PreferencesContext = createContext<PreferencesApi | null>(null)

function initialPreferences(): Preferences {
  const reduces = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
  const prefs = resolvePreferences(localStorage.getItem(STORAGE_KEY), reduces)
  applyPreferences(document.documentElement, prefs)
  return prefs
}

export function PreferencesProvider({ children }: { children: ReactNode }) {
  const [prefs, setPrefs] = useState(initialPreferences)

  useEffect(() => {
    applyPreferences(document.documentElement, prefs)
    localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs))
  }, [prefs])

  const api = useMemo<PreferencesApi>(
    () => ({ prefs, update: (patch) => setPrefs((current) => ({ ...current, ...patch })) }),
    [prefs],
  )

  return (
    <PreferencesContext.Provider value={api}>
      <MotionConfig reducedMotion={prefs.motion === 'reduce' ? 'always' : 'never'}>{children}</MotionConfig>
    </PreferencesContext.Provider>
  )
}

export function usePreferences(): PreferencesApi {
  const api = useContext(PreferencesContext)
  if (!api) throw new Error('usePreferences must be used inside <PreferencesProvider>')
  return api
}
