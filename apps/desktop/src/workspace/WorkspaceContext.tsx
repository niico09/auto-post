import { createContext, useCallback, useContext, useEffect, useMemo, useReducer, useRef, useState, type ReactNode } from 'react'
import { toast } from 'sonner'
import type { WorkspaceGateway } from './gateway'
import { emptyWorkspace, workspaceReducer, type WorkspaceAction, type WorkspaceState } from './workspace'

const STORAGE_KEY = 'auto-post.services'
const WORKSPACE_KEY = 'auto-post.workspace'

interface WorkspaceApi {
  readonly state: WorkspaceState
  dispatch(action: WorkspaceAction): void
  /** Opens (or refreshes) the service at `dir`; returns false and notifies on failure. */
  openService(dir: string): Promise<boolean>
  /** Opens (or refreshes) the workspace file at `path`; returns false and notifies on failure. */
  openWorkspace(path: string): Promise<boolean>
  /** Lets the user pick a folder and opens it as a service. */
  addServiceFolder(): Promise<void>
  /** Lets the user pick an `auto-post.workspace.json` file and opens it. */
  openWorkspaceFile(): Promise<void>
  /** Re-reads the workspace or every open service from disk. */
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

function storedWorkspacePath(): string | null {
  const value = localStorage.getItem(WORKSPACE_KEY)
  return value && value.length > 0 ? value : null
}

export function WorkspaceProvider({ gateway, children }: { gateway: WorkspaceGateway; children: ReactNode }) {
  const [state, dispatch] = useReducer(workspaceReducer, emptyWorkspace)
  const [hydrated, setHydrated] = useState(false)
  const failedDirs = useRef<string[]>([])

  const openService = useCallback(
    async (dir: string) => {
      try {
        const service = await gateway.openService(dir)
        dispatch({ type: 'workspaceCleared' })
        dispatch({ type: 'serviceOpened', service })
        return true
      } catch (err) {
        toast.error('Could not open service', { description: String(err) })
        return false
      }
    },
    [gateway],
  )

  const openWorkspace = useCallback(
    async (path: string) => {
      try {
        const summary = await gateway.openWorkspace(path)
        dispatch({ type: 'workspaceOpened', summary })
        return true
      } catch (err) {
        toast.error('Could not open workspace', { description: String(err) })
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

  const openWorkspaceFile = useCallback(async () => {
    try {
      const path = await gateway.pickWorkspaceFile()
      if (path && (await openWorkspace(path))) toast.success('Workspace opened', { description: path })
    } catch (err) {
      toast.error('Could not pick a workspace file', { description: String(err) })
    }
  }, [gateway, openWorkspace])

  const revalidate = useCallback(async () => {
    if (state.workspace) {
      await openWorkspace(state.workspace.path)
      return
    }
    await Promise.all(state.services.map((s) => openService(s.dir)))
  }, [openService, openWorkspace, state.workspace, state.services])

  useEffect(() => {
    let cancelled = false
    const workspacePath = storedWorkspacePath()
    const dirs = storedDirs()
    void (async () => {
      if (workspacePath && (await openWorkspace(workspacePath))) {
        if (cancelled) return
        failedDirs.current = []
        setHydrated(true)
        return
      }
      const opened = await Promise.all(dirs.map((dir) => openService(dir)))
      if (cancelled) return
      failedDirs.current = dirs.filter((_, i) => !opened[i])
      setHydrated(true)
    })()
    return () => {
      cancelled = true
    }
  }, [openService, openWorkspace])

  useEffect(() => {
    if (!hydrated) return
    const open = state.services.map((s) => s.dir)
    const retained = failedDirs.current.filter((dir) => !open.includes(dir))
    localStorage.setItem(STORAGE_KEY, JSON.stringify([...retained, ...open]))
  }, [hydrated, state.services])

  useEffect(() => {
    if (!hydrated) return
    if (state.workspace) localStorage.setItem(WORKSPACE_KEY, state.workspace.path)
    else localStorage.removeItem(WORKSPACE_KEY)
  }, [hydrated, state.workspace])

  const api = useMemo<WorkspaceApi>(
    () => ({ state, dispatch, openService, openWorkspace, addServiceFolder, openWorkspaceFile, revalidate }),
    [state, openService, openWorkspace, addServiceFolder, openWorkspaceFile, revalidate],
  )
  return <WorkspaceContext.Provider value={api}>{children}</WorkspaceContext.Provider>
}

export function useWorkspace(): WorkspaceApi {
  const api = useContext(WorkspaceContext)
  if (!api) throw new Error('useWorkspace must be used inside <WorkspaceProvider>')
  return api
}
