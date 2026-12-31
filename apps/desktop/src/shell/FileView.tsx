import { AlertTriangle, FileJson, Workflow } from 'lucide-react'
import type { ResolvedFile } from '../workspace/workspace'
import { FlowBadge, MethodBadge, ServiceAvatar } from '../shared/identity'

/**
 * Read-only overview of a workflow file. The workflow builder replaces this
 * in a later task (T5); requests use RequestEditor.
 */
export function FileView({ file }: { file: ResolvedFile }) {
  const problems = file.service.problems.filter((p) => p.file === file.entry.file)
  return (
    <section className="view enter" aria-labelledby="file-h" key={`${file.service.dir}${file.entry.file}`}>
      <div className="view-head">
        <span className="title-ico" aria-hidden="true">
          {file.kind === 'request' ? <FileJson className="ico" /> : <Workflow className="ico" />}
        </span>
        <div>
          <h1 id="file-h" tabIndex={-1} className="mono">{file.entry.name}</h1>
          <span className="path"><ServiceAvatar name={file.service.name} hue={file.service.hue} size="xs" />{file.service.name} / {file.entry.file}</span>
        </div>
      </div>
      <div className="panel">
        <div className="panel-head">
          {file.kind === 'request' ? <MethodBadge method={file.entry.method} /> : <FlowBadge />}
          <code>{file.kind === 'request' ? file.entry.url ?? 'Unreadable file' : `${file.entry.steps ?? '?'} steps`}</code>
        </div>
        <div className="panel-body muted">
          {file.kind === 'request' ? 'Open requests in the request editor.' : 'The workflow builder arrives in a later iteration.'}
        </div>
      </div>
      {problems.map((p) => (
        <p key={p.message} className="field-err" role="note">
          <AlertTriangle className="ico" aria-hidden="true" />{p.message}
        </p>
      ))}
    </section>
  )
}
