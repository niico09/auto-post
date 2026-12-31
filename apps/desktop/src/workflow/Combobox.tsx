import { AlertTriangle } from 'lucide-react'
import { useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'

export interface ComboOption {
  readonly value: string
  readonly group: string
  readonly groupNode?: ReactNode
  readonly label: ReactNode
  readonly search: string
  readonly meta?: string
}

interface ComboboxProps {
  id: string
  label: ReactNode
  ariaLabel?: string
  sublabel?: ReactNode
  value: string
  placeholder?: string
  options: readonly ComboOption[]
  onCommit(value: string, option?: ComboOption): void
  /** Commit on every keystroke; otherwise commit on blur/Enter/pick. */
  commitOnChange?: boolean
  error?: string | null
}

interface VisibleGroup {
  readonly group: string
  readonly node?: ReactNode
  readonly items: Array<{ option: ComboOption; index: number }>
}

/** Accessible combobox with grouped listbox, keyboard navigation and pointer support. */
export function Combobox({
  id,
  label,
  ariaLabel,
  sublabel,
  value,
  placeholder,
  options,
  onCommit,
  commitOnChange = false,
  error,
}: ComboboxProps) {
  const [draft, setDraft] = useState<string | null>(null)
  const [open, setOpen] = useState(false)
  const [active, setActive] = useState(-1)
  const [filtering, setFiltering] = useState(false)
  const inputRef = useRef<HTMLInputElement>(null)
  const listId = `lb-${id}`
  const errorId = `e-${id}`
  const text = draft ?? value

  const visible = useMemo(() => {
    if (!filtering) return options
    const query = text.trim().toLowerCase()
    if (!query) return options
    const matches = options.filter(
      (option) =>
        option.search.toLowerCase().includes(query) || option.value.toLowerCase().includes(query),
    )
    return matches.length > 0 ? matches : options
  }, [options, text, filtering])

  const groups = useMemo<VisibleGroup[]>(() => {
    const result: VisibleGroup[] = []
    visible.forEach((option, index) => {
      const last = result[result.length - 1]
      if (last && last.group === option.group) {
        last.items.push({ option, index })
      } else {
        result.push({ group: option.group, node: option.groupNode, items: [{ option, index }] })
      }
    })
    return result
  }, [visible])

  function commit(candidate: string, option?: ComboOption) {
    const next = candidate.trim() === '' ? '' : candidate
    onCommit(next, option)
  }

  function pick(option: ComboOption) {
    setDraft(null)
    setOpen(false)
    setFiltering(false)
    setActive(-1)
    onCommit(option.value, option)
  }

  function handleInput(next: string) {
    setDraft(next)
    setOpen(true)
    setFiltering(true)
    setActive(-1)
    if (commitOnChange) commit(next)
  }

  function closeSoon() {
    setOpen(false)
    setActive(-1)
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault()
      if (!open) {
        setOpen(true)
        setActive(event.key === 'ArrowDown' ? 0 : Math.max(visible.length - 1, 0))
        return
      }
      if (visible.length === 0) return
      setActive((current) => {
        if (current < 0) return event.key === 'ArrowDown' ? 0 : visible.length - 1
        const delta = event.key === 'ArrowDown' ? 1 : -1
        return (current + delta + visible.length) % visible.length
      })
    } else if (event.key === 'Enter') {
      if (open && active >= 0 && active < visible.length) {
        event.preventDefault()
        pick(visible[active])
      } else if (!commitOnChange) {
        event.preventDefault()
        commit(text)
        setDraft(null)
        setOpen(false)
      }
    } else if (event.key === 'Escape') {
      if (open) {
        event.stopPropagation()
        setDraft(null)
        closeSoon()
      }
    }
  }

  return (
    <div className="bind">
      <label htmlFor={id}>
        {label}
        {sublabel !== undefined && <span aria-hidden="true">{sublabel}</span>}
      </label>
      <div className="combo">
        <input
          ref={inputRef}
          id={id}
          role="combobox"
          aria-label={ariaLabel}
          aria-autocomplete="list"
          aria-expanded={open}
          aria-controls={listId}
          aria-activedescendant={open && active >= 0 ? `${listId}-opt-${active}` : undefined}
          aria-describedby={errorId}
          aria-invalid={error ? true : undefined}
          value={text}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          onFocus={() => {
            setDraft(null)
            setFiltering(false)
            setOpen(true)
          }}
          onClick={() => {
            if (!open) {
              setFiltering(false)
              setOpen(true)
            }
          }}
          onBlur={() => {
            if (!commitOnChange && text !== value) commit(text)
            setDraft(null)
            setFiltering(false)
            closeSoon()
          }}
          onChange={(event) => handleInput(event.target.value)}
          onKeyDown={onKeyDown}
        />
        {open && (
          <ul role="listbox" id={listId} aria-label="Options">
            {groups.map((group) => (
              <li key={`grp-${group.group}`} role="presentation" className="lb-group">
                <div className="lb-grp" role="presentation">
                  {group.node ?? group.group}
                </div>
                <ul role="presentation">
                  {group.items.map(({ option, index }) => (
                    <li
                      key={`opt-${index}`}
                      id={`${listId}-opt-${index}`}
                      role="option"
                      aria-selected={index === active}
                      data-v={option.value}
                      onMouseDown={(event) => {
                        event.preventDefault()
                        pick(option)
                      }}
                      onMouseEnter={() => setActive(index)}
                    >
                      {option.label}
                    </li>
                  ))}
                </ul>
              </li>
            ))}
          </ul>
        )}
      </div>
      <div id={errorId} className="field-err" role={error ? 'alert' : undefined}>
        {error && (
          <>
            <AlertTriangle className="ico" aria-hidden="true" />
            <span>{error}</span>
          </>
        )}
      </div>
    </div>
  )
}
