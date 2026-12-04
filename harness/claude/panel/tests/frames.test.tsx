import { expect, test } from 'claude-code/testing'

import { frameStates } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { captures } from '../frames/captures'
import { en } from '../src/strings/en'
import { tokens } from '../src/tokens'
import { PANE, engine, paneProps } from './support'

// The frames run (D-70): mounts the built panel on reads and prints each state as text at the widths
// 40, 64 and 120: every visible label with its strings key, every tag, every row of the card and the
// target of every link. `frames/run.sh` fills `frames/captures.ts` with reads captured from the built
// engine; with none, the states come from the fixtures.

const WIDTHS = [40, 64, 120] as const

type Matcher = { key: string; re: RegExp }

const MATCHERS: Matcher[] = Object.entries(en)
  // A text that is only places to fill ({kind}) names no label.
  .filter(([, v]) => v.replace(/\{\w+\}/g, '').replace(/[^A-Za-z]/g, '').length >= 2)
  .map(([key, v]) => ({
    key,
    re: new RegExp(`^${v.replace(/[.*+?^$()|[\]\\]/g, '\\$&').replace(/\{\w+\}/g, '.+?')}$`),
  }))
  .sort((a, b) => b.re.source.length - a.re.source.length)

// The strings key of a visible text: `key` for a label that is the key's text, `key?` for a text that
// only fits a key's template (it may be the engine's own words), `-` for the engine's own data.
export function keyOf(text: string): string {
  const exact = Object.entries(en).find(([, v]) => v === text)
  if (exact) return exact[0]
  const loose = MATCHERS.find(m => m.re.test(text))
  return loose ? `${loose.key}?` : '-'
}

function statesOfRun(): Record<string, Scenario> {
  const names = Object.keys(captures)
  if (names.length === 0) return frameStates()
  const out: Record<string, Scenario> = {}
  for (const name of names) {
    const c = captures[name]!
    const progress = (c.progress as { line?: string } | null)?.line ?? ''
    const records = (c.records as { items?: Record<string, unknown>[] } | null)?.items ?? []
    out[name] = {
      status: c.status as Record<string, unknown>,
      progress,
      records,
      index: (c.index ?? {}) as Record<string, unknown>,
      waiting: c.waiting as Record<string, unknown>,
    }
  }
  return out
}

type Row = { index: number; texts: string[]; links: string[] }
type Frame = { texts: string[]; links: string[]; buttons: string[]; rows: Row[]; band: string }

// The texts and link targets under one element, in the order they are drawn.
function walk(node: any, texts: string[], links: string[]) {
  if (node === null || typeof node !== 'object') return
  if (node.type === 'Link') links.push(String(node.props?.href))
  if (node.type === 'Text') {
    const s = (node.children ?? []).filter((c: unknown) => typeof c === 'string').join('').trim()
    if (s !== '') texts.push(s)
    return
  }
  for (const c of node.children ?? []) walk(c, texts, links)
}

const BAND = { plugin: 'factory-panel', component: 'AbovePrompt', requestId: 'band' } as const

async function frame($: any, columns: number): Promise<Frame> {
  const ui = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(columns) })
  const texts: string[] = (await ui.findAll({ type: 'Text' })).map((x: { text?: string }) => (x.text ?? '').trim()).filter((x: string) => x !== '')
  const links: string[] = (await ui.findAll({ type: 'Link' })).map((l: any) => String(l.props.href))
  const buttons: string[] = (await ui.findAll({ type: 'Button' }))
    .map((b: any) => String(b.props.label ?? ''))
    .filter((x: string) => x !== '')
  // The card of what waits, row by row: each row of the card is one box with its own key.
  const rows: Row[] = []
  for (let i = 0; ; i++) {
    const box = await ui.find({ key: `wait-row-${i}` })
    if (!box) break
    const rt: string[] = []
    const rl: string[] = []
    walk(box, rt, rl)
    rows.push({ index: i + 1, texts: rt, links: rl })
  }
  await ui.unmount()
  // The one-row band above the prompt, at the same width.
  const bandUi = await $.ui.mount({
    ...BAND,
    surface: 'desktop',
    props: { hasSurvey: false, isCollapsed: false, isWorking: false, maxRows: 6, bodyColumns: columns, scroll: { offset: 0, bodyRows: 6 }, view: {} },
  })
  const band: string = ((await bandUi.find({ key: 'open-panel' }))?.text ?? '').trim()
  await bandUi.unmount()
  return { texts, links, buttons, rows, band }
}

function print(state: string, columns: number, f: Frame) {
  const lines = [`== frame ${state} width ${columns}`]
  lines.push(
    columns < 48
      ? 'layout narrow: one column, the names wrapped, each row of the card on two lines'
      : 'layout wide: the tag and the names on one line, the sentence and the link under them',
  )
  for (const t of f.texts) lines.push(`text [${keyOf(t)}] ${t}`)
  for (const b of f.buttons) lines.push(`button [${keyOf(b)}] ${b}`)
  for (const l of f.links) lines.push(`link -> ${l}`)
  lines.push(`card rows ${f.rows.length}`)
  for (const r of f.rows) {
    const parts = r.texts.map(t => `[${keyOf(t)}] ${t}`).join(' | ')
    lines.push(`row ${r.index}: ${parts} | link -> ${r.links.length > 0 ? r.links.join(', ') : 'none'}`)
  }
  lines.push(`band [${keyOf(f.band)}] ${f.band}`)
  console.log(lines.join('\n'))
}

// What each built-in state must show; a captured state is only printed.
const EXPECT: Record<string, (t: string[], links: string[], buttons: string[]) => void> = {
  empty: t => {
    expect(t).toContain(en.waitingNone)
    expect(t).toContain(en.contextSpace)
    expect(t).toContain(en.contextIntent)
  },
  'space-change': (t, l) => {
    expect(t).toContain(en.waitingNone)
    expect(t.some(x => x.startsWith('2 changed files of default'))).toBe(true)
    expect(l).toContain('https://example.invalid/space-default')
  },
  filled: (t, l) => {
    expect(t).toContain(en.waitingThisSession)
    expect(t).toContain('2 proposed rules wait in default')
    expect(l).toContain('https://example.invalid/rules-default')
  },
  'three-intents': (t, l) => {
    expect(t).toContain(en.waitGate)
    expect(t).toContain(en.waitWorkerQuestion)
    expect(t).toContain(en.waitParked)
    expect(t).not.toContain(en.waitingNone)
    expect(t.indexOf('default / first')).toBeLessThan(t.indexOf('default / second'))
    expect(l).toContain('https://example.invalid/gate-ui-r1')
    expect(l).toContain('https://example.invalid/questions-U-3')
  },
  'amendment-waits': t => {
    expect(t).toContain(en.waitAmendment)
    expect(t).not.toContain(en.waitingNone)
  },
  hold: t => {
    expect(t.filter(x => x === en.waitBudgetCap)).toHaveLength(3)
    expect(t).not.toContain(en.waitingNone)
  },
  'unknown-kind': t => {
    expect(t).toContain('Do the new thing')
    expect(t).not.toContain(en.waitingNone)
    // No tag is made of the unknown kind's name, and none of another kind stands in its place.
    expect(t.some(x => x.toLowerCase().includes('brand'))).toBe(false)
    expect(t.filter(x => x === en.waitGate)).toHaveLength(1)
  },
  'merge-gate': t => {
    expect(t).toContain(en.waitGate)
    expect(t).toContain(en.waitGateMerge)
  },
  'no-intent': t => {
    expect(t).toContain(en.contextNoIntent)
    expect(t).toContain(en.waitWorkerQuestion)
  },
  'many-rows': (t, _l, b) => {
    expect(t).toContain('Decide gate 4')
    expect(t).not.toContain('Decide gate 5')
    expect(b).toContain('Show 2 more')
  },
  'session-last-in-engine-order': t => {
    expect(t.indexOf('default / first')).toBeLessThan(t.indexOf('default / aaa'))
  },
}

for (const [state, scenario] of Object.entries(statesOfRun())) {
  test(`frame ${state}`, { options: { panel: 'command' } }, async ($, on) => {
    engine(on, scenario)
    await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
    for (const columns of WIDTHS) {
      const f = await frame($, columns)
      print(state, columns, f)
      expect(f.texts.length).toBeGreaterThan(0)
      expect(f.band).not.toBe('')
      if (Object.keys(captures).length === 0) {
        EXPECT[state]?.(f.texts, f.links, f.buttons)
        const own = (scenario.waiting as { entries?: unknown[] } | undefined)?.entries ?? []
        // One printed row for each row of the card, and the band says nothing waits for an empty list only.
        expect(f.rows.length).toBe(Math.min(own.length, 5))
        if (own.length === 0) {
          expect(f.band).toContain(en.nothingWaits)
          // The Now card and the card of what waits agree: no open gate beside the empty line.
          expect(f.texts).not.toContain(en.waitsOnYou)
        }
        if (state === 'hold') expect(f.band).not.toContain(en.nothingWaits)
        if (state === 'three-intents') expect(f.rows[0]!.links).toEqual(['https://example.invalid/gate-ui-r1'])
      }
    }
  })
}

// The contrast of each tone the panel uses, computed from the tokens file, printed with the frames.
function luminance(hex: string): number {
  const n = parseInt(hex.replace('#', ''), 16)
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map(v => {
    const c = v / 255
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4)
  })
  return 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!
}

export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return (hi! + 0.05) / (lo! + 0.05)
}

test('frames print the contrast of each tone from the tokens file', () => {
  const lines = ['== contrast of the tones']
  for (const [name, t] of Object.entries(tokens.tones)) {
    for (const theme of ['light', 'dark'] as const) {
      const c = t[theme]
      const ratio = contrast(c.fg, c.bg)
      expect(Number.isFinite(ratio)).toBe(true)
      lines.push(`tone ${name} ${theme} ${c.fg} on ${c.bg} ${ratio.toFixed(2)}`)
    }
  }
  console.log(lines.join('\n'))
  expect(contrast('#000000', '#FFFFFF')).toBeGreaterThan(20)
})

test('a value from a record is printed as the text it is', async ($, on) => {
  const s = frameStates()['empty']!
  s.waiting = {
    ...s.waiting,
    entries: [
      {
        space: 'default',
        intent: 'first',
        kind: 'gate',
        variant: '',
        sentence: '<b>bold</b> **x** [a](b)',
        link: '',
        fields: {},
      },
    ],
  }
  engine(on, s)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const f = await frame($, 64)
  expect(f.texts).toContain('<b>bold</b> **x** [a](b)')
})
