import { createContext, useCallback, useContext, useEffect, useMemo, useReducer, useRef, useState, type ReactNode } from 'react'
import { toast } from 'sonner'
import type { WorkspaceGateway } from './gateway'
import { emptyWorkspace, workspaceReducer, type WorkspaceAction, type WorkspaceState } from './workspace'

const STORAGE_KEY = 'auto-post.services'

interface WorkspaceApi {
  readonly state: WorkspaceState
  dispatch(action: WorkspaceAction): void
  /** Opens (or refreshes) the service at `dir`; returns false and notifies on failure. */
  openService(dir: string): Promise<boolean>
  /** Lets the user pick a folder and opens it as a service. */
  addServiceFolder(): Promise<void>
  /** Re-reads every open service from disk. */
  revalidate(): Promise<void>
}

const WorkspaceContext = createContext<WorkspaceApi | null>(null)

function storedDirs(): string[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]')
    return Array.isArray(value) ? value.filter((d): d is string => typeof d === 'string') : []
  } catch {
    return []
  }
}

export function WorkspaceProvider({ gateway, children }: { gateway: WorkspaceGateway; children: ReactNode }) {
  const [state, dispatch] = useReducer(workspaceReducer, emptyWorkspace)
  const [hydrated, setHydrated] = useState(false)
  const failedDirs = useRef<string[]>([])

  const openService = useCallback(
    async (dir: string) => {
      try {
        dispatch({ type: 'serviceOpened', service: await gateway.openService(dir) })
        return true
      } catch (err) {
        toast.error('Could not open service', { description: String(err) })
        return false
      }
    },
    [gateway],
  )

  const addServiceFolder = useCallback(async () => {
    try {
      const dir = await gateway.pickServiceFolder()
      if (dir && (await openService(dir))) toast.success('Service added', { description: dir })
    } catch (err) {
      toast.error('Could not pick a folder', { description: String(err) })
    }
  }, [gateway, openService])

  const revalidate = useCallback(async () => {
    await Promise.all(state.services.map((s) => openService(s.dir)))
  }, [openService, state.services])

  useEffect(() => {
    let cancelled = false
    const dirs = storedDirs()
    void Promise.all(dirs.map((dir) => openService(dir))).then((opened) => {
      if (cancelled) return
      failedDirs.current = dirs.filter((_, i) => !opened[i])
      setHydrated(true)
    })
    return () => {
      cancelled = true
    }
  }, [openService])

  useEffect(() => {
    if (!hydrated) return
    const open = state.services.map((s) => s.dir)
    const retained = failedDirs.current.filter((dir) => !open.includes(dir))
    localStorage.setItem(STORAGE_KEY, JSON.stringify([...retained, ...open]))
  }, [hydrated, state.services])

  const api = useMemo<WorkspaceApi>(
    () => ({ state, dispatch, openService, addServiceFolder, revalidate }),
    [state, openService, addServiceFolder, revalidate],
  )
  return <WorkspaceContext.Provider value={api}>{children}</WorkspaceContext.Provider>
}

export function useWorkspace(): WorkspaceApi {
  const api = useContext(WorkspaceContext)
  if (!api) throw new Error('useWorkspace must be used inside <WorkspaceProvider>')
  return api
}
