import { Command } from 'cmdk'
import { AlertTriangle, Crosshair, FolderOpen, FolderPlus, Search } from 'lucide-react'
import { Dialog } from 'radix-ui'
import { orderedServices } from '../workspace/workspace'
import { useWorkspace } from '../workspace/WorkspaceContext'
import { FlowBadge, MethodBadge, ServiceAvatar } from '../shared/identity'

export type PaletteMode = 'all' | 'files'

interface CommandPaletteProps {
  open: boolean
  mode: PaletteMode
  onOpenChange(open: boolean): void
}

/** Ctrl+K: files and commands across every service. Ctrl+P: files only. */
export function CommandPalette({ open, mode, onOpenChange }: CommandPaletteProps) {
  const { state, dispatch, addServiceFolder, openWorkspaceFile } = useWorkspace()
  const services = orderedServices(state)
  const close = () => onOpenChange(false)
  const run = (action: () => void) => () => {
    close()
    action()
  }

  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay className="palette-overlay" />
        <Dialog.Content className="palette" aria-describedby={undefined}>
          <Dialog.Title className="sr-only">{mode === 'files' ? 'Go to file' : 'Search everything'}</Dialog.Title>
          <Command label="Command palette" loop>
            <div className="pal-in">
              <Search className="ico muted" aria-hidden="true" />
              <Command.Input placeholder={mode === 'files' ? 'Go to file in any service…' : 'Search files and commands…'} />
              <span className="pal-mode">{mode === 'files' ? 'Files' : 'All'}</span>
            </div>
            <Command.List>
              <Command.Empty>Nothing matches.</Command.Empty>
              {services.map((s) => (
                <Command.Group
                  key={s.dir}
                  heading={
                    <>
                      <ServiceAvatar name={s.name} hue={s.hue} size="xs" />
                      {s.name}
                      {s.enabled === false ? ' (disabled)' : ''}
                    </>
                  }
                >
                  {s.requests.map((r) => (
                    <Command.Item
                      key={r.file}
                      value={`${s.name} ${r.file}`}
                      onSelect={run(() => dispatch({ type: 'fileOpened', ref: { serviceDir: s.dir, file: r.file } }))}
                    >
                      <MethodBadge method={r.method} />
                      <span className="mono">{r.name}</span>
                      <small>{r.file}</small>
                    </Command.Item>
                  ))}
                  {s.workflows.map((w) => (
                    <Command.Item
                      key={w.file}
                      value={`${s.name} ${w.file}`}
                      onSelect={run(() => dispatch({ type: 'fileOpened', ref: { serviceDir: s.dir, file: w.file } }))}
                    >
                      <FlowBadge />
                      <span className="mono">{w.name}</span>
                      <small>{w.file}</small>
                    </Command.Item>
                  ))}
                </Command.Group>
              ))}
              {mode === 'all' && (
                <Command.Group heading="Commands">
                  <Command.Item value="show problems" onSelect={run(() => dispatch({ type: 'viewChanged', view: 'problems' }))}>
                    <AlertTriangle className="ico" aria-hidden="true" />Show problems
                  </Command.Item>
                  <Command.Item value="open workspace file" onSelect={run(() => void openWorkspaceFile())}>
                    <FolderOpen className="ico" aria-hidden="true" />Open workspace file…
                  </Command.Item>
                  <Command.Item value="add service folder" onSelect={run(() => void addServiceFolder())}>
                    <FolderPlus className="ico" aria-hidden="true" />Add service folder…
                  </Command.Item>
                  {services.map((s, i) => (
                    <Command.Item key={s.dir} value={`go to service ${s.name}`} onSelect={run(() => dispatch({ type: 'serviceFocused', dir: s.dir }))}>
                      <Crosshair className="ico" aria-hidden="true" />Go to service {s.name}
                      {i < 9 && <small>Alt+{i + 1}</small>}
                    </Command.Item>
                  ))}
                </Command.Group>
              )}
            </Command.List>
          </Command>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
