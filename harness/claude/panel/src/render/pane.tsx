import { ink, space } from '../theme'
import { olderLine } from '../panel'
import type { FactoryPanelModel } from '../../types'
import { t } from '../strings'
import { widthOf } from './context'
import type { Ctx, Kids } from './context'
import { isFit, ROOMS } from './fit'
import { heading } from './parts'
import { cleanupCard } from './cleanup'
import { ledgerCards } from './ledger'
import { checksCard, errorLine, foot, header, leftCard, notesCard, openIntents, waitingCard } from './overview'
import { hereCards, sessionsCard } from './work'

// The whole on one page: what this session does, what waits for the person, the other sessions, the ledger, and what the
// engine knows. A wide pane has the ledger beside the rest.
function page(ctx: Ctx, m: FactoryPanelModel): Kids {
  const { Box, Text } = ctx.ui
  const top = (c: Ctx): Kids => [...hereCards(c, m), waitingCard(c, m), sessionsCard(c, m)]
  const facts = (c: Ctx): Kids => [leftCard(c, m), notesCard(c, m), checksCard(c, m), cleanupCard(c, m)]
  const unchecked = m.checked ? null : <Text key="unchecked" color={ink.muted}>{t('notChecked')}</Text>
  const hasLedger = ledgerCards(ctx, m).length > 0
  if (widthOf(ctx.cols) !== 'wide' || !hasLedger) return [unchecked, ...top(ctx), ...ledgerCards(ctx, m), ...facts(ctx)]
  const column: Ctx = { ...ctx, cols: Math.floor((ctx.cols - 2) / 2), isColumn: true }
  const side = (key: string, cards: Kids) => (
    <Box key={key} flexDirection="column" gap={space(3)} width="49%">
      {cards}
    </Box>
  )
  return [
    unchecked,
    <Box key="columns" flexDirection="row" justifyContent="space-between" alignItems="flex-start">
      {side('work', [...top(column), ...facts(column)])}
      {side('ledger', ledgerCards(column, m))}
    </Box>,
  ]
}

function placeholder(ctx: Ctx) {
  const { Box, Text } = ctx.ui
  const bar = (n: number) => '▒'.repeat(Math.max(4, Math.min(n, ctx.cols - 2)))
  return (
    <Box key="placeholder" flexDirection="column" gap={space(2)}>
      {heading(ctx, t('loading'))}
      <Text color={ink.muted}>{bar(24)}</Text>
      <Text color={ink.muted}>{bar(36)}</Text>
      <Text color={ink.muted}>{bar(18)}</Text>
    </Box>
  )
}

// What the pane draws, with lists as long as the app takes.
export function pane(ctx: Ctx) {
  let tree = whole(ctx)
  for (const most of ROOMS) {
    if (isFit(tree)) break
    tree = whole({ ...ctx, most })
  }
  return tree
}

// The header, what could not be read, and the page.
function whole(ctx: Ctx) {
  const { Box, Text } = ctx.ui
  const d = ctx.data
  const m = d.model
  const rows: Kids = []
  if (d.folder === 'not-factory') {
    rows.push(<Text key="not-factory">{t('notFactory')}</Text>)
  } else if (d.folder === 'no-engine') {
    rows.push(errorLine(ctx))
  } else {
    rows.push(header(ctx, m))
    rows.push(errorLine(ctx))
    if (d.olderEngine !== '') rows.push(<Text key="older" color={ink.warn}>{olderLine(d.olderEngine)}</Text>)
    if (m === null) {
      if (d.phase === 'loading') rows.push(placeholder(ctx))
    } else if (m.intent !== '') {
      rows.push(...page(ctx, m))
    } else {
      rows.push(openIntents(ctx, m))
    }
    rows.push(foot(ctx))
  }
  return (
    <Box flexDirection="column" gap={space(3)}>
      {rows}
    </Box>
  )
}
