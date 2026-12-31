import { AlertTriangle } from 'lucide-react'
import { basicSetup } from 'codemirror'
import { json } from '@codemirror/lang-json'
import { EditorState, StateEffect, StateField, type Text } from '@codemirror/state'
import {
  Decoration,
  EditorView,
  type DecorationSet,
} from '@codemirror/view'
import { useEffect, useRef } from 'react'
import { plural } from '../lib/plural'
import type { WorkflowProblem } from './types'

interface JsonModeProps {
  value: string
  onChange(text: string): void
  badReferences: readonly string[]
  problems: readonly WorkflowProblem[]
}

const badRefsEffect = StateEffect.define<readonly string[]>()

const badRefsField = StateField.define<readonly string[]>({
  create: () => [],
  update(value, tr) {
    let next = value
    for (const effect of tr.effects) {
      if (effect.is(badRefsEffect)) next = effect.value
    }
    return next
  },
})

function buildDecorations(doc: Text, references: readonly string[]): DecorationSet {
  const text = doc.toString()
  const intervals: Array<[number, number]> = []
  for (const reference of references) {
    if (!reference) continue
    let index = text.indexOf(reference)
    while (index >= 0) {
      intervals.push([index, index + reference.length])
      index = text.indexOf(reference, index + reference.length)
    }
  }
  if (intervals.length === 0) return Decoration.none
  intervals.sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const merged: Array<[number, number]> = []
  for (const interval of intervals) {
    const last = merged[merged.length - 1]
    if (last && interval[0] <= last[1]) {
      last[1] = Math.max(last[1], interval[1])
    } else {
      merged.push([interval[0], interval[1]])
    }
  }
  const mark = Decoration.mark({ class: 'cm-wf-bad' })
  return Decoration.set(merged.map(([from, to]) => mark.range(from, to)), true)
}

const badDecoField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    let refs: readonly string[] | null = null
    for (const effect of tr.effects) {
      if (effect.is(badRefsEffect)) refs = effect.value
    }
    if (refs !== null) return buildDecorations(tr.state.doc, refs)
    if (tr.docChanged) {
      return buildDecorations(tr.state.doc, tr.startState.field(badRefsField))
    }
    return value
  },
  provide: (field) => EditorView.decorations.from(field),
})

/** CodeMirror 6 JSON editor showing engine problems and highlighting broken references. */
export function JsonMode({ value, onChange, badReferences, problems }: JsonModeProps) {
  const hostRef = useRef<HTMLDivElement>(null)
  const viewRef = useRef<EditorView | null>(null)
  const applyingRef = useRef(false)
  const onChangeRef = useRef(onChange)
  const valueRef = useRef(value)
  const badRefsRef = useRef(badReferences)

  useEffect(() => {
    onChangeRef.current = onChange
    badRefsRef.current = badReferences
    valueRef.current = value
  })

  useEffect(() => {
    const host = hostRef.current
    if (!host) return
    const view = new EditorView({
      state: EditorState.create({
        doc: valueRef.current,
        extensions: [
          basicSetup,
          json(),
          badRefsField,
          badDecoField,
          EditorView.lineWrapping,
          EditorView.contentAttributes.of({
            'aria-label': 'Workflow JSON',
            role: 'textbox',
            'aria-multiline': 'true',
          }),
          EditorView.updateListener.of((update) => {
            if (applyingRef.current) return
            if (update.docChanged) onChangeRef.current(update.state.doc.toString())
          }),
        ],
      }),
      parent: host,
    })
    viewRef.current = view
    view.dispatch({ effects: badRefsEffect.of(badRefsRef.current) })
    return () => {
      view.destroy()
      viewRef.current = null
    }
  }, [])

  useEffect(() => {
    const view = viewRef.current
    if (!view) return
    if (view.state.doc.toString() === value) return
    applyingRef.current = true
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: value },
    })
    applyingRef.current = false
  }, [value])

  useEffect(() => {
    const view = viewRef.current
    if (!view) return
    view.dispatch({ effects: badRefsEffect.of(badReferences) })
  }, [badReferences])

  return (
    <>
      <div className="wf-json-editor" ref={hostRef} />
      {problems.length > 0 && (
        <div className="wf-json-problems" aria-label="Workflow JSON problems">
          <div className="row" style={{ padding: '10px 14px 0' }}>
            <span className="pill err">
              <AlertTriangle className="ico" aria-hidden="true" />
              {plural(problems.length, 'problem')}
            </span>
          </div>
          <ul>
            {problems.map((problem, index) => (
              <li key={`${problem.message}-${index}`}>
                <AlertTriangle className="ico" aria-hidden="true" />
                <span className="mono">{problem.step ?? problem.workflow ?? 'workflow'}</span>
                <span>{problem.message}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
    </>
  )
}
