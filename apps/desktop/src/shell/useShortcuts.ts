import { useEffect } from 'react'

export interface ShortcutHandlers {
  palette(): void
  goToFile(): void
  focusFilter(): void
  focusService(index: number): void
  closeTab(): void
}

function typingInField(target: EventTarget | null): boolean {
  return target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))
}

/** Global keyboard shortcuts of the shell. */
export function useShortcuts(handlers: ShortcutHandlers): void {
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const mod = e.ctrlKey || e.metaKey
      if (mod && e.key.toLowerCase() === 'k') return run(e, handlers.palette)
      if (mod && e.key.toLowerCase() === 'p') return run(e, handlers.goToFile)
      if (mod && e.key.toLowerCase() === 'w') return run(e, handlers.closeTab)
      if (e.altKey && /^Digit[1-9]$/.test(e.code)) return run(e, () => handlers.focusService(Number(e.code.slice(5)) - 1))
      if (e.key === '/' && !mod && !typingInField(e.target)) return run(e, handlers.focusFilter)
    }
    function run(e: KeyboardEvent, action: () => void) {
      e.preventDefault()
      action()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [handlers])
}
