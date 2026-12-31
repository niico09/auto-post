import { Fragment, useState, type ReactNode } from 'react'
import { cn } from '../lib/cn'

const SCOPES = new Set(['globals', 'locals', 'inputs', 'steps'])
const TEMPLATE = /\{\{\s*([\w.*]+)\s*\}\}/g

function templateClass(expr: string): string {
  const scope = expr.split('.')[0] ?? ''
  return SCOPES.has(scope) ? `tpl ref-${scope}` : 'tpl ref-bad'
}

function renderTemplates(text: string): ReactNode[] {
  const nodes: ReactNode[] = []
  let last = 0
  let key = 0
  for (const match of text.matchAll(TEMPLATE)) {
    const index = match.index ?? 0
    if (index > last) nodes.push(text.slice(last, index))
    const expr = match[1]
    nodes.push(
      <span key={`tpl-${key++}`} className={templateClass(expr)}>
        {`{{${expr}}}`}
      </span>,
    )
    last = index + match[0].length
  }
  if (last < text.length) nodes.push(text.slice(last))
  return nodes
}

const JSON_TOKEN =
  /("(?:[^"\\]|\\.)*")(\s*:)?|(-?\b\d+(?:\.\d+)?\b)|\b(true|false|null)\b|([{}[\],])/g

function highlightLine(line: string, lineKey: number): ReactNode[] {
  const nodes: ReactNode[] = []
  let last = 0
  let key = 0
  for (const match of line.matchAll(JSON_TOKEN)) {
    const index = match.index ?? 0
    if (index > last) nodes.push(line.slice(last, index))
    const [, str, colon, num, kw, punct] = match
    if (str) {
      if (colon) {
        nodes.push(
          <span key={`jk-${key++}`} className="j-key">
            {str}
          </span>,
          <span key={`jc-${key++}`} className="j-p">
            {colon}
          </span>,
        )
      } else {
        const inner = str.slice(1, -1)
        const ref = /^(globals|locals|inputs|steps)\.[\w.]+$/.exec(inner)
        nodes.push(
          <span key={`js-${key++}`} className="j-str">
            "
            {ref ? (
              <span className={`ref ref-${ref[1]}`}>{inner}</span>
            ) : (
              renderTemplates(inner)
            )}
            "
          </span>,
        )
      }
    } else if (num) {
      nodes.push(
        <span key={`jn-${key++}`} className="j-num">
          {num}
        </span>,
      )
    } else if (kw) {
      nodes.push(
        <span key={`jw-${key++}`} className="j-kw">
          {kw}
        </span>,
      )
    } else if (punct) {
      nodes.push(
        <span key={`jp-${key++}`} className="j-p">
          {punct}
        </span>,
      )
    }
    last = index + match[0].length
  }
  if (last < line.length) nodes.push(line.slice(last))
  return nodes.map((node, i) =>
    typeof node === 'string' ? <Fragment key={`t-${lineKey}-${i}`}>{node}</Fragment> : node,
  )
}

/** JSON syntax highlight with template tokens inside strings. */
export function JsonHighlight({ text }: { text: string }) {
  const lines = text.split('\n')
  return (
    <>
      {lines.map((line, index) => (
        <Fragment key={index}>
          {highlightLine(line, index)}
          {index < lines.length - 1 ? '\n' : null}
        </Fragment>
      ))}
    </>
  )
}

interface TemplateInputProps {
  id?: string
  ariaLabel: string
  value: string
  onChange(value: string): void
  className?: string
}

/** Single-line input with a syntax-highlighted template mirror underneath. */
export function TemplateInput({ id, ariaLabel, value, onChange, className }: TemplateInputProps) {
  const [scrollLeft, setScrollLeft] = useState(0)
  return (
    <div className="tplfield">
      <div className={cn('mirror url-mirror mono', className)} aria-hidden="true">
        <span style={{ transform: `translateX(${-scrollLeft}px)` }}>
          {value ? renderTemplates(value) : '\u00a0'}
        </span>
      </div>
      <input
        id={id}
        aria-label={ariaLabel}
        className={cn('mono', className)}
        value={value}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
        onScroll={(event) => setScrollLeft(event.currentTarget.scrollLeft)}
      />
    </div>
  )
}

interface TemplateTextareaProps {
  id: string
  ariaLabel: string
  value: string
  rows?: number
  onChange(value: string): void
}

/** JSON body textarea with the prototype's highlighted mirror overlay. */
export function TemplateTextarea({ id, ariaLabel, value, rows = 8, onChange }: TemplateTextareaProps) {
  function sync(event: HTMLTextAreaElement) {
    const mirror = event.previousElementSibling
    if (mirror instanceof HTMLElement) {
      mirror.scrollTop = event.scrollTop
      mirror.scrollLeft = event.scrollLeft
    }
  }
  return (
    <div className="tplfield">
      <pre className="mirror body-mirror" aria-hidden="true">
        <JsonHighlight text={value} />
        {'\n'}
      </pre>
      <textarea
        id={id}
        aria-label={ariaLabel}
        className="body-ed"
        rows={rows}
        value={value}
        spellCheck={false}
        onChange={(event) => {
          onChange(event.target.value)
          sync(event.currentTarget)
        }}
        onScroll={(event) => sync(event.currentTarget)}
      />
    </div>
  )
}
