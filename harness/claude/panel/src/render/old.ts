import type { FactoryPanelNote } from '../../types'
import { t } from '../strings'
import type { Ctx } from './context'
import { ago, isLive, partOf, textOf } from './parts'

// After this long a text that says something runs is old, whoever wrote it.
const OLD_MS = 60 * 60_000

// Whether the head says that something runs: by its state, or by what it does now when it has none.
export function isHeadLive(note: FactoryPanelNote): boolean {
  const state = textOf(note.head, 'state')
  return state === '' ? textOf(note.head, 'now') !== '' : isLive(state, textOf(note.head, 'tone'))
}

// Why a text is old, or nothing. Only one that says somewhere that something runs or is blocked turns old. What waits
// for the person is not counted: it stands on top until somebody takes it out.
export function oldLine(ctx: Ctx, note: FactoryPanelNote): string {
  const items = note.sections.flatMap(s => s.groups).flatMap(g => g.items).filter(i => !i.waitsForYou)
  if (note.written === 0 || !(isHeadLive(note) || items.some(i => isLive(partOf(i, 'state'), partOf(i, 'tone'))))) return ''
  if (note.workedAfter) return t('oldWorked', { ago: ago(ctx, note.written) })
  return ctx.now - note.written > OLD_MS ? t('oldTime', { ago: ago(ctx, note.written) }) : ''
}
