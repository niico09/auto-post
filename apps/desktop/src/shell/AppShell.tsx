import { useCallback, useMemo, useRef, useState } from 'react'
import { Toaster } from 'sonner'
import { usePreferences } from '../preferences/PreferencesContext'
import { RequestEditor } from '../request/RequestEditor'
import { WorkflowEditor } from '../workflow/WorkflowEditor'
import type { WorkspaceGateway } from '../workspace/gateway'
import { activeFile, orderedServices } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { CommandPalette, type PaletteMode } from './CommandPalette'
import { EditorTabs } from './EditorTabs'
import { ProblemsView } from './ProblemsView'
import { ServiceRail } from './ServiceRail'
import { Sidebar } from './Sidebar'
import { StatusBar } from './StatusBar'
import { TopBar } from './TopBar'
import { useShortcuts } from './useShortcuts'
import { Welcome } from './Welcome'

/** Layout of the desktop app: top bar, service rail, sidebar, editor area, status bar. */
export function AppShell({ gateway }: { gateway: WorkspaceGateway }) {
  const { state, dispatch } = useWorkspace()
  const { prefs } = usePreferences()
  const [palette, setPalette] = useState<{ open: boolean; mode: PaletteMode }>({ open: false, mode: 'all' })
  const [status, setStatus] = useState({ message: 'Ready.', busy: false })
  const filterRef = useRef<HTMLInputElement>(null)

  const announce = useCallback((message: string, busy = false) => {
    setStatus({ message, busy })
  }, [])

  const handlers = useMemo(
    () => ({
      palette: () => setPalette({ open: true, mode: 'all' }),
      goToFile: () => setPalette({ open: true, mode: 'files' }),
      focusFilter: () => filterRef.current?.focus(),
      focusService: (index: number) => {
        const target = orderedServices(state)[index]
        if (target) {
          dispatch({ type: 'serviceFocused', dir: target.dir })
          announce(`Focused ${target.name}.`)
        }
      },
      closeTab: () => state.activeTab && dispatch({ type: 'tabClosed', key: state.activeTab }),
    }),
    [state, dispatch, announce],
  )
  useShortcuts(handlers)

  const active = activeFile(state)

  return (
    <>
      <a className="skip" href="#main">Skip to content</a>
      <div className="app">
        <TopBar onOpenPalette={handlers.palette} announce={announce} />
        <ServiceRail />
        <Sidebar ref={filterRef} />
        <main id="main" tabIndex={-1}>
          <EditorTabs />
          {state.view === 'problems' ? (
            <ProblemsView announce={announce} />
          ) : state.services.length === 0 ? (
            <Welcome />
          ) : active && active.kind === 'request' ? (
            <RequestEditor
              key={`${active.service.dir}::${active.entry.file}::${state.workspace?.path ?? ''}`}
              file={active}
              gateway={gateway}
              announce={announce}
            />
          ) : active && active.kind === 'workflow' ? (
            <WorkflowEditor
              key={`${active.service.dir}::${active.entry.file}::${state.workspace?.path ?? ''}`}
              file={active}
              gateway={gateway}
              announce={announce}
            />
          ) : (
            <section className="view enter" aria-labelledby="pick-h">
              <div className="empty">
                <h1 id="pick-h">Pick a request or workflow</h1>
                <p>Choose a file in the sidebar, or press <kbd>Ctrl P</kbd> to search every service.</p>
              </div>
            </section>
          )}
        </main>
        <StatusBar message={status.message} busy={status.busy} />
      </div>
      <CommandPalette open={palette.open} mode={palette.mode} onOpenChange={(open) => setPalette((p) => ({ ...p, open }))} />
      <Toaster theme={prefs.theme} position="bottom-right" offset={44} richColors closeButton />
    </>
  )
}
