import { FolderOpen, FolderPlus } from 'lucide-react'
import { useWorkspace } from '../workspace/WorkspaceContext'

/** First run: no services yet. */
export function Welcome() {
  const { addServiceFolder, openWorkspaceFile } = useWorkspace()
  return (
    <section className="view enter welcome" aria-labelledby="welcome-h">
      <div className="hero">
        <div>
          <span className="xs">Workspace</span>
          <h1 id="welcome-h" tabIndex={-1}>Every service, one workspace.</h1>
          <p>
            Add the folders of your auto-post projects. Each one becomes a service in the sidebar, so you can open
            requests and workflows from all of them side by side.
          </p>
          <div className="welcome-cta">
            <button className="btn btn-primary" onClick={() => void openWorkspaceFile()}>
              <FolderOpen className="ico" aria-hidden="true" />Open workspace…
            </button>
            <button className="btn" onClick={addServiceFolder}>
              <FolderPlus className="ico" aria-hidden="true" />Add service folder
            </button>
          </div>
        </div>
      </div>
    </section>
  )
}
