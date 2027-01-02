import type { ToneName } from '../tokens'
import { ink, tone } from '../theme'
import { t } from '../strings'
import { countWaits, isWaitsUnread } from '../waits'
import { noop } from './context'
import type { Ctx, Kids } from './context'

// The row above the prompt: one button. Null when the data gives nothing to say yet.
export function statusRow(ctx: Ctx) {
  const { Button, Text } = ctx.ui
  const d = ctx.data
  if (d.folder === 'not-factory' || d.folder === 'no-engine') return null
  const m = d.model
  if (d.failed || (m === null && d.phase === 'ready')) {
    return (
      <Button key="open-panel" plain onPress={noop}>
        <Text color={ink.muted}>{t('readFailedBand')}</Text>
        <Text color={ink.muted}> </Text>
        <Text color={ink.accent}>{t('openPanel')}</Text>
      </Button>
    )
  }
  if (m === null) return null
  const waits = countWaits(m)
  const name: ToneName = waits > 0 ? 'warn' : m.finished ? 'ok' : 'info'
  const parts: Kids = []
  if (m.intent === '') {
    parts.push(<Text key="intent">{t('contextNoIntent')}</Text>)
  } else {
    parts.push(<Text key="sign" color={tone(name).dot} bold>{'● '}</Text>)
    parts.push(<Text key="intent" bold>{m.intent}</Text>)
    if (m.progress !== '') parts.push(<Text key="progress">{` ${m.progress}`}</Text>)
    const line = waits > 0 ? t('bandCount', { count: waits }) : t(isWaitsUnread(d) ? 'bandUnread' : 'nothingWaits')
    if (line !== '') parts.push(<Text key="count" color={waits > 0 ? ink.warn : ink.muted}>{` ${line}`}</Text>)
  }
  parts.push(<Text key="gap">{'  '}</Text>)
  parts.push(<Text key="open" color={ink.accent} bold>{t('openPanel')}</Text>)
  return (
    <Button key="open-panel" plain onPress={noop}>
      {parts}
    </Button>
  )
}
