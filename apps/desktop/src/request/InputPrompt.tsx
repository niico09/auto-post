interface InputPromptProps {
  method: string
  requestName: string
  names: readonly string[]
  values: Readonly<Record<string, string>>
  onValueChange(name: string, value: string): void
  onSubmit(): void
  onCancel(): void
}

/** Inline prompt shown before sending when required inputs have no value. */
export function InputPrompt({
  method,
  requestName,
  names,
  values,
  onValueChange,
  onSubmit,
  onCancel,
}: InputPromptProps) {
  const ready = names.every((name) => (values[name] ?? '').trim().length > 0)
  return (
    <section className="panel prompt-panel" role="dialog" aria-labelledby="prompt-title">
      <h2 id="prompt-title">Inputs needed</h2>
      <p className="muted" style={{ margin: 0, fontSize: 12 }}>
        {method} {requestName} needs values before sending.
      </p>
      <form
        style={{ display: 'grid', gap: 10 }}
        onSubmit={(event) => {
          event.preventDefault()
          onSubmit()
        }}
      >
        {names.map((name, index) => (
          <label key={name} className="mono" style={{ display: 'grid', gap: 4 }}>
            <span className="ref ref-inputs">inputs.{name}</span>
            <input
              aria-label={`Value for ${name}`}
              autoFocus={index === 0}
              value={values[name] ?? ''}
              onChange={(event) => onValueChange(name, event.target.value)}
            />
          </label>
        ))}
        <div style={{ display: 'flex', gap: 8 }}>
          <button type="submit" className="btn btn-primary" disabled={!ready}>
            Send request
          </button>
          <button type="button" className="btn" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </form>
    </section>
  )
}
