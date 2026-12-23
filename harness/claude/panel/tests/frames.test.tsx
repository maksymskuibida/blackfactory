import { expect, test } from 'claude-code/testing'

import { frameStates } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { captures } from '../frames/captures'
import { en } from '../src/strings/en'
import { tokens } from '../src/tokens'
import { PANE, engine, paneProps } from './support'

// The frames run (D-70): mounts the built panel on reads and prints each state as text at the widths
// 40, 64 and 120: each tab, every visible label with its strings key, every tag and every row of what
// waits. `frames/run.sh` fills `frames/captures.ts` with reads captured from the built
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
    // The fixtures answer the progress line and what waits from the status.
    const progress = (c.progress as { line?: string } | null)?.line ?? ''
    const waiting = (c.waiting as { waiting?: string[] } | null)?.waiting ?? []
    out[name] = {
      status: { ...(c.status as Record<string, unknown>), progress, waiting },
      ledger: (c.ledger ?? {}) as Record<string, unknown>,
      cleanup: (c.cleanup ?? {}) as Record<string, unknown>,
    }
  }
  return out
}

type Row = { index: number; texts: string[] }
type Frame = { texts: string[]; buttons: string[]; rows: Row[]; band: string }

// The texts under one element, in the order they are drawn.
function walk(node: any, texts: string[]) {
  if (node === null || typeof node !== 'object') return
  if (node.type === 'Text') {
    const s = (node.children ?? []).filter((c: unknown) => typeof c === 'string').join('').trim()
    if (s !== '') texts.push(s)
    return
  }
  for (const c of node.children ?? []) walk(c, texts)
}

const BAND = { plugin: 'factory-panel', component: 'AbovePrompt', requestId: 'band' } as const
const TABS = ['overview', 'ledger', 'cleanup'] as const

async function frame($: any, columns: number, tab: (typeof TABS)[number]): Promise<Frame> {
  const ui = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(columns) })
  // With no intent chosen there are no tabs.
  if (await ui.find({ key: `tab:${tab}` })) await ui.press({ key: `tab:${tab}` })
  const texts: string[] = (await ui.findAll({ type: 'Text' })).map((x: { text?: string }) => (x.text ?? '').trim()).filter((x: string) => x !== '')
  const buttons: string[] = (await ui.findAll({ type: 'Button' }))
    .map((b: any) => String(b.props.label ?? ''))
    .filter((x: string) => x !== '')
  // What waits, row by row: each row is one box with its own key.
  const rows: Row[] = []
  for (let i = 0; ; i++) {
    const box = await ui.find({ key: `wait-row-${i}` })
    if (!box) break
    const rt: string[] = []
    walk(box, rt)
    rows.push({ index: i + 1, texts: rt })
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
  return { texts, buttons, rows, band }
}

function print(state: string, columns: number, tab: string, f: Frame) {
  const lines = [`== frame ${state} width ${columns} tab ${tab}`]
  lines.push(columns < 48 ? 'layout narrow: one column, the header stacked' : 'layout wide: the header in one row')
  for (const t of f.texts) lines.push(`text [${keyOf(t)}] ${t}`)
  for (const b of f.buttons) lines.push(`button [${keyOf(b)}] ${b}`)
  lines.push(`card rows ${f.rows.length}`)
  for (const r of f.rows) lines.push(`row ${r.index}: ${r.texts.map(t => `[${keyOf(t)}] ${t}`).join(' | ')}`)
  lines.push(`band [${keyOf(f.band)}] ${f.band}`)
  console.log(lines.join('\n'))
}

// What each built-in state must show on its three tabs; a captured state is only printed.
const EXPECT: Record<string, Partial<Record<(typeof TABS)[number], string[]>>> = {
  'gate-waits': { overview: [en.waitsOnYou, en.gateWaits], ledger: [en.ledgerEmpty], cleanup: ['C-1'] },
  quiet: { overview: [en.nothingWaits, en.nothingLeft, en.gateApproved], cleanup: [en.cleanupEmpty] },
  full: { overview: ['L-1: Pick a name.', en.gateNoLink], ledger: ['Where the work stands'], cleanup: [en.cleanupNobodys, '/work/forgotten'] },
  finished: { overview: ['finished'] },
  'no-intent': { overview: [en.contextNoIntent] },
}

for (const [state, scenario] of Object.entries(statesOfRun())) {
  test(`frame ${state}`, { options: { panel: 'command' } }, async ($, on) => {
    engine(on, scenario)
    await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
    for (const columns of WIDTHS) {
      for (const tab of TABS) {
        const f = await frame($, columns, tab)
        print(state, columns, tab, f)
        expect(f.texts.length).toBeGreaterThan(0)
        expect(f.band).not.toBe('')
        if (Object.keys(captures).length > 0) continue
        for (const word of EXPECT[state]?.[tab] ?? []) expect(f.texts).toContain(word)
        const own = (scenario.status.waiting as string[] | undefined) ?? []
        // One printed row for each thing that waits, on the overview.
        if (tab === 'overview') expect(f.rows.length).toBe(own.length)
        if (state === 'quiet') expect(f.band).toContain(en.nothingWaits)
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

test('a sentence of the engine is printed as the text it is', async ($, on) => {
  const s = frameStates()['quiet']!
  s.status = { ...s.status, waiting: ['<b>bold</b> **x** [a](b)'] }
  engine(on, s)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const f = await frame($, 64, 'overview')
  expect(f.texts).toContain('<b>bold</b> **x** [a](b)')
})
