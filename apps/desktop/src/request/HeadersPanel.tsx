import { Lock, Plus, Trash2 } from 'lucide-react'
import { addHeader, removeHeader, updateHeader, type RequestDraft } from './editor'
import { TemplateInput } from './highlight'

interface HeadersPanelProps {
  draft: RequestDraft
  onChange(next: RequestDraft): void
}

/** Editable headers table with template-aware values. */
export function HeadersPanel({ draft, onChange }: HeadersPanelProps) {
  return (
    <>
      <table>
        <thead>
          <tr>
            <th scope="col">Header</th>
            <th scope="col">Value</th>
            <th scope="col">
              <span className="sr-only">Actions</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {draft.headers.map((row, index) => (
            <tr key={index}>
              <td>
                <input
                  className="mono"
                  aria-label={`Header name ${index + 1}`}
                  value={row.name}
                  placeholder="Header name"
                  spellCheck={false}
                  onChange={(event) =>
                    onChange(updateHeader(draft, index, 'name', event.target.value))
                  }
                />
              </td>
              <td>
                <TemplateInput
                  ariaLabel={`Header value ${index + 1}`}
                  value={row.value}
                  onChange={(value) => onChange(updateHeader(draft, index, 'value', value))}
                />
              </td>
              <td>
                <button
                  type="button"
                  className="btn btn-xs"
                  aria-label={`Remove header ${index + 1}`}
                  onClick={() => onChange(removeHeader(draft, index))}
                >
                  <Trash2 className="ico" aria-hidden="true" />
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="panel-body" style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
        <button type="button" className="btn" onClick={() => onChange(addHeader(draft))}>
          <Plus className="ico" aria-hidden="true" />
          Add header
        </button>
      </div>
      <div
        className="panel-body muted"
        style={{
          fontSize: 12,
          display: 'flex',
          gap: 6,
          alignItems: 'center',
          borderTop: '1px solid var(--border)',
        }}
      >
        <Lock className="ico" aria-hidden="true" />
        <span>
          Authorization and Cookie values print as <code>***</code> in run logs.
        </span>
      </div>
    </>
  )
}
