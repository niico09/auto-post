import { Plus, Trash2 } from 'lucide-react'
import {
  EXTRACT_SOURCES,
  addOutput,
  removeOutput,
  updateOutput,
  type OutputDraft,
  type RequestDraft,
} from './editor'

interface OutputsPanelProps {
  draft: RequestDraft
  onChange(next: RequestDraft): void
}

/** Editable extractor outputs of the request. */
export function OutputsPanel({ draft, onChange }: OutputsPanelProps) {
  return (
    <>
      <table>
        <thead>
          <tr>
            <th scope="col">Output</th>
            <th scope="col">From</th>
            <th scope="col">Path</th>
            <th scope="col">
              <span className="sr-only">Actions</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {draft.outputs.map((row, index) => (
            <tr key={index}>
              <td>
                <input
                  className="mono"
                  aria-label={`Output name ${index + 1}`}
                  value={row.name}
                  placeholder="name"
                  spellCheck={false}
                  onChange={(event) =>
                    onChange(updateOutput(draft, index, { name: event.target.value }))
                  }
                />
              </td>
              <td>
                <span className="pill">
                  <select
                    aria-label={`Output source ${row.name || index + 1}`}
                    value={row.from}
                    onChange={(event) =>
                      onChange(
                        updateOutput(draft, index, {
                          from: event.target.value as OutputDraft['from'],
                        }),
                      )
                    }
                  >
                    {EXTRACT_SOURCES.map((source) => (
                      <option key={source} value={source}>
                        {source}
                      </option>
                    ))}
                  </select>
                </span>
              </td>
              <td>
                <input
                  className="mono j-key"
                  aria-label={`Output path ${row.name || index + 1}`}
                  value={row.from === 'status' ? '' : row.path}
                  placeholder={row.from === 'header' ? 'Header name' : '$.path'}
                  disabled={row.from === 'status'}
                  spellCheck={false}
                  onChange={(event) =>
                    onChange(updateOutput(draft, index, { path: event.target.value }))
                  }
                />
              </td>
              <td>
                <button
                  type="button"
                  className="btn btn-xs"
                  aria-label={`Remove output ${row.name || index + 1}`}
                  onClick={() => onChange(removeOutput(draft, index))}
                >
                  <Trash2 className="ico" aria-hidden="true" />
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="panel-body" style={{ borderTop: '1px solid var(--border)' }}>
        <button type="button" className="btn" onClick={() => onChange(addOutput(draft))}>
          <Plus className="ico" aria-hidden="true" />
          Add output
        </button>
      </div>
      <div
        className="panel-body muted"
        style={{ fontSize: 12, borderTop: '1px solid var(--border)' }}
      >
        Tip: activate any value in the response to create an extractor.
      </div>
    </>
  )
}
