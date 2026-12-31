import { Info, Plus, Trash2 } from 'lucide-react'
import type { BaseUrlInfo } from './types'
import { addInput, removeInput, updateInput, type RequestDraft } from './editor'

interface InputsPanelProps {
  draft: RequestDraft
  serviceName: string
  baseUrl: BaseUrlInfo
  onChange(next: RequestDraft): void
}

/** Editable request inputs with their required/default contract. */
export function InputsPanel({ draft, serviceName, baseUrl, onChange }: InputsPanelProps) {
  return (
    <>
      <div
        className="panel-body muted"
        style={{
          fontSize: 12,
          display: 'flex',
          gap: 8,
          alignItems: 'center',
          borderBottom: '1px solid var(--border)',
        }}
      >
        <Info className="ico" aria-hidden="true" />
        <span>
          Templates can only read <span className="tpl ref-inputs">{'{{inputs.*}}'}</span>.{' '}
          <code>base_url</code> defaults to {serviceName}&apos;s global:{' '}
          <span className="mono">{baseUrl.value ?? 'not set'}</span>
          {baseUrl.value != null && baseUrl.source && (
            <>
              {' '}
              <span className="src">
                ({baseUrl.source === 'workspace' ? 'inherited from workspace' : 'service override'})
              </span>
            </>
          )}
        </span>
      </div>
      <table>
        <thead>
          <tr>
            <th scope="col">Input</th>
            <th scope="col">Required</th>
            <th scope="col">Default</th>
            <th scope="col">
              <span className="sr-only">Actions</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {draft.inputs.map((row, index) => (
            <tr key={index}>
              <td>
                <div style={{ display: 'flex', alignItems: 'center', gap: 2 }}>
                  <span className="ref ref-inputs">inputs.</span>
                  <input
                    className="mono"
                    aria-label={`Input name ${index + 1}`}
                    value={row.name}
                    placeholder="name"
                    spellCheck={false}
                    onChange={(event) =>
                      onChange(updateInput(draft, index, { name: event.target.value }))
                    }
                  />
                </div>
              </td>
              <td>
                <label className="mono" style={{ display: 'inline-flex', gap: 6, alignItems: 'center' }}>
                  <input
                    type="checkbox"
                    aria-label={`Required for ${row.name || `input ${index + 1}`}`}
                    checked={row.required}
                    onChange={(event) =>
                      onChange(
                        updateInput(draft, index, {
                          required: event.target.checked,
                          defaultText:
                            !event.target.checked && !row.defaultText.trim()
                              ? '""'
                              : row.defaultText,
                        }),
                      )
                    }
                  />
                  {row.required ? 'Required' : 'Optional'}
                </label>
              </td>
              <td>
                {row.required ? (
                  <span className="inherit">none</span>
                ) : (
                  <input
                    className="mono"
                    aria-label={`Default for ${row.name || `input ${index + 1}`}`}
                    value={row.defaultText}
                    placeholder="JSON value"
                    spellCheck={false}
                    onChange={(event) =>
                      onChange(updateInput(draft, index, { defaultText: event.target.value }))
                    }
                  />
                )}
              </td>
              <td>
                <button
                  type="button"
                  className="btn btn-xs"
                  aria-label={`Remove input ${row.name || index + 1}`}
                  onClick={() => onChange(removeInput(draft, index))}
                >
                  <Trash2 className="ico" aria-hidden="true" />
                </button>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="panel-body" style={{ borderTop: '1px solid var(--border)' }}>
        <button type="button" className="btn" onClick={() => onChange(addInput(draft))}>
          <Plus className="ico" aria-hidden="true" />
          Add input
        </button>
      </div>
    </>
  )
}
