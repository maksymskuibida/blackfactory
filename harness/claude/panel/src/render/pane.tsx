import type { FactoryPanelTab } from '../../types'
import { ink, space } from '../theme'
import { olderLine } from '../panel'
import { t } from '../strings'
import type { StringKey } from '../strings'
import { noop } from './context'
import type { Ctx, Kids } from './context'
import { button, dim, heading } from './parts'
import { cleanupTab } from './cleanup'
import { ledgerTab } from './ledger'
import { errorLine, foot, header, overview } from './overview'

const TABS: [FactoryPanelTab, StringKey][] = [
  ['overview', 'tabOverview'],
  ['ledger', 'tabLedger'],
  ['cleanup', 'tabCleanup'],
]

function tabs(ctx: Ctx) {
  const { Box } = ctx.ui
  return (
    <Box key="tabs" flexDirection="row" flexWrap="wrap" gap={space(2)}>
      {TABS.map(([id, word]) => button(ctx, `tab:${id}`, t(word), noop, { primary: ctx.choices.tab === id }))}
    </Box>
  )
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

// What the pane draws: the header, the tab row and the screen of the chosen tab.
export function pane(ctx: Ctx) {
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
      rows.push(tabs(ctx))
      const tab = ctx.choices.tab
      if (tab !== 'overview' && d.unread.includes(tab)) rows.push(<Box key="unread">{dim(ctx, t('partUnread'))}</Box>)
      else rows.push(tab === 'ledger' ? ledgerTab(ctx, m) : tab === 'cleanup' ? cleanupTab(ctx, m) : overview(ctx, m))
    }
    rows.push(foot(ctx))
  }
  return (
    <Box flexDirection="column" gap={space(3)}>
      {rows}
    </Box>
  )
}
