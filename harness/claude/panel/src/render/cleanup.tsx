import type { FactoryPanelCleanupEntry, FactoryPanelModel, FactoryPanelSize } from '../../types'
import { ink, space } from '../theme'
import { told } from '../names'
import { CLEANUP_FOLD } from '../panel'
import { t } from '../strings'
import type { ToneName } from '../tokens'
import type { Ctx, Kids } from './context'
import { capped, card, dim, folded, heading, leftLine, tag } from './parts'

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

// The cleanup list, closed until the person opens it: every entry, then the worktrees no entry names.
export function cleanupCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  if (ctx.data.unread.includes('cleanup')) return card(ctx, null, 'cleanup', [dim(ctx, t('partUnread'))])
  const { entries, nobodys } = m.cleanup
  if (entries.length + nobodys.length === 0) return null
  const count = entries.filter(e => e.state !== 'done' && e.state !== 'stays').length + nobodys.length
  const listed = capped(ctx, entries)
  const unnamed = capped(ctx, nobodys)
  const inside = (): Kids => [
    ...listed.shown.map(e => row(ctx, m, e)),
    leftLine(ctx, listed.left),
    nobodys.length === 0 ? null : (
      <Box key="nobodys" flexDirection="column" gap={space(1)}>
        {heading(ctx, t('cleanupNobodys'))}
        {unnamed.shown.map((path, i) => <Text key={`nobody-${i}`}>{path}</Text>)}
        {leftLine(ctx, unnamed.left)}
      </Box>
    ),
  ]
  return card(ctx, null, 'cleanup', [folded(ctx, CLEANUP_FOLD, t('cleanupCount', { count }), [], inside)])
}
