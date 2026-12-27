import type { FactoryPanelNames } from '../types'
import { t } from './strings'

// The rules of the pages (tips.js): a whole word that is no part of a path, a file name or an address, and the longest id
// where one begins with another. A plain word or a small number that is an id is passed over, because it stands in texts
// that mean something else.
const ORDINARY = /^(?!(?:[A-Z]{1,3}-[0-9a-f]{6,}|(?:chg|fix)-.+|[a-z]+\..+|since-promises|lines-skipped)$)(?:[0-9]{1,4}|[^0-9]+)$/
const ADDRESS = /[A-Za-z][A-Za-z0-9+.-]*:\/\/\S+/g
const SLASH = /[/\\]/
const LISTED = /(?:^|[^A-Za-z0-9_/\\.-])(?:[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*\/)+$/
const LIST = /^(?:\/[A-Z]{1,4}-[0-9][A-Za-z0-9_.]*)+(?![A-Za-z0-9_/\\-])/

function isInPath(text: string, at: number, end: number): boolean {
  if (SLASH.test(text.charAt(at - 1)) && !LISTED.test(text.slice(0, at))) return true
  return SLASH.test(text.charAt(end)) && !LIST.test(text.slice(end))
}

// The ids of the glossary that a text holds, in the order they stand in it.
function idsIn(whole: string, names: FactoryPanelNames): string[] {
  const text = whole.replace(ADDRESS, ' ')
  const found: string[] = []
  for (const m of text.matchAll(/(?<![A-Za-z0-9_-])[A-Za-z0-9][A-Za-z0-9_.~:@+-]*/g)) {
    // A sign at the end of a sentence is no part of an id.
    for (let end = m[0].length; end > 0; end--) {
      if (/^[A-Za-z0-9_]|^[.-][A-Za-z0-9]/.test(m[0].slice(end))) continue
      const id = m[0].slice(0, end)
      if (!Object.hasOwn(names, id) || ORDINARY.test(id) || isInPath(text, m.index, m.index + end)) continue
      if (!found.includes(id)) found.push(id)
      break
    }
  }
  return found
}

// What each id in these texts stands for, one line each. `own` is the id the texts belong to: it stands beside its
// sentence. An id whose title the texts say already needs no line.
export function told(texts: string[], own: string, names: FactoryPanelNames): string[] {
  const ids = new Set(texts.flatMap(text => idsIn(text, names)))
  ids.delete(own)
  const isSaid = (title: string) => texts.some(text => text.includes(title.replace(/\.$/, '')))
  return [...ids].flatMap(id =>
    (names[id] ?? []).filter(n => !isSaid(n.title)).map(n => t('idStandsFor', { id, label: n.label, title: n.title })),
  )
}
