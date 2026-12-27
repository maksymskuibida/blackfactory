import type { FactoryPanelCleanupEntry, FactoryPanelModel, FactoryPanelSize } from '../../types'
import { ink, space } from '../theme'
import { told } from '../names'
import { t } from '../strings'
import type { ToneName } from '../tokens'
import type { Ctx, Kids } from './context'
import { card, dim, heading, tag } from './parts'

export function sizeText(size: FactoryPanelSize): string {
  const b = size.bytes
  const body =
    b >= 1e9
      ? t('sizeGB', { n: (b / 1e9).toFixed(1) })
      : b >= 1e6
        ? t('sizeMB', { n: Math.round(b / 1e6) })
        : b >= 1e3
          ? t('sizeKB', { n: Math.round(b / 1e3) })
          : t('sizeB', { n: b })
  return size.partial ? t('sizeAtLeast', { size: body }) : body
}

function stateTag(state: string): { word: string; tone: ToneName } {
  if (state === 'done') return { word: t('cleanupDone'), tone: 'ok' }
  if (state === 'stays') return { word: t('cleanupStays'), tone: 'neutral' }
  return { word: t('cleanupLeft'), tone: 'warn' }
}

function row(ctx: Ctx, m: FactoryPanelModel, e: FactoryPanelCleanupEntry) {
  const { Box, Text } = ctx.ui
  const state = stateTag(e.state)
  const size = ctx.data.sizes[e.key] ?? e.size
  const present = e.present === null ? '' : e.present ? t('pathStill') : t('pathGone')
  return (
    <Box key={`entry-${e.key}`} flexDirection="column" gap={space(1)}>
      <Box gap={space(2)} flexWrap="wrap" alignItems="center">
        <Text bold>{e.key}</Text>
        {tag(ctx, state.tone, state.word)}
        <Text color={ink.muted}>{e.kind}</Text>
        {size !== null && e.present !== false ? <Text color={ink.muted}>{sizeText(size)}</Text> : null}
      </Box>
      <Text>{e.target}</Text>
      {dim(ctx, e.state === 'stays' && e.staysWhy !== '' ? e.staysWhy : e.why)}
      {told([e.target, e.state === 'stays' && e.staysWhy !== '' ? e.staysWhy : e.why], e.key, m.names).map((line, i) => <Text key={`id-${i}`} color={ink.muted}>{line}</Text>)}
      {dim(ctx, present)}
      {e.elsewhere === 'machine' ? dim(ctx, t('onAnotherMachine')) : null}
      {e.elsewhere === 'remote' ? dim(ctx, t('onTheRemote')) : null}
      {e.sealed ? null : dim(ctx, t('cleanupUnsealed', { who: e.who }))}
    </Box>
  )
}

// The Cleanup tab: every entry of the list, then the worktrees no entry names.
export function cleanupTab(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  const { entries, nobodys } = m.cleanup
  const rows: Kids = [heading(ctx, t('cleanupList'))]
  if (entries.length === 0) rows.push(dim(ctx, t('cleanupEmpty')))
  for (const e of entries) rows.push(row(ctx, m, e))
  return (
    <Box key="cleanup" flexDirection="column" gap={space(3)}>
      {card(ctx, null, 'entries', rows)}
      {nobodys.length > 0
        ? card(ctx, 'warn', 'nobodys', [heading(ctx, t('cleanupNobodys')), ...nobodys.map((path, i) => <Text key={`nobody-${i}`}>{path}</Text>)])
        : null}
    </Box>
  )
}
