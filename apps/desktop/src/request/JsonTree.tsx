import { jsonChildPath } from './editor'
import type { JsonValue } from './types'

interface JsonTreeProps {
  value: JsonValue
  path: string
  selectedPath: string | null
  onSelect(path: string): void
}

/** Response body as a JSON tree; every scalar leaf is a button. */
export function JsonTree({ value, path, selectedPath, onSelect }: JsonTreeProps) {
  if (value !== null && typeof value === 'object') {
    const array = Array.isArray(value)
    const entries: readonly [string, JsonValue][] = array
      ? value.map((item, index) => [String(index), item] as const)
      : Object.entries(value)
    return (
      <>
        <span className="j-p">{array ? '[' : '{'}</span>
        <ul>
          {entries.map(([key, child]) => (
            <li key={key}>
              {!array && (
                <>
                  <span className="j-key">{JSON.stringify(key)}</span>
                  <span className="j-p">: </span>
                </>
              )}
              <JsonTree
                value={child}
                path={jsonChildPath(path, key, array)}
                selectedPath={selectedPath}
                onSelect={onSelect}
              />
            </li>
          ))}
        </ul>
        <span className="j-p">{array ? ']' : '}'}</span>
      </>
    )
  }
  const literal = JSON.stringify(value)
  const tone = typeof value === 'number' ? 'j-num' : 'j-str'
  return (
    <button
      type="button"
      className={`jv ${tone}`}
      data-path={path}
      aria-pressed={selectedPath === path}
      aria-label={`${path} equals ${literal}. Create extractor`}
      onClick={() => onSelect(path)}
    >
      {literal}
    </button>
  )
}
