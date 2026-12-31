import type { CSSProperties } from 'react'
import type { ServiceSummary } from '../workspace/types'
import { serviceHue } from '../workspace/workspace'

/** Sets the `--sh` hue the prototype styles use for per-service color. */
export function serviceStyle(name: string, hue?: number): CSSProperties {
  return { '--sh': serviceHue(name, hue) } as CSSProperties
}

/** Target service hue from workspace services; unknown services fall back to a red hue. */
export function hueForService(
  name: string,
  services: readonly ServiceSummary[],
  known: boolean,
): number | undefined {
  const found = services.find((service) => service.name === name)
  if (found?.hue !== undefined) return found.hue
  return known ? undefined : 22
}
