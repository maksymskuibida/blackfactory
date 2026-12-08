import type { FactoryPanelModel, FactoryPanelWaitEntry, FactoryPanelWaitGroup } from '../../types'
import { space } from '../theme'
import { has, t } from '../strings'
import type { StringKey } from '../strings'
import type { ToneName } from '../tokens'
import { noop, widthOf } from './context'
import type { Ctx, Kids } from './context'
import { button, card, dim, heading, tag } from './parts'
import { httpsOnly } from './refs'

const LIMIT = 5

function cap(word: string): string {
  return word
    .split('_')
    .map(p => p.charAt(0).toUpperCase() + p.slice(1))
    .join('')
}

// The key of the tag of an entry's kind: `wait` and the kind's name, its variant where the kind has
// a word for each. The three keys the panel had before keep their names. A kind with no key has none.
export function waitKey(e: { kind: string; variant: string }): StringKey | null {
  // The three keys of before: open questions of a stage, and a unit by its state.
  const candidates =
    e.kind === 'questions'
      ? ['waitQuestion']
      : e.kind === 'unit'
        ? [`wait${cap(e.variant)}`]
        : [`wait${cap(e.kind)}${cap(e.variant)}`, `wait${cap(e.kind)}`]
  for (const k of candidates) if (has(k)) return k
  return null
}

// The state of an intent as a tag: its word and its tone, or nothing for a state with no key.
export function intentTag(state: string): { word: string; tone: ToneName } | null {
  const key = `intentState${cap(state)}`
  if (state === '' || !has(key)) return null
  const tone: ToneName = state === 'complete' ? 'ok' : state === 'archived' ? 'neutral' : 'info'
  return { word: t(key), tone }
}

function row(ctx: Ctx, e: FactoryPanelWaitEntry, i: number) {
  const { Box, Text, Link } = ctx.ui
  const key = waitKey(e)
  const narrow = widthOf(ctx.cols) === 'narrow'
  const link = httpsOnly(e.link)
  const where = t('waitingWhere', { space: e.space, intent: e.intent })
  return (
    <Box key={`wait-row-${i}`} flexDirection="column" gap={space(1)}>
      <Box flexDirection={narrow ? 'column' : 'row'} flexWrap="wrap" gap={space(2)} alignItems={narrow ? 'flex-start' : 'center'}>
        <Box gap={space(2)} flexWrap="wrap" alignItems="center">
          {key ? tag(ctx, 'warn', t(key), `wait-tag-${i}`) : null}
          {e.decidesMerge && t('waitGateMerge') !== '' ? <Text key={`merge-${i}`}>{t('waitGateMerge')}</Text> : null}
        </Box>
        <Box gap={space(2)} flexWrap="wrap" alignItems="center">
          <Text bold>{where}</Text>
          {e.own && t('waitingThisSession') !== '' ? tag(ctx, 'info', t('waitingThisSession'), `own-${i}`) : null}
        </Box>
      </Box>
      {e.sentence !== '' ? <Text>{e.sentence}</Text> : null}
      {link && t('openLink') !== '' ? <Link href={link} label={t('openLink')} /> : null}
    </Box>
  )
}

function lines(ctx: Ctx, groups: FactoryPanelWaitGroup[], name: 'waitingRules' | 'waitingSpaceChange', prefix: string): Kids {
  const { Box, Link } = ctx.ui
  const out: Kids = []
  groups.forEach((g, i) => {
    const text = t(name, { count: g.count, space: g.space })
    if (text === '') return
    const link = httpsOnly(g.link)
    out.push(
      <Box key={`${prefix}-${i}`} gap={space(2)} flexWrap="wrap">
        {dim(ctx, text)}
        {link && t('openLink') !== '' ? <Link href={link} label={t('openLink')} /> : null}
      </Box>,
    )
  })
  return out
}

// Screen S-25: one row for each entry of what waits across the intents, the session's own first, and
// the lines apart under the rows.
export function waitingCard(ctx: Ctx, m: FactoryPanelModel, width?: number) {
  const { Text } = ctx.ui
  const list = m.list
  const open = ctx.choices.folds['waiting'] === true
  const shown = open ? list.entries : list.entries.slice(0, LIMIT)
  const rows: Kids = [heading(ctx, t('waitingIntents'))]
  if (list.entries.length === 0 && t('waitingNone') !== '') rows.push(<Text key="none">{t('waitingNone')}</Text>)
  shown.forEach((e, i) => rows.push(row(ctx, e, i)))
  if (list.entries.length > LIMIT) {
    const label = open ? t('showFewer') : t('showMore', { count: list.entries.length - LIMIT })
    rows.push(button(ctx, 'fold:waiting', label, noop))
  }
  rows.push(...lines(ctx, list.proposals, 'waitingRules', 'rules'))
  rows.push(...lines(ctx, list.spaceChanges, 'waitingSpaceChange', 'change'))
  const tone: ToneName | null = list.entries.length > 0 ? 'warn' : null
  return card(ctx, tone, 'waitingIntents', rows, width)
}
