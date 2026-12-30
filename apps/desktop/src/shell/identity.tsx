import { cn } from '../lib/cn'
import { initials } from '../workspace/workspace'
import { serviceStyle } from './serviceStyle'

/** Service avatar: color plus initials, never color alone. Decorative; callers render the name. */
export function ServiceAvatar({ name, hue, size }: { name: string; hue?: number; size?: 'xs' | 'lg' }) {
  return (
    <span className={cn('av', size && `av-${size}`)} style={serviceStyle(name, hue)} aria-hidden="true">
      {initials(name)}
    </span>
  )
}

const METHOD_CLASS: Record<string, string> = {
  GET: 'm-get', POST: 'm-post', PUT: 'm-put', PATCH: 'm-patch', DELETE: 'm-delete', HEAD: 'm-head',
  OPTIONS: 'm-options',
}

/** HTTP method badge with its text label; `null` method renders as an unknown request. */
export function MethodBadge({ method }: { method: string | null }) {
  return <span className={cn('m', method && METHOD_CLASS[method])}>{method ?? '???'}</span>
}

export function FlowBadge() {
  return <span className="m m-flow">FLOW</span>
}
