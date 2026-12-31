import { cn } from '../lib/cn'

/** Footer with the polite live region screen readers use for progress. */
export function StatusBar({ message, busy }: { message: string; busy: boolean }) {
  return (
    <footer className="statusbar" role="contentinfo">
      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <span className={cn('live-dot', busy && 'busy')} aria-hidden="true" />
        <div role="status" aria-live="polite">{message}</div>
      </div>
      <div className="hints" aria-hidden="true">
        <span><kbd>Ctrl K</kbd> Search</span>
        <span><kbd>Ctrl P</kbd> Go to file</span>
        <span><kbd>Alt 1–9</kbd> Services</span>
        <span><kbd>/</kbd> Filter</span>
        <span><kbd>Ctrl W</kbd> Close tab</span>
        <span><kbd>Ctrl S</kbd> Save</span>
        <span><kbd>Ctrl ↵</kbd> Send</span>
      </div>
    </footer>
  )
}
