import type { ReactNode } from 'react'

export interface TabItem<T extends string> {
  id: T
  label: string
  count?: number
}

interface TabsProps<T extends string> {
  label: string
  prefix: string
  tabs: readonly TabItem<T>[]
  active: T
  onSelect(tab: T): void
}

/** Shared tab list for the request config and response panels. */
export function Tabs<T extends string>({ label, prefix, tabs, active, onSelect }: TabsProps<T>) {
  return (
    <div className="tabs" role="tablist" aria-label={label}>
      {tabs.map((tab) => (
        <button
          key={tab.id}
          type="button"
          role="tab"
          id={`t-${prefix}-${tab.id}`}
          aria-controls={`p-${prefix}-${tab.id}`}
          aria-selected={active === tab.id}
          tabIndex={active === tab.id ? 0 : -1}
          onClick={() => onSelect(tab.id)}
        >
          {tab.label}
          {tab.count !== undefined && <span className="count">{tab.count}</span>}
        </button>
      ))}
    </div>
  )
}

interface TabPanelProps {
  prefix: string
  id: string
  children: ReactNode
}

export function TabPanel({ prefix, id, children }: TabPanelProps) {
  return (
    <div role="tabpanel" id={`p-${prefix}-${id}`} aria-labelledby={`t-${prefix}-${id}`} tabIndex={0}>
      {children}
    </div>
  )
}
