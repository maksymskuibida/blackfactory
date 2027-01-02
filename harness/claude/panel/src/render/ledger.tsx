import type { FactoryPanelItem, FactoryPanelModel, FactoryPanelSection } from '../../types'
import { ink, space } from '../theme'
import { toneOf, worry } from '../tones'
import { t } from '../strings'
import { noop } from './context'
import type { Ctx, Kids } from './context'
import { button, capped, card, dim, folded, goesBelow, heading, isLive, itemRow, partLine, partOf, rows, tag } from './parts'
import { cutsOf, isUrgent, moreKey, stepsOf } from './cut'
import type { Cut } from './cut'
import { oldLine } from './old'

// What waits for the person stands on top with every detail, and nowhere else. A section or a group that held nothing
// else is not drawn. One that the writer left empty is.
export function withoutWaits(sections: FactoryPanelSection[]): FactoryPanelSection[] {
  const isLeft = (before: FactoryPanelItem[], after: FactoryPanelItem[]) => before.length === 0 || after.length > 0
  return sections.flatMap(s => {
    const groups = s.groups.flatMap(g => {
      const items = g.items.filter(i => !i.waitsForYou)
      return isLeft(g.items, items) ? [{ ...g, items }] : []
    })
    return s.groups.length === 0 || groups.length > 0 ? [{ ...s, groups }] : []
  })
}

function isFolded(section: FactoryPanelSection): boolean {
  return section.draw.trim().toLowerCase() === 'folded'
}

// What stands after the items that are drawn when there are more: a press for the next ones, or where to read them.
function restLine(ctx: Ctx, count: number, bad: number, at: string, cut: Cut) {
  const { Box } = ctx.ui
  if (count === 0) return null
  const where = at.startsWith('ledger:') ? 'moreInLedger' : 'moreInState'
  const next = () => button(ctx, `fold:${moreKey(at, stepsOf(ctx, at) + 1)}`, t('andMore', { count }), noop, { plain: true })
  // Blocked and failed items are left out only where the room is short.
  const line = () => (bad === 0 ? t(where, { count }) : t('moreBad', { line: t(where, { count }), bad }))
  return <Box key="more">{cut.hasMore && bad === 0 ? next() : dim(ctx, line())}</Box>
}

// How many blocked and failed items of one file can still be drawn past their cuts.
type Trouble = { left: number }

// The groups of a section with their items, as many as its cut allows. The states of one card stand all in the same way,
// whatever group they are in.
function groupsOf(ctx: Ctx, m: FactoryPanelModel, section: FactoryPanelSection, at: string, isOld: boolean, cut: Cut, trouble: Trouble): Kids {
  const { Box, Text } = ctx.ui
  let place = 0
  let rest = 0
  let bad = 0
  const isDrawn = (item: FactoryPanelItem) => {
    place += 1
    if (place <= cut.limit) return true
    const urgent = isUrgent(item)
    if (urgent && trouble.left > 0) {
      trouble.left -= 1
      return true
    }
    rest += 1
    if (urgent) bad += 1
    return false
  }
  const groups = section.groups.map((g, n) => g.items.flatMap((item, i) => (isDrawn(item) ? [itemRow(ctx, m, item, `${at}:${n}:${i}`, isOld)] : [])))
  const isBelow = goesBelow(ctx, groups.flat())
  // A way to draw it that the panel does not know stands as it was written.
  const how = section.draw === '' || isFolded(section) ? null : <Text key="draw" color={ink.muted}>{partLine('draw', section.draw)}</Text>
  const isCutOff = (n: number) => groups[n]!.length === 0 && section.groups[n]!.items.length !== 0
  // A group of which nothing is drawn has no heading either.
  const drawn = section.groups.flatMap((g, n) => (isCutOff(n) ? [] : [
    <Box key={`group-${n}`} flexDirection="column" gap={space(2)}>
      {g.name === '' ? null : <Text bold>{g.name}</Text>}
      {rows(ctx, groups[n]!, isBelow)}
    </Box>,
  ]))
  return [how, ...drawn, restLine(ctx, rest, bad, at, cut)]
}

// The most worrying state in a section, so that a fold hides no trouble.
function worst(ctx: Ctx, section: FactoryPanelSection, isOld: boolean) {
  const states = section.groups.flatMap(g => g.items).map(i => {
    const [word, told] = [partOf(i, 'state'), partOf(i, 'tone')]
    return { word, tone: toneOf(word, told), isOld: isOld && isLive(word, told) }
  })
  const most = states.filter(s => s.word !== '' && worry(s.tone) > 0).sort((a, b) => worry(b.tone) - worry(a.tone))[0]
  return most === undefined ? null : tag(ctx, most.isOld ? 'neutral' : most.tone, most.word)
}

// A section that asks to be folded: its name, the number of its items and its most worrying state.
function foldedSection(ctx: Ctx, m: FactoryPanelModel, s: FactoryPanelSection, key: string, at: string, isOld: boolean, cut: Cut, trouble: Trouble) {
  const count = s.groups.reduce((n, g) => n + g.items.length, 0)
  return folded(ctx, key, s.name, [dim(ctx, String(count)), worst(ctx, s, isOld)], () => groupsOf(ctx, m, s, at, isOld, cut, trouble))
}

// The sections of one file as they are drawn. `from` is where they stand, `keyOf` the key of a fold.
export function sectionsOf(ctx: Ctx, m: FactoryPanelModel, sections: FactoryPanelSection[], from: string, keyOf: (s: FactoryPanelSection, i: number) => string, isOld: boolean, nameOf: (name: string) => Kids): Kids[] {
  const atOf = (i: number) => `${from}:${i}`
  const cuts = cutsOf(ctx, sections, atOf, (s, i) => isFolded(s) && ctx.choices.folds[keyOf(s, i)] !== true)
  const trouble: Trouble = { left: ctx.most ?? Infinity }
  const { shown, left } = capped(ctx, sections)
  const out = shown.map((s, i) => {
    if (isFolded(s)) return [foldedSection(ctx, m, s, keyOf(s, i), atOf(i), isOld, cuts[i]!, trouble)]
    return [...nameOf(s.name), ...groupsOf(ctx, m, s, atOf(i), isOld, cuts[i]!, trouble)]
  })
  if (left === 0) return out
  const bad = sections.slice(shown.length).flatMap(s => s.groups.flatMap(g => g.items)).filter(isUrgent).length
  return [...out, [dim(ctx, t(bad === 0 ? 'moreSections' : 'moreSectionsBad', { count: left, bad }))]]
}

// The sections of the ledger, each in a card: a list, or folded when it asks for that.
export function ledgerCards(ctx: Ctx, m: FactoryPanelModel): Kids {
  if (m.ledger === null) {
    return ctx.data.unread.includes('ledger') ? [card(ctx, null, 'ledger-unread', [dim(ctx, t('partUnread'))])] : []
  }
  const isOld = oldLine(ctx, m.ledger) !== ''
  const cards = sectionsOf(ctx, m, withoutWaits(m.ledger.sections), 'ledger', (s, i) => `section:${s.name}:${i}`, isOld, name => [heading(ctx, name)])
  return cards.map((inside, i) => card(ctx, null, `section-${i}`, inside))
}
