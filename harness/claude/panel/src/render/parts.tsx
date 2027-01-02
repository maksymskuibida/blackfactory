import type { ToneName } from '../tokens'
import type { FactoryPanelItem, FactoryPanelModel } from '../../types'
import { told } from '../names'
import { ink, size, space, tone } from '../theme'
import { isTold, linkOf, shareOf, toneOf } from '../tones'
import { t } from '../strings'
import { noop } from './context'
import type { Ctx, Kids } from './context'

// A tag keeps the tokens' tone and always says its word: the tone never carries meaning alone.
export function tag(ctx: Ctx, name: ToneName, word: string, key?: string) {
  if (word === '') return null
  const { Text } = ctx.ui
  const c = tone(name)
  return (
    <Text key={key} color={c.fg} backgroundColor={c.bg} bold>
      {' '}
      {word}{' '}
    </Text>
  )
}

export function heading(ctx: Ctx, text: string) {
  if (text === '') return null
  const { Text } = ctx.ui
  return (
    <Text bold size={size.body}>
      {text}
    </Text>
  )
}

export function dim(ctx: Ctx, text: string) {
  if (text === '') return null
  const { Text } = ctx.ui
  return (
    <Text color={ink.muted} size={size.small}>
      {text}
    </Text>
  )
}

// The first of a list, as many as there is room for, and how many are left.
export function capped<T>(ctx: Ctx, all: T[]): { shown: T[]; left: number } {
  const shown = ctx.most === undefined ? all : all.slice(0, ctx.most)
  return { shown, left: all.length - shown.length }
}

export function leftLine(ctx: Ctx, count: number) {
  return count === 0 ? null : dim(ctx, t('andMore', { count }))
}

// A card: spaced content in a rounded frame whose colour says the tone, beside its words.
export function card(ctx: Ctx, name: ToneName | null, key: string, children: Kids, width?: number) {
  const { Box } = ctx.ui
  const border = name === 'warn' ? ink.warn : name === 'ok' ? ink.good : name === 'crit' ? ink.bad : name === 'info' ? ink.accent : ink.muted
  return (
    <Box
      key={key}
      flexDirection="column"
      borderStyle="round"
      borderColor={border}
      padding={space(2)}
      gap={space(2)}
      width={width}
    >
      {children}
    </Box>
  )
}

export function button(
  ctx: Ctx,
  key: string,
  label: string,
  onPress: () => void,
  options?: { primary?: boolean; hotkey?: string; plain?: boolean },
) {
  if (label === '') return null
  const { Button } = ctx.ui
  return (
    <Button
      key={key}
      label={label}
      onPress={onPress}
      hotkey={options?.hotkey}
      variant={options?.primary ? 'primary' : 'secondary'}
      plain={options?.plain ? true : undefined}
    />
  )
}

// How long ago the panel read, in the panel's own words; empty before the first read.
export function stamp(ctx: Ctx): string {
  const at = ctx.data.readAt
  if (at <= 0) return t('stampNever')
  const seconds = Math.max(0, Math.round((ctx.now - at) / 1000))
  return seconds < 2 ? t('stampNow') : t('stamp', { seconds })
}

// How long ago something was, in the panel's own words.
export function ago(ctx: Ctx, at: number): string {
  const minutes = Math.floor(Math.max(0, ctx.now - at) / 60_000)
  if (minutes < 1) return t('agoNow')
  if (minutes < 60) return t('agoMinutes', { n: minutes })
  const hours = Math.floor(minutes / 60)
  return hours < 48 ? t('agoHours', { n: hours }) : t('agoDays', { n: Math.floor(hours / 24) })
}

// A part that closes: one button with its name, and what is inside while it is open.
export function folded(ctx: Ctx, key: string, name: string, more: Kids, inside: () => Kids) {
  const { Box } = ctx.ui
  const isOpen = ctx.choices.folds[key] === true
  return (
    <Box key={`folded-${key}`} flexDirection="column" gap={space(2)}>
      <Box gap={space(2)} flexWrap="wrap" alignItems="center">
        {button(ctx, `fold:${key}`, t(isOpen ? 'foldOpen' : 'foldClosed', { name }), noop, { plain: true })}
        {more}
      </Box>
      {isOpen ? inside() : null}
    </Box>
  )
}

// One line of a card: a sentence with its state, and what stands below it.
export type Row = { key: string; text: string; isBold?: boolean; isOld?: boolean; word: string; tone: ToneName; under: Kids }

// The frame and the padding of a card, and the blanks around the word of a tag with the gap before it.
const FRAME = 6
const AROUND_TAG = 3

// In one column a state goes below its sentence when the two do not fit on one line, and then it does so in every row of
// the card. What fits is an estimate: one letter counts as one column.
export function goesBelow(ctx: Ctx, all: Row[]): boolean {
  const fits = (r: Row) => r.word === '' || [...r.text].length + [...r.word].length + AROUND_TAG <= ctx.cols - FRAME
  return !ctx.isColumn && !all.every(fits)
}

// The rows of one card.
export function rows(ctx: Ctx, all: Row[], isBelow = goesBelow(ctx, all)): Kids {
  const { Box, Text } = ctx.ui
  if (all.length === 0) return []
  return [<Box key="rows" flexDirection="column" gap={space(3)}>{all.map(r => (
    <Box key={r.key} flexDirection="column" gap={space(1)}>
      <Box flexDirection={isBelow ? 'column' : 'row'} justifyContent="space-between" alignItems="flex-start" gap={isBelow ? space(1) : space(2)}>
        <Box flexShrink={1}>
          <Text bold={r.isBold} color={r.isOld ? ink.muted : undefined}>
            {r.text}
          </Text>
        </Box>
        {r.word === '' ? null : <Box flexShrink={0}>{tag(ctx, r.isOld ? 'neutral' : r.tone, r.word)}</Box>}
      </Box>
      {r.under}
    </Box>
  ))}</Box>]
}

// The columns of a bar, and how high it is where a row can be drawn in part.
const BAR = 12
const THIN = 0.35

// The bar of a `progress:` that says a share, beside its words, and the words alone when it says none. It is drawn of
// boxes, because an app that does not know the element for it would show no bar.
export function progress(ctx: Ctx, text: string, key?: string) {
  if (text === '') return null
  const { Box } = ctx.ui
  const share = shareOf(text)
  if (share === null) return <Box key={key}>{dim(ctx, text)}</Box>
  const height = ctx.isTerminal ? 1 : THIN
  const full = Math.round(share * 100)
  return (
    <Box key={key} gap={space(1)} alignItems="center">
      <Box width={BAR} height={height} backgroundColor={ink.track} flexShrink={0}>
        {full === 0 ? null : <Box width={`${full}%`} height={height} backgroundColor={ink.accent} />}
      </Box>
      {dim(ctx, text)}
    </Box>
  )
}

// The name of an address to press, or the text itself when it is none.
export function link(ctx: Ctx, text: string, key?: string) {
  const { Link, Text } = ctx.ui
  const found = linkOf(text)
  return found === null ? <Text key={key}>{text}</Text> : <Link key={key} href={found.href} label={found.label} />
}

// The parts of an item that the panel draws in a place of their own. Every other one waits behind the fold.
const DRAWN = ['state', 'tone', 'progress', 'who', 'since', 'at', 'link']

type Lines = [string, string][]

// The first line of this name that says something.
function firstOf(lines: Lines, name: string): [string, string] | undefined {
  return lines.find(l => l[0] === name && l[1] !== '')
}

export function textOf(lines: Lines, name: string): string {
  return firstOf(lines, name)?.[1] ?? ''
}

export function partOf(item: FactoryPanelItem, name: string): string {
  return textOf(item.parts, name)
}

// The lines that have no place of their own, so that they are shown as they were written: another name, a second one of
// the same name, one with no text, and a tone that the panel does not know or that has no state to colour.
export function restOf(lines: Lines, drawn: readonly string[]): Lines {
  const hasState = textOf(lines, 'state') !== ''
  return lines.filter(line => {
    const [name, text] = line
    if (!drawn.includes(name) || firstOf(lines, name) !== line) return true
    return name === 'tone' && !(hasState && isTold(text))
  })
}

// A part with its name, or its words alone when it has none.
export function partLine(name: string, text: string): string {
  return name === '' ? text : t('headLine', { name: name.charAt(0).toUpperCase() + name.slice(1), text }).trimEnd()
}

// Whether a state says that something runs or is blocked. Only such a text turns old: what is done, planned or waiting
// stays true while nobody touches it.
export function isLive(state: string, told: string): boolean {
  const of = toneOf(state, told)
  return state !== '' && (of === 'info' || of === 'crit')
}

// An item of a ledger or a state file as a row. `isOld`: its text is old, so a state that says it runs is not news.
export function itemRow(ctx: Ctx, m: FactoryPanelModel, item: FactoryPanelItem, at: string, isOld: boolean): Row {
  const { Box, Text } = ctx.ui
  const fold = `item:${at}`
  const state = partOf(item, 'state')
  const details: string[] = restOf(item.parts, DRAWN).map(([name, text]) => partLine(name, text))
  if (item.id !== '') details.push(t('idAndKind', { id: item.id, kind: item.kind }))
  details.push(...told([item.sentence, ...item.parts.map(p => p[1])], item.id, m.names))
  const isOpen = ctx.choices.folds[fold] === true
  const small: Kids = []
  if (partOf(item, 'progress') !== '') small.push(progress(ctx, partOf(item, 'progress'), 'progress'))
  for (const [name, key] of [['who', null], ['since', 'since'], ['at', 'at']] as const) {
    const text = partOf(item, name)
    if (text !== '') small.push(<Box key={name}>{dim(ctx, key === null ? text : t(key, { text }))}</Box>)
  }
  if (partOf(item, 'link') !== '') small.push(link(ctx, partOf(item, 'link'), 'link'))
  if (details.length > 0) small.push(button(ctx, `fold:${fold}`, isOpen ? t('hideDetails') : t('showDetails'), noop, { plain: true }))
  const under: Kids = []
  if (small.length > 0) {
    under.push(
      <Box key="small" gap={space(2)} flexWrap="wrap" alignItems="center">
        {small}
      </Box>,
    )
  }
  if (isOpen) details.forEach((line, i) => under.push(<Text key={`detail-${i}`} color={ink.muted}>{line}</Text>))
  return { key: fold, text: item.sentence, isOld: isOld && isLive(state, partOf(item, 'tone')), word: state, tone: toneOf(state, partOf(item, 'tone')), under }
}
