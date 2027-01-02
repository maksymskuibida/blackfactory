import type { FactoryPanelItem, FactoryPanelSection } from '../../types'
import { toneOf } from '../tones'
import type { Ctx } from './context'
import { partOf } from './parts'

// How much of a long text is drawn. The app draws nothing of the whole pane when it holds too much, and nobody reads
// hundreds of lines beside a chat. So a section starts with its first items and each press opens the next ones, up to a
// number for the whole file. What waits for the person and what is blocked or failed is drawn wherever it stands, unless
// there are so many that the app would draw nothing of the pane: see fit.ts.
export const STEP = 30
export const MOST = 300

// What a section may draw: this many items from its start, and whether a press can open more of it.
export type Cut = { limit: number; hasMore: boolean }

export function moreKey(at: string, step: number): string {
  return `more:${at}:${step}`
}

// How often the person opened the next items of a section.
export function stepsOf(ctx: Ctx, at: string): number {
  let steps = 0
  while (ctx.choices.folds[moreKey(at, steps + 1)] === true) steps += 1
  return steps
}

function countOf(section: FactoryPanelSection): number {
  return section.groups.reduce((n, g) => n + g.items.length, 0)
}

// The cuts of the sections of one file. Each gets its first items before any gets its next ones, so that a press in one
// takes nothing out of another. A section that is closed draws nothing and counts nothing.
export function cutsOf(ctx: Ctx, sections: FactoryPanelSection[], atOf: (i: number) => string, isClosed: (s: FactoryPanelSection, i: number) => boolean): Cut[] {
  let left = Math.min(MOST, ctx.most ?? MOST)
  const take = (n: number): number => {
    const got = Math.min(n, left)
    left -= got
    return got
  }
  const wanted = sections.map((s, i) => (isClosed(s, i) ? 0 : countOf(s)))
  const limits = wanted.map(n => take(Math.min(n, STEP)))
  wanted.forEach((n, i) => {
    limits[i] = limits[i]! + take(Math.min(n - limits[i]!, STEP * stepsOf(ctx, atOf(i))))
  })
  // Where the room is short, a press could open nothing more.
  return limits.map(limit => ({ limit, hasMore: left > 0 && ctx.most === undefined }))
}

// Whether an item is drawn wherever it stands. The word counts also where its writer chose another colour for it.
export function isUrgent(item: FactoryPanelItem): boolean {
  const state = partOf(item, 'state')
  return item.waitsForYou || toneOf(state) === 'crit' || (state !== '' && toneOf(state, partOf(item, 'tone')) === 'crit')
}
