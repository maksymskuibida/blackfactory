import type { FactoryPanelGate, FactoryPanelModel } from '../../types'
import { ink, space } from '../theme'
import { told } from '../names'
import { t } from '../strings'
import type { ToneName } from '../tokens'
import { VERSION } from '../version'
import { noop, widthOf } from './context'
import type { Ctx, Kids } from './context'
import { button, card, dim, heading, stamp, tag } from './parts'

// The space and the intent the session speaks of. The names are data and wrap in a narrow pane.
function context(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  if (m.intent === '') return t('contextNoIntent') !== '' ? <Text key="no-intent">{t('contextNoIntent')}</Text> : null
  const named = (key: 'contextSpace' | 'contextIntent', name: string) => (
    <Box key={key} gap={space(1)} flexWrap="wrap" alignItems="center">
      {t(key) !== '' ? <Text color={ink.muted}>{t(key)}</Text> : null}
      <Text bold>{name}</Text>
    </Box>
  )
  return (
    <Box key="context" gap={space(2)} flexWrap="wrap" alignItems="center">
      {m.space !== '' ? named('contextSpace', m.space) : null}
      {named('contextIntent', m.intent)}
    </Box>
  )
}

export function header(ctx: Ctx, m: FactoryPanelModel | null) {
  const { Box } = ctx.ui
  const narrow = widthOf(ctx.cols) === 'narrow'
  return (
    <Box
      key="header"
      flexDirection={narrow ? 'column' : 'row'}
      flexWrap="wrap"
      justifyContent="space-between"
      alignItems={narrow ? 'flex-start' : 'center'}
      gap={space(2)}
    >
      <Box gap={space(2)} flexWrap="wrap" alignItems="center">
        {m ? context(ctx, m) : null}
      </Box>
      <Box gap={space(2)} alignItems="center">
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

function waitingCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  const rows: Kids = [heading(ctx, t('waitsOnYou'))]
  if (m.waiting.length === 0) rows.push(dim(ctx, t('nothingWaits')))
  m.waiting.forEach((sentence, i) =>
    rows.push(
      <Box key={`wait-row-${i}`}>
        <Text>{sentence}</Text>
      </Box>,
    ),
  )
  rows.push(...idLines(ctx, m, m.waiting))
  return card(ctx, m.waiting.length > 0 ? 'warn' : null, 'waiting', rows)
}

function leftCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  const rows: Kids = [heading(ctx, t('leftToDo'))]
  if (m.checklist.length === 0) rows.push(dim(ctx, t('nothingLeft')))
  m.checklist.forEach((sentence, i) =>
    rows.push(
      <Box key={`left-${i}`}>
        <Text>{sentence}</Text>
      </Box>,
    ),
  )
  rows.push(...idLines(ctx, m, m.checklist))
  return card(ctx, null, 'left', rows)
}

function gateTag(gate: FactoryPanelGate): { word: string; tone: ToneName } {
  if (gate.approved) return { word: t('gateApproved'), tone: 'ok' }
  if (gate.notCounted) return { word: t('gateNotCounted'), tone: 'info' }
  if (gate.answeredLater) return { word: t('gateAnsweredLater'), tone: 'info' }
  if (gate.turnedDown) return { word: t('gateTurnedDown'), tone: 'info' }
  if (gate.pageLinked) return { word: t('gateWaits'), tone: 'warn' }
  return { word: t('gateNoLink'), tone: 'info' }
}

function gatesCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  const rows: Kids = [heading(ctx, t('gates'))]
  if (m.gates.length === 0) rows.push(dim(ctx, t('noGates')))
  for (const gate of m.gates) {
    const state = gateTag(gate)
    rows.push(
      <Box key={`gate-${gate.name}`} gap={space(2)} flexWrap="wrap" alignItems="center">
        <Text bold>{gate.name}</Text>
        {tag(ctx, state.tone, state.word)}
      </Box>,
    )
  }
  return card(ctx, null, 'gates', rows)
}

// The notes wait behind a fold, with their number.
function notesCard(ctx: Ctx, m: FactoryPanelModel) {
  const { Text } = ctx.ui
  if (m.notes.length === 0) return null
  const open = ctx.choices.folds['notes'] === true
  const rows: Kids = [heading(ctx, t('notes', { count: m.notes.length }))]
  if (open) {
    m.notes.forEach((n, i) => rows.push(<Text key={`note-${i}`}>{`${n.id}: ${n.sentence}`}</Text>))
    rows.push(...idLines(ctx, m, m.notes.map(n => `${n.id}: ${n.sentence}`)))
  }
  rows.push(button(ctx, 'fold:notes', open ? t('hideDetails') : t('showDetails'), noop, { plain: true }))
  return card(ctx, null, 'notes', rows)
}

export function foot(ctx: Ctx) {
  return dim(ctx, t('version', { version: VERSION }))
}

// The overview: progress, what waits on the human, what is left to do and the gates.
export function overview(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  // With no intent chosen the engine has nothing to say about one.
  if (m.intent === '') return null
  return (
    <Box key="overview" flexDirection="column" gap={space(3)}>
      {m.checked ? null : dim(ctx, t('notChecked'))}
      {m.progress !== '' ? <Text key="progress">{m.progress}</Text> : null}
      {waitingCard(ctx, m)}
      {leftCard(ctx, m)}
      {notesCard(ctx, m)}
      {gatesCard(ctx, m)}
    </Box>
  )
}
