import type { FactoryPanelJob, FactoryPanelModel, FactoryPanelNote } from '../../types'
import { ink, size, space } from '../theme'
import { toneOf } from '../tones'
import { t } from '../strings'
import type { ToneName } from '../tokens'
import type { Ctx, Kids } from './context'
import { ago, capped, card, dim, folded, heading, leftLine, partLine, progress, restOf, rows, tag, textOf } from './parts'
import type { Row } from './parts'
import { sectionsOf, withoutWaits } from './ledger'
import { isHeadLive, oldLine } from './old'

// The head lines that the panel draws in a place of their own. Every other one stands below them as it was written.
const DRAWN = ['now', 'next', 'state', 'tone', 'progress']

function headOf(note: FactoryPanelNote | null, key: string): string {
  return textOf(note?.head ?? [], key)
}

function old(ctx: Ctx, line: string) {
  const { Text } = ctx.ui
  return line === '' ? null : (
    <Text key="old" bold color={ink.warn} size={size.small}>
      {line}
    </Text>
  )
}

// What a session says it does now: the head of its ledger or its state file.
function nowCard(ctx: Ctx, name: string, key: string, note: FactoryPanelNote, isHere: boolean, more: Kids = []) {
  const { Box, Text } = ctx.ui
  const [now, next, state] = [headOf(note, 'now'), headOf(note, 'next'), headOf(note, 'state')]
  const why = oldLine(ctx, note)
  const isOld = why !== '' && isHeadLive(note)
  const rest = restOf(note.head, isHere ? DRAWN : DRAWN.filter(k => k !== 'next'))
  return card(ctx, isHere ? 'info' : null, key, [
    heading(ctx, name),
    now === '' ? null : (
      <Text key="now" bold size={size.heading} color={isOld ? ink.muted : undefined}>
        {now}
      </Text>
    ),
    next === '' || !isHere ? null : <Text key="next">{t('next', { text: next })}</Text>,
    <Box key="small" gap={space(2)} flexWrap="wrap" alignItems="center">
      {state === '' ? null : tag(ctx, isOld ? 'neutral' : toneOf(state, headOf(note, 'tone')), state)}
      {progress(ctx, headOf(note, 'progress'))}
      {note.written > 0 && why === '' ? dim(ctx, t('written', { ago: ago(ctx, note.written) })) : null}
    </Box>,
    ...rest.map(([k, text], i) => <Text key={`head-${i}`} color={ink.muted}>{partLine(k, text)}</Text>),
    note.fault === '' ? null : <Text key="fault">{t('stateFault', { why: note.fault })}</Text>,
    old(ctx, why),
    ...more,
  ])
}

// A state may have a title other than the job's.
function hasOwnTitle(job: FactoryPanelJob, note: FactoryPanelNote): boolean {
  return note.title !== '' && note.title !== job.title && note.title !== job.name
}

// The sections of a job's state. What it asks stands on top while the work runs. From the hand-back on nothing of it is on
// top any more, so it stays here, and what it says of running work is no news.
function itemsOf(ctx: Ctx, m: FactoryPanelModel, job: FactoryPanelJob, note: FactoryPanelNote): Kids {
  const { Text } = ctx.ui
  const isOver = job.handback !== null
  const isOld = isOver || oldLine(ctx, note) !== ''
  const title = hasOwnTitle(job, note) ? <Text key="title" bold>{note.title}</Text> : null
  const from = `state:${job.name}`
  const sections = isOver ? note.sections : withoutWaits(note.sections)
  return [title, ...sectionsOf(ctx, m, sections, from, (_, i) => `section:${from}:${i}`, isOld, name => [name === '' ? null : <Text bold>{name}</Text>]).flat()]
}

// On top: what this session does now. Then the whole work, when this session works on a part of it or nobody can tell.
export function hereCards(ctx: Ctx, m: FactoryPanelModel): Kids {
  const job = m.jobs.find(j => j.name === m.here.job)
  const out: Kids = []
  if (job?.state) out.push(nowCard(ctx, t('thisSessionJob', { job: job.title }), 'here', job.state, true, itemsOf(ctx, m, job, job.state)))
  const l = m.ledger
  if (l !== null && (l.head.length > 0 || l.written > 0)) {
    const isHere = m.here.isOwn && job === undefined
    out.push(nowCard(ctx, t(isHere ? 'thisSession' : 'wholeWork'), 'whole', l, isHere))
  }
  return out
}

// The state of a job in one word, and its tone.
export function wordOf(job: FactoryPanelJob): { word: string; tone: ToneName } {
  const back = job.handback
  if (back !== null) {
    const waits = back.waits || job.waits
    if (waits !== '') return { word: t('waitsFor', { what: waits }), tone: 'warn' }
    return back.state === '' ? { word: t('handedBack'), tone: 'ok' } : { word: back.state, tone: toneOf(back.state) }
  }
  const note = job.state
  if (note === null) return { word: t('stateNone'), tone: 'neutral' }
  const state = headOf(note, 'state')
  if (state !== '') return { word: state, tone: toneOf(state, headOf(note, 'tone')) }
  return headOf(note, 'now') !== '' ? { word: t('stateRunning'), tone: 'info' } : { word: t('stateWritten'), tone: 'neutral' }
}

function jobRow(ctx: Ctx, m: FactoryPanelModel, job: FactoryPanelJob): Row {
  const { Box, Text } = ctx.ui
  const note = job.state
  // From the hand-back on the work is over, and it says how.
  const live = job.handback === null ? note : null
  const why = live === null ? '' : oldLine(ctx, live)
  const isOld = live !== null && why !== '' && isHeadLive(live)
  const now = headOf(live, 'now')
  const when =
    job.handback !== null
      ? job.handback.at > 0 ? t('handedBackAt', { ago: ago(ctx, job.handback.at) }) : ''
      : live !== null
        ? live.written > 0 && why === '' ? t('written', { ago: ago(ctx, live.written) }) : ''
        : job.read > 0 ? t('jobRead', { ago: ago(ctx, job.read) }) : t('jobNotRead')
  const facts = [job.who === '' ? '' : t('jobFor', { who: job.who }), job.branch === '' ? '' : t('jobBranch', { branch: job.branch })].filter(x => x !== '')
  const head = restOf(note?.head ?? [], live === null ? [] : DRAWN.filter(k => k !== 'next'))
  const fault = note === null || note.fault === '' ? '' : t('stateFault', { why: note.fault })
  const hasMore = facts.length + head.length > 0 || (note !== null && (note.sections.length > 0 || hasOwnTitle(job, note)))
  const fold = `job:${job.name}`
  const inside = () => [
    ...facts.map((line, i) => <Text key={`fact-${i}`} color={ink.muted}>{line}</Text>),
    ...head.map(([k, text], i) => <Text key={`head-${i}`} color={ink.muted}>{partLine(k, text)}</Text>),
    ...(note === null ? [] : itemsOf(ctx, m, job, note)),
  ]
  const faultLine = fault === '' ? null : <Text key="fault">{fault}</Text>
  return {
    key: `job-${job.name}`,
    text: job.title,
    isBold: true,
    isOld,
    ...wordOf(job),
    under: [
      now === '' ? null : <Text key="now" color={isOld ? ink.muted : undefined}>{now}</Text>,
      <Box key="small" gap={space(2)} flexWrap="wrap" alignItems="center">
        {progress(ctx, headOf(live, 'progress'))}
        {dim(ctx, when)}
      </Box>,
      faultLine,
      old(ctx, why),
      hasMore ? folded(ctx, fold, t('detailsName'), [], inside) : null,
    ],
  }
}

// The other sessions of the intent, by their jobs. What is closed waits behind a fold.
export function sessionsCard(ctx: Ctx, m: FactoryPanelModel) {
  const others = m.jobs.filter(j => j.name !== m.here.job || j.state === null)
  const strays: FactoryPanelJob[] = m.strays.map(s => ({
    name: s.name,
    title: s.state.title || s.name,
    isOpen: true,
    who: '',
    branch: '',
    waits: '',
    read: 0,
    handback: null,
    state: { ...s.state, head: [...s.state.head, [t('stateNoJob'), s.name]] },
  }))
  // Those that say something come first.
  const isSilent = (j: FactoryPanelJob) => j.handback === null && j.state === null
  const all = others.filter(j => j.isOpen)
  const open = [...all.filter(j => !isSilent(j)), ...strays, ...all.filter(isSilent)]
  const closed = others.filter(j => !j.isOpen)
  if (open.length + closed.length === 0) return null
  const list = (jobs: FactoryPanelJob[]): Kids => {
    const { shown, left } = capped(ctx, jobs)
    return [...rows(ctx, shown.map(j => jobRow(ctx, m, j))), leftLine(ctx, left)]
  }
  return card(ctx, null, 'sessions', [
    heading(ctx, t('sessions')),
    ...list(open),
    closed.length === 0 ? null : folded(ctx, 'closed-jobs', t('jobsClosed', { count: closed.length }), [], () => list(closed)),
  ])
}
