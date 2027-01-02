import type { FactoryPanelGate, FactoryPanelItem, FactoryPanelModel } from '../../types'
import { ink, size, space } from '../theme'
import { told } from '../names'
import { t } from '../strings'
import type { ToneName } from '../tokens'
import { linkOf } from '../tones'
import { VERSION } from '../version'
import { gateOf, isWaitsUnread, waitsOf } from '../waits'
import { noop, widthOf } from './context'
import type { Ctx, Kids } from './context'
import { ago, button, capped, card, dim, heading, leftLine, link, partLine, rows, stamp } from './parts'
import type { Row } from './parts'

// What the panel speaks of: the title of the ledger or the name of the intent, then where the work stands in plain words.
function context(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  if (m.intent === '') return t('contextNoIntent') !== '' ? <Text key="no-intent">{t('contextNoIntent')}</Text> : null
  const name = m.space === '' || m.space === 'default' ? m.intent : `${m.space}/${m.intent}`
  const title = m.ledger?.title ?? ''
  const stands = [title === '' ? '' : name, m.plain || m.progress].filter(x => x !== '').join(' · ')
  return (
    <Box key="context" flexDirection="column">
      <Text bold size={size.heading}>
        {title === '' ? name : title}
      </Text>
      {dim(ctx, stands)}
    </Box>
  )
}

// The columns of the stamp and the button, with the gap before them.
const BESIDE_TITLE = 28

export function header(ctx: Ctx, m: FactoryPanelModel | null) {
  const { Box } = ctx.ui
  // The stamp and the button stand beside the title only where the title keeps its line.
  const title = m?.ledger?.title || (m?.intent ?? '')
  const narrow = widthOf(ctx.cols) === 'narrow' || [...title].length + BESIDE_TITLE > ctx.cols
  return (
    <Box
      key="header"
      flexDirection={narrow ? 'column' : 'row'}
      justifyContent="space-between"
      alignItems="flex-start"
      gap={space(2)}
    >
      <Box flexShrink={1}>{m ? context(ctx, m) : null}</Box>
      <Box gap={space(2)} alignItems="center" flexShrink={0}>
        {dim(ctx, stamp(ctx))}
        {button(ctx, 'refresh', t('refresh'), noop, { primary: true, hotkey: 'r' })}
      </Box>
    </Box>
  )
}

export function errorLine(ctx: Ctx) {
  const { Text } = ctx.ui
  const d = ctx.data
  if (d.folder === 'no-engine') {
    return (
      <Text key="error" color={ink.bad}>
        {t('noEngine', { bf: d.engine })}
      </Text>
    )
  }
  if (!d.failed) return null
  return (
    <Text key="error" color={ink.bad}>
      {t('readFailed', { message: d.error })}
    </Text>
  )
}

// What the ids in these sentences stand for, where the sentences do not say it.
function idLines(ctx: Ctx, m: FactoryPanelModel, sentences: string[]): Kids {
  const { Text } = ctx.ui
  return told(sentences, '', m.names).map((line, i) => <Text key={`id-${i}`} color={ink.muted}>{line}</Text>)
}

// An item that waits for the person, with every detail open and its link.
function waitRow(ctx: Ctx, m: FactoryPanelModel, item: FactoryPanelItem, from: string) {
  const { Box, Text } = ctx.ui
  const parts = item.parts.filter(([name, text]) => !(name === 'waits' && text.trim().toLowerCase() === 'you') && !(name === 'link' && text !== ''))
  const lines = [...parts.map(([name, text]) => partLine(name, text)), ...told([item.sentence, ...item.parts.map(p => p[1])], item.id, m.names)]
  return (
    <Box flexDirection="column" gap={space(1)}>
      <Text>{item.sentence}</Text>
      {from === '' ? null : dim(ctx, from)}
      {lines.map((line, i) => <Text key={`line-${i}`} color={ink.muted}>{line}</Text>)}
      {item.parts.filter(p => p[0] === 'link' && p[1] !== '').map((p, i) => link(ctx, p[1], `link-${i}`))}
    </Box>
  )
}

// What waits for the person, once and nowhere else: the engine's list, the items of the ledger with all they say, and what
// a session asks in the state of its job.
export function waitingCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text, Link } = ctx.ui
  const { told: sentences, mine, asked } = waitsOf(m)
  // The engine's list comes first, then the items, until the room is full.
  const first = capped(ctx, sentences)
  const room: Ctx = ctx.most === undefined ? ctx : { ...ctx, most: ctx.most - first.shown.length }
  const second = capped(room, mine)
  const third = capped(ctx.most === undefined ? ctx : { ...ctx, most: room.most! - second.shown.length }, asked)
  const left = first.left + second.left + third.left
  const shown: Kids = first.shown.map(sentence => {
    const gate = gateOf(m, sentence)
    const page = gate === undefined ? null : linkOf(gate.page)
    return (
      <Box flexDirection="column" gap={space(1)}>
        <Text>{sentence}</Text>
        {told([sentence], '', m.names).map((line, i) => <Text key={`id-${i}`} color={ink.muted}>{line}</Text>)}
        {gate === undefined || page === null ? null : <Link href={page.href} label={t('gatePage', { name: gate.name })} />}
      </Box>
    )
  })
  shown.push(...second.shown.map(item => waitRow(ctx, m, item, '')), ...third.shown.map(a => waitRow(ctx, m, a.item, a.from)))
  const unread = isWaitsUnread(ctx.data) ? <Text key="unread" color={ink.warn}>{t('waitsUnread')}</Text> : null
  if (shown.length === 0) {
    // After a failed read the last view can be stale, so it does not say that nothing waits.
    if (unread !== null) return card(ctx, null, 'waiting', [unread])
    return ctx.data.failed ? null : card(ctx, null, 'waiting', [dim(ctx, t('nothingWaits'))])
  }
  return card(ctx, 'warn', 'waiting', [heading(ctx, t('waitsOnYou')), ...shown.map((row, i) => <Box key={`wait-row-${i}`}>{row}</Box>), leftLine(ctx, left), unread])
}

export function leftCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  if (m.checklist.length === 0) return null
  const inside: Kids = [heading(ctx, t('leftToDo'))]
  const { shown, left } = capped(ctx, m.checklist)
  shown.forEach((sentence, i) =>
    inside.push(
      <Box key={`left-${i}`}>
        <Text>{sentence}</Text>
      </Box>,
    ),
  )
  inside.push(leftLine(ctx, left), ...idLines(ctx, m, shown))
  return card(ctx, null, 'left', inside)
}

function gateTag(gate: FactoryPanelGate): { word: string; tone: ToneName } {
  if (gate.approved) return { word: t('gateApproved'), tone: 'ok' }
  if (gate.notCounted) return { word: t('gateNotCounted'), tone: 'info' }
  if (gate.answeredLater) return { word: t('gateAnsweredLater'), tone: 'info' }
  if (gate.turnedDown) return { word: t('gateTurnedDown'), tone: 'info' }
  if (gate.pageLinked) return { word: t('gateWaits'), tone: 'warn' }
  return { word: t('gateNoLink'), tone: 'info' }
}

// The gates, then the last run of each check.
export function checksCard(ctx: Ctx, m: FactoryPanelModel) {
  const gates: Row[] = m.gates.map(gate => {
    const state = gateTag(gate)
    return { key: `gate-${gate.name}`, text: t('gateName', { name: gate.name }), word: state.word, tone: state.tone, under: [] }
  })
  const checks: Row[] = m.checks.map(c => ({
    key: `check-${c.name}`,
    text: c.name,
    word: t(c.passed ? 'checkPassed' : 'checkFailed', { ago: ago(ctx, c.at) }),
    tone: c.passed ? 'ok' : 'crit',
    under: [],
  }))
  if (gates.length + checks.length === 0) return null
  const { shown, left } = capped(ctx, [...gates, ...checks])
  return card(ctx, null, 'checks', [heading(ctx, t('checksAndGates')), ...rows(ctx, shown), leftLine(ctx, left)])
}

// The notes wait behind a fold, with their number.
export function notesCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Text } = ctx.ui
  if (m.notes.length === 0) return null
  const open = ctx.choices.folds['notes'] === true
  const inside: Kids = [heading(ctx, t('notes', { count: m.notes.length }))]
  if (open) {
    const { shown, left } = capped(ctx, m.notes)
    shown.forEach((n, i) => inside.push(<Text key={`note-${i}`}>{`${n.id}: ${n.sentence}`}</Text>))
    inside.push(leftLine(ctx, left), ...idLines(ctx, m, shown.map(n => `${n.id}: ${n.sentence}`)))
  }
  inside.push(button(ctx, 'fold:notes', open ? t('hideDetails') : t('showDetails'), noop, { plain: true }))
  return card(ctx, null, 'notes', inside)
}

export function foot(ctx: Ctx) {
  return dim(ctx, t('version', { version: VERSION }))
}

// The intents that are open, for a session that works on none.
export function openIntents(ctx: Ctx, m: FactoryPanelModel) {
  const { Text } = ctx.ui
  if (m.openIntents.length === 0) return null
  const all: Row[] = m.openIntents.map(i => ({ key: `intent-${i.space}-${i.intent}`, text: i.space === 'default' ? i.intent : `${i.space}/${i.intent}`, isBold: true, word: i.state, tone: 'neutral', under: [] }))
  const { shown, left } = capped(ctx, all)
  return card(ctx, null, 'open-intents', [<Text key="say">{t('noIntentHere')}</Text>, ...rows(ctx, shown), leftLine(ctx, left)])
}
