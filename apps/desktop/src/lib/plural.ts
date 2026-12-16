/** Formats `count` followed by `word`, pluralized with a trailing `s` unless `count` is one. */
export function plural(count: number, word: string): string {
  return `${count} ${word}${count === 1 ? '' : 's'}`
}
