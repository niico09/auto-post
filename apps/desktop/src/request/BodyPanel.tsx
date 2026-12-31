import { MethodBadge } from '../shared/identity'
import { canHaveBody, type RequestDraft } from './editor'
import { TemplateTextarea } from './highlight'

interface BodyPanelProps {
  draft: RequestDraft
  onChange(next: RequestDraft): void
}

/** JSON body editor, hidden for methods without a body. */
export function BodyPanel({ draft, onChange }: BodyPanelProps) {
  if (!canHaveBody(draft.method)) {
    return (
      <div className="empty">
        <span>
          <MethodBadge method={draft.method} /> requests have no body.
        </span>
        <span>Switch the method to POST, PUT or PATCH to edit a JSON body.</span>
      </div>
    )
  }
  return (
    <div className="panel-body">
      <label htmlFor="body-ta" className="sr-only">
        JSON body
      </label>
      <TemplateTextarea
        id="body-ta"
        ariaLabel="JSON body"
        value={draft.bodyText}
        rows={8}
        onChange={(bodyText) => onChange({ ...draft, bodyText })}
      />
    </div>
  )
}
