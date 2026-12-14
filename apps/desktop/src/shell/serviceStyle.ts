import type { CSSProperties } from 'react'
import { serviceHue } from '../workspace/workspace'

/** Sets the `--sh` hue the prototype styles use for per-service color. */
export function serviceStyle(name: string): CSSProperties {
  return { '--sh': serviceHue(name) } as CSSProperties
}
