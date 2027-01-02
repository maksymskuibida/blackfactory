import type { ToneName } from './tokens'

// The colour of a state. The writer's word is free, so the tone is guessed from the words the panel knows, and a part
// `tone:` says it outright. The most worrying known word wins: a state with a failure in it is never green.

const KNOWN: [ToneName, readonly string[]][] = [
  ['crit', ['blocked', 'failed', 'failing', 'broken', 'stuck', 'error']],
  ['warn', ['waiting', 'waits', 'paused', 'held', 'late']],
  ['info', ['running', 'building', 'working', 'started', 'reviewing', 'testing', 'reading']],
  ['ok', ['done', 'finished', 'passed', 'merged', 'landed', 'approved', 'fixed', 'answered', 'closed']],
]

// The words of `tone:`, and a few that mean the same.
const TOLD: Record<string, ToneName> = {
  good: 'ok',
  busy: 'info',
  wait: 'warn',
  bad: 'crit',
  plain: 'neutral',
  done: 'ok',
  running: 'info',
  waiting: 'warn',
  blocked: 'crit',
}

const NOTS = ['no', 'not', 'never']

// Whether the panel knows this word of `tone:`.
export function isTold(told: string): boolean {
  return Object.hasOwn(TOLD, told.trim().toLowerCase())
}

// A long file asks for the same few words thousands of times at each drawing, so each answer is kept.
const seen = new Map<string, ToneName>()

export function toneOf(state: string, told = ''): ToneName {
  const key = `${told}\n${state}`
  let name = seen.get(key)
  if (name === undefined) {
    if (seen.size >= 500) seen.clear()
    name = guess(state, told)
    seen.set(key, name)
  }
  return name
}

function guess(state: string, told: string): ToneName {
  if (isTold(told)) return TOLD[told.trim().toLowerCase()]!
  const words: string[] = state.toLowerCase().match(/[a-z]+/g) ?? []
  if (words.some(w => NOTS.includes(w))) return 'neutral'
  return KNOWN.find(([, known]) => words.some(w => known.includes(w)))?.[0] ?? 'neutral'
}

// How worrying a tone is, for the one tag that a folded section shows.
export function worry(tone: ToneName): number {
  return tone === 'crit' ? 2 : tone === 'warn' ? 1 : 0
}

// How far along a `progress:` says the work is, from 0 to 1: `3 of 7`, `3/7` or `60%`. Null for any other text.
export function shareOf(text: string): number | null {
  const of = /^(\d+)\s*(?:of|\/)\s*(\d+)$/.exec(text.trim())
  if (of && Number(of[2]) > 0) return Math.min(1, Number(of[1]) / Number(of[2]))
  const percent = /^(\d+)\s*%$/.exec(text.trim())
  return percent ? Math.min(1, Number(percent[1]) / 100) : null
}

// The app draws nothing of the whole pane when one address is longer than this, counted as it sends it.
const LONGEST_LINK = 2048

// How long an address can get at most when every letter outside plain ASCII is sent as `%` and a number.
function sentLength(href: string): number {
  return href.replace(/[^\x21-\x7e]/g, '%00%00%00').length
}

// A `link:` is an address with the name to show behind it. Null for any other text and for an address that is too long.
export function linkOf(text: string): { href: string; label: string } | null {
  const found = /^(https?:\/\/\S+)\s*(.*)$/.exec(text.trim())
  return found && sentLength(found[1]!) <= LONGEST_LINK ? { href: found[1]!, label: found[2] || found[1]! } : null
}
