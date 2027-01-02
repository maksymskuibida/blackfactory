import type { FactoryPanelModel } from '../../types'
import { ink, space } from '../theme'
import { linkOf } from '../tones'
import { t } from '../strings'
import { gateOf, waitsOf } from '../waits'
import type { Ctx, Kids } from './context'
import { link, progress, textOf } from './parts'
import { isHeadLive, oldLine } from './old'
import { wordOf } from './work'

// The short card under a tool call in the app on a phone, which draws no pane. It is for a look in passing: the first few
// of what waits and of the other sessions, each with the number that is left.
const FEW = 3

function few(all: string[]): string[] {
  return all.length <= FEW ? all : [...all.slice(0, FEW), t('andMore', { count: all.length - FEW })]
}

// The other sessions of the intent in one line, each with its state.
function others(m: FactoryPanelModel): string {
  const jobs = m.jobs.filter(j => j.isOpen && j.name !== m.here.job && (j.state !== null || j.handback !== null))
  return few(jobs.map(j => t('sessionState', { name: j.title, state: wordOf(j).word }))).join(' · ')
}

// Null when there is nothing to say: no factory, no intent, or a first read that is not in yet.
export function phoneCard(ctx: Ctx, row: unknown) {
  const { Box, Text } = ctx.ui
  const m = ctx.data.model
  if (ctx.data.folder !== 'factory' || m === null || m.intent === '') return null
  const note = m.jobs.find(j => j.name === m.here.job && j.handback === null)?.state ?? m.ledger
  const head = note?.head ?? []
  const why = note === null ? '' : oldLine(ctx, note)
  const isOld = why !== '' && note !== null && isHeadLive(note)
  const [now, next] = [textOf(head, 'now'), textOf(head, 'next')]
  const { told, mine, asked } = waitsOf(m)
  const waits = [
    ...told.map(sentence => {
      const gate = gateOf(m, sentence)
      return { sentence, address: gate === undefined ? '' : `${gate.page} ${t('gatePage', { name: gate.name })}` }
    }),
    ...[...mine, ...asked.map(a => a.item)].map(item => ({ sentence: item.sentence, address: textOf(item.parts, 'link') })),
  ]
  const sessions = others(m)
  const line = (key: string, text: string, color?: string, isBold = false) => {
    if (text === '') return null
    return <Text key={key} bold={isBold} color={color}>{text}</Text>
  }
  const wait = (w: { sentence: string; address: string }, i: number) => (
    <Box key={`wait-${i}`} flexDirection="column">
      <Text>{w.sentence}</Text>
      {linkOf(w.address) === null ? null : link(ctx, w.address)}
    </Box>
  )
  const hasWaits = waits.length > 0
  const rest = waits.length - FEW
  const lines: Kids = [
    line('now', now || m.ledger?.title || m.intent, isOld ? ink.muted : undefined, true),
    line('next', next === '' ? '' : t('next', { text: next })),
    progress(ctx, textOf(head, 'progress') || m.plain || m.progress, 'progress'),
    line('old', why, ink.warn, true),
    line('waits', t(hasWaits ? 'waitsOnYou' : 'nothingWaits'), hasWaits ? ink.warn : ink.muted, true),
    ...waits.slice(0, FEW).map(wait),
    line('wait-more', rest > 0 ? t('andMore', { count: rest }) : '', ink.muted),
    line('sessions', sessions === '' ? '' : t('sessionsLine', { list: sessions }), ink.muted),
  ]
  // The frame on the box that holds the row and the lines is what makes the app draw them as a card.
  return (
    <Box key="state-card" flexDirection="column" borderStyle="round" borderColor={hasWaits ? ink.warn : ink.muted} padding={space(2)} gap={space(1)}>
      {row as Kids[number]}
      {lines}
    </Box>
  )
}
