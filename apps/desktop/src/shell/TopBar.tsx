import { Check, ChevronRight, Loader2, Rows3, Search, Sun, Waves, X } from 'lucide-react'
import { useState } from 'react'
import { cn } from '../lib/cn'
import { plural } from '../lib/plural'
import { usePreferences } from '../preferences/PreferencesContext'
import { activeFile, totalProblems } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { Logo } from './Logo'
import { ServiceAvatar } from './identity'

interface TopBarProps {
  onOpenPalette(): void
  announce(message: string, busy?: boolean): void
}

export function TopBar({ onOpenPalette, announce }: TopBarProps) {
  return (
    <header className="top" role="banner">
      <Logo />
      <Breadcrumb />
      <button className="btn palette-btn" onClick={onOpenPalette} aria-keyshortcuts="Control+K">
        <span style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
          <Search className="ico" aria-hidden="true" />
          <span>Search all services…</span>
        </span>
        <kbd>Ctrl K</kbd>
      </button>
      <div className="top-tools">
        <ValidateButton announce={announce} />
        <PreferenceToggles />
      </div>
    </header>
  )
}

function Breadcrumb() {
  const { state } = useWorkspace()
  const here = activeFile(state)
  return (
    <nav className="crumbs" aria-label="Breadcrumb">
      <span className="crumb">Workspace</span>
      {here && (
        <>
          <ChevronRight className="ico sep" aria-hidden="true" />
          <span className="crumb">
            <ServiceAvatar name={here.service.name} size="xs" />
            {here.service.name}
          </span>
          <ChevronRight className="ico sep" aria-hidden="true" />
          <span className="crumb" aria-current="page">{here.entry.file}</span>
        </>
      )}
    </nav>
  )
}

function ValidateButton({ announce }: { announce(message: string, busy?: boolean): void }) {
  const { state, revalidate } = useWorkspace()
  const [busy, setBusy] = useState(false)
  const problems = totalProblems(state.services)
  const empty = state.services.length === 0

  async function run() {
    setBusy(true)
    announce('Validating every service…', true)
    await revalidate()
    setBusy(false)
    announce('Validation finished.')
  }

  return (
    <button
      className={cn('btn', !busy && !empty && (problems ? 'is-err' : 'is-ok'))}
      id="validate-btn"
      onClick={run}
      disabled={busy || empty}
      aria-describedby="validate-desc"
    >
      <span key={busy ? 'busy' : problems}>
        {busy ? (
          <><Loader2 className="ico spin-icon" aria-hidden="true" />Validating</>
        ) : empty ? (
          'Validate'
        ) : problems ? (
          <><X className="ico" aria-hidden="true" />{plural(problems, 'problem')}</>
        ) : (
          <><Check className="ico" aria-hidden="true" />Valid</>
        )}
      </span>
      <span className="sr-only" id="validate-desc">Re-reads and validates every open service.</span>
    </button>
  )
}

function PreferenceToggles() {
  const { prefs, update } = usePreferences()
  const toggles = [
    { label: 'Light theme', icon: Sun, on: prefs.theme === 'light', flip: () => update({ theme: prefs.theme === 'light' ? 'dark' : 'light' }) },
    { label: 'Compact density', icon: Rows3, on: prefs.density === 'compact', flip: () => update({ density: prefs.density === 'compact' ? 'comfortable' : 'compact' }) },
    { label: 'Reduce motion', icon: Waves, on: prefs.motion === 'reduce', flip: () => update({ motion: prefs.motion === 'reduce' ? 'full' : 'reduce' }) },
  ]
  return (
    <>
      {toggles.map(({ label, icon: Icon, on, flip }) => (
        <button key={label} className="btn btn-ghost btn-icon" aria-pressed={on} aria-label={label} title={label} onClick={flip}>
          <Icon className="ico" />
        </button>
      ))}
    </>
  )
}
