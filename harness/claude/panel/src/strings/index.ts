import { en } from './en'
import type { StringKey } from './en'

export type { StringKey }

// Whether the strings file has a key of this name (a tag of a kind is looked up by its name).
export function has(key: string): key is StringKey {
  return Object.prototype.hasOwnProperty.call(en, key) && en[key as StringKey] !== ''
}

// The one function every screen reads the panel's own words through. A missing or empty text
// gives an empty string, and the caller hides the element; no other text takes its place.
export function t(key: StringKey, values?: Record<string, string | number>): string {
  const text: string = en[key] ?? ''
  if (text === '') return ''
  if (!values) return text
  return text.replace(/\{(\w+)\}/g, (whole, name: string) => {
    const v = values[name]
    return v === undefined ? '' : String(v)
  })
}
