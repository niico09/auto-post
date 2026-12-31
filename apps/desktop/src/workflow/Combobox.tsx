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
