import { useCallback, useState } from 'react'
import { useWorkspace } from '../workspace/WorkspaceContext'

/** Shared validate action for the top bar and the problems view. */
export function useValidate(announce: (message: string, busy?: boolean) => void) {
  const { state, revalidate } = useWorkspace()
  const [busy, setBusy] = useState(false)

  const validate = useCallback(async () => {
    setBusy(true)
    announce(state.workspace ? 'Validating workspace…' : 'Validating every service…', true)
    await revalidate()
    setBusy(false)
    announce('Validation finished.')
  }, [announce, revalidate, state.workspace])

  return { busy, validate }
}
