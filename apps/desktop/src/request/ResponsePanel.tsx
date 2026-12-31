import { AlertTriangle, Bolt, Check, Loader2, Plus, Send, X } from 'lucide-react'
import { statusLabel, statusTone } from './editor'
import { JsonTree } from './JsonTree'
import { TabPanel, Tabs, type TabItem } from './Tabs'
import type { RequestResponse } from './types'

type ResponseTab = 'body' | 'headers'

interface ResponsePanelProps {
  response: RequestResponse | null
  sending: boolean
  error: string | null
  tab: ResponseTab
  onTab(tab: ResponseTab): void
  selectedPath: string | null
  extractName: string
  onExtractName(name: string): void
  onSelectValue(path: string): void
  onAddExtractor(): void
  onCancelExtract(): void
}

/** Result panel: status/duration/size, JSON body tree and response headers. */
export function ResponsePanel({
  response,
  sending,
  error,
  tab,
  onTab,
  selectedPath,
  extractName,
  onExtractName,
  onSelectValue,
  onAddExtractor,
  onCancelExtract,
}: ResponsePanelProps) {
  const tabs: readonly TabItem<ResponseTab>[] = response
    ? [
        { id: 'body', label: 'Body' },
        { id: 'headers', label: 'Headers', count: Object.keys(response.headers).length },
      ]
    : []

  return (
    <div className="panel" data-od-id="response-panel" aria-labelledby="h-resp" aria-busy={sending}>
      <div className="panel-head">
        <h2 id="h-resp">Response</h2>
        <div className="resp-meta" style={{ marginLeft: 'auto' }}>
          {sending ? (
            <span className="pill info">
              <Loader2 className="ico spin-icon" aria-hidden="true" />
              Sending…
            </span>
          ) : response ? (
            <>
              <span className={`pill ${statusTone(response.status)}`}>
                {statusTone(response.status) === 'ok' ? (
                  <Check className="ico" aria-hidden="true" />
                ) : (
                  <X className="ico" aria-hidden="true" />
                )}
                {statusLabel(response.status)}
              </span>
              <span>{response.durationMs} ms</span>
              <span>{response.sizeBytes} B</span>
            </>
          ) : null}
        </div>
      </div>
      {sending ? (
        <div className="skel" aria-hidden="true">
          <i style={{ width: '40%' }} />
          <i style={{ width: '78%' }} />
          <i style={{ width: '64%' }} />
          <i style={{ width: '85%' }} />
          <i style={{ width: '52%' }} />
        </div>
      ) : error ? (
        <div className="panel-body" role="alert">
          <p className="field-err" style={{ margin: 0 }}>
            <AlertTriangle className="ico" aria-hidden="true" />
            {error}
          </p>
        </div>
      ) : !response ? (
        <div className="empty">
          <Send className="ico" aria-hidden="true" />
          <span>Not sent yet.</span>
          <span>
            Press <kbd>Ctrl ↵</kbd> or Send. Inputs are prompted when they have no value.
          </span>
        </div>
      ) : (
        <div>
          <Tabs<ResponseTab>
            label="Response parts"
            prefix="resp"
            tabs={tabs}
            active={tab}
            onSelect={(next) => onTab(next)}
          />
          {tab === 'body' ? (
            <TabPanel prefix="resp" id="body">
              {selectedPath ? (
                <div className="extract-bar active" id="xbar">
                  <span>Extract</span>
                  <code className="j-key">{selectedPath}</code>
                  <span>from body as</span>
                  <label className="sr-only" htmlFor="x-name">
                    Output name
                  </label>
                  <input
                    id="x-name"
                    className="mono"
                    style={{ width: 140 }}
                    value={extractName}
                    onChange={(event) => onExtractName(event.target.value)}
                  />
                  <button type="button" className="btn" onClick={onAddExtractor}>
                    <Plus className="ico" aria-hidden="true" />
                    Add extractor
                  </button>
                  <button type="button" className="btn btn-ghost" onClick={onCancelExtract}>
                    Cancel
                  </button>
                </div>
              ) : (
                <div className="extract-bar" id="xbar">
                  <Bolt className="ico" aria-hidden="true" />
                  <span>Select a value to create an extractor.</span>
                </div>
              )}
              {response.json !== undefined ? (
                <div className="tree">
                  <JsonTree
                    value={response.json}
                    path="$"
                    selectedPath={selectedPath}
                    onSelect={onSelectValue}
                  />
                </div>
              ) : (
                <div className="panel-body">
                  <p className="muted" style={{ margin: '0 0 8px', fontSize: 12 }}>
                    Response body is not JSON.
                  </p>
                  <pre className="body mono" style={{ margin: 0 }}>
                    {response.body}
                  </pre>
                </div>
              )}
            </TabPanel>
          ) : (
            <TabPanel prefix="resp" id="headers">
              {Object.keys(response.headers).length === 0 ? (
                <div className="empty">No response headers.</div>
              ) : (
                <table>
                  <tbody>
                    {Object.entries(response.headers).map(([name, value]) => (
                      <tr key={name}>
                        <td className="mono">{name}</td>
                        <td className="mono">{value}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </TabPanel>
          )}
        </div>
      )}
    </div>
  )
}
