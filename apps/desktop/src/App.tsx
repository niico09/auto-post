import { PreferencesProvider } from './preferences/PreferencesContext'
import { AppShell } from './shell/AppShell'
import type { WorkspaceGateway } from './workspace/gateway'
import { WorkspaceProvider } from './workspace/WorkspaceContext'

/** Composition root: the backend gateway is injected so tests can replace it. */
export function App({ gateway }: { gateway: WorkspaceGateway }) {
  return (
    <PreferencesProvider>
      <WorkspaceProvider gateway={gateway}>
        <AppShell gateway={gateway} />
      </WorkspaceProvider>
    </PreferencesProvider>
  )
}
