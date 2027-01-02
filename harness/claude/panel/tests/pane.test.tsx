import { expect, test } from 'claude-code/testing'

import { asWorker, before, full, item, noIntent, note, quiet, research, section, several, smallFix, waitsOnGate } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { sizeOf } from '../src/render/fit'
import { PANE, engine, paneProps } from './support'

const WIDTHS = [40, 64, 120] as const
const COMMAND_ONLY = { options: { panel: 'command' } } as const

async function started($: any, on: any, scenario: Scenario | 'not-factory' | 'no-engine') {
  const env = engine(on, scenario)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  return env
}

async function texts(ui: any): Promise<string> {
  const all = await ui.findAll({ type: 'Text' })
  return all.map((x: { text?: string }) => x.text ?? '').join('\n')
}

async function mount($: any, columns = 64) {
  return $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(columns) })
}

test('first read in progress: placeholder rows and no model yet', async ($, on) => {
  engine(on, waitsOnGate())
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    expect(await ui.find({ type: 'Text', text: '▒' })).toBeDefined()
    expect(await ui.find({ key: 'refresh' })).toBeDefined()
    await ui.unmount()
  }
})

test('a folder that is not a factory says so in one line', async ($, on) => {
  await started($, on, 'not-factory')
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    const all = await ui.findAll({ type: 'Text' })
    expect(all.length).toBe(1)
    expect(await ui.find({ key: 'refresh' })).toBe(undefined)
    await ui.unmount()
  }
})

test('an engine that cannot be run is named with its option', { options: { bf: 'factory-bf' } }, async ($, on) => {
  await started($, on, 'no-engine')
  const ui = await mount($)
  const line = await ui.find({ type: 'Text', text: /factory-bf/ })
  expect(line?.text).toContain('factory-bf')
  expect(line?.text).toContain('option')
  expect(line?.text).not.toContain('ENOENT')
  await ui.unmount()
})

test('the page shows progress, what waits, what is left and the gates at every width', COMMAND_ONLY, async ($, on) => {
  const s = full()
  await started($, on, s)
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    const all = await texts(ui)
    expect(all).toContain('first')
    expect(all).toContain(String(s.status.progress))
    for (const line of ['The gate final waits for your approval.', 'Pick a name.', ...(s.status.checklist as string[])]) expect(all).toContain(line)
    expect(all).toContain('Gate final')
    expect(all).toContain('no page link yet')
    expect(all).toContain('approved')
    await ui.unmount()
  }
})

test('a final gate whose word does not count waits for nobody but Claude', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'final', page_linked: true, approved: false, outdated: 'the word leaves out N-1' }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('has to be opened again')
  expect(all).not.toContain(' waits for you ')
  await ui.unmount()
})

test('a gate whose last message was no yes is not approved and does not wait for them', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'design', page_linked: true, approved: false, turned_down: 'change' }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('not approved, your last message was no yes')
  expect(all).not.toContain(' waits for you ')
  await ui.unmount()
})

test('a gate that a later one answered does not wait for them', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'design-1', page_linked: true, approved: false, answered_later: true }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('you approved a later gate with all it asked')
  expect(all).not.toContain(' waits for you ')
  await ui.unmount()
})

test('a final gate that a sync moved has to be opened again', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'final', page_linked: true, approved: false, moved: true }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('has to be opened again')
  expect(all).not.toContain(' waits for you ')
  await ui.unmount()
})

test('a gate with a linked page waits for the human, and a quiet intent says so', COMMAND_ONLY, async ($, on) => {
  const { world } = await started($, on, waitsOnGate())
  const ui = await mount($)
  expect(await texts(ui)).toContain('waits for you')
  world.scenario = quiet()
  await ui.press({ key: 'refresh' })
  const all = await texts(ui)
  expect(all).toContain('Nothing waits for you')
  expect(all).not.toContain('Left to do')
  await ui.unmount()
})

test('what waits stands on top, once and with every detail, and the details of the rest behind a fold', COMMAND_ONLY, async ($, on) => {
  await started($, on, full())
  const ui = await mount($)
  let all = await texts(ui)
  expect(all).toContain('Where the work stands')
  expect(all.indexOf('Waits for you')).toBeLessThan(all.indexOf('Now'))
  expect(all.indexOf('Now')).toBeLessThan(all.indexOf('Later'))
  for (const word of ['Build', 'Wire the list.', 'Add a second list.']) expect(all).toContain(word)
  expect(all.split('Pick a name.').length).toBe(2)
  expect(all).not.toContain('L-1: Pick a name.')
  expect(all).toContain('Why: The page needs one.')
  expect(all).toContain('Decision D-64: Bookings are kept for a year.')
  expect(all).not.toContain('Decision D-6:')
  expect(all).not.toContain('L-3, task')
  await ui.press({ key: 'fold:item:ledger:0:1:0' })
  all = await texts(ui)
  expect(all).toContain('L-3, task')
  await ui.unmount()
})

test('a link of what waits can be pressed, and so can the page of a gate', COMMAND_ONLY, async ($, on) => {
  const { world } = await started($, on, several())
  const ui = await mount($)
  const links = async () => (await ui.findAll({ type: 'Link' })).map((l: any) => `${l.props.href} ${l.props.label}`)
  expect(await links()).toContain('https://example.org/questions answer on the page')
  expect(await links()).toContain('https://example.org/pulls/12 the change')
  world.scenario = waitsOnGate()
  await ui.press({ key: 'refresh' })
  expect(await links()).toEqual(['https://example.org/design the page of the gate design'])
  await ui.unmount()
})

test('a section that held only what waits is not drawn, and one that is folded still shows its trouble', COMMAND_ONLY, async ($, on) => {
  await started($, on, several())
  const ui = await mount($)
  let all = await texts(ui)
  expect(all).not.toContain('For you')
  expect(all).toContain('done, 2 rows skipped')
  expect(all).not.toContain('The data model for rooms and seats.')
  await ui.press({ key: 'fold:section:Done:1' })
  all = await texts(ui)
  expect(all).toContain('The data model for rooms and seats.')
  await ui.unmount()
})

test('the main session sees what it does now, then the other sessions with the state of each', COMMAND_ONLY, async ($, on) => {
  await started($, on, several())
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    const all = await texts(ui)
    const order = ['This session', 'Reading the sign-in work before it lands', 'Next: Put the seat map', 'written 6 min ago', 'Waits for you', 'Sessions', 'Reminders by mail', 'The printed day list', 'nothing written yet']
    const places = order.map(word => all.indexOf(word))
    expect(places.every(at => at >= 0)).toBe(true)
    expect([...places].sort((a, b) => a - b)).toEqual(places)
    for (const word of ['Drawing the second floor', 'running', 'waits for a reader', 'handed back 40 min ago', 'read by no session on this machine yet', 'Old: written 3 h ago, and the session worked on after it.', 'passed 25 min ago', 'failed 8 min ago']) {
      expect(all).toContain(word)
    }
    expect(all).not.toContain('The data model\n')
    expect(all).toContain('design approved, 2 things left')
    await ui.unmount()
  }
})

test('a session that works on a job sees its own state first, then the whole work, and is not among the others', COMMAND_ONLY, async ($, on) => {
  await started($, on, asWorker())
  const ui = await mount($)
  const all = await texts(ui)
  expect(all.indexOf('This session: The seat map')).toBeGreaterThan(-1)
  expect(all.indexOf('Drawing the second floor')).toBeLessThan(all.indexOf('The whole work'))
  expect(all).toContain('The lift hides two seats on a narrow screen.')
  expect(all.split('Drawing the second floor').length).toBe(2)
  await ui.unmount()
})

test('a session that nobody tied sees the whole work and not somebody else as itself', COMMAND_ONLY, async ($, on) => {
  const s = several()
  s.ledger = { ...s.ledger, session: { job: null, own: false } }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('The whole work')
  expect(all).not.toContain('This session')
  await ui.unmount()
})

test('a text that says something runs turns old after an hour, and one that is done or waits does not', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const written = (minutes: number, head: [string, string][]) => {
    s.ledger = { ...s.ledger, head, sections: [], ledger: { written: before(minutes), worked_after: false } }
  }
  const now: [string, string] = ['now', 'Running the tests']
  written(59, [now])
  await started($, on, s)
  const ui = await mount($)
  const read = async () => {
    await ui.press({ key: 'refresh' })
    return texts(ui)
  }
  expect(await read()).not.toContain('Old:')
  written(61, [now])
  expect(await read()).toContain('Old: written 1 h ago.')
  written(61, [now, ['state', 'blocked']])
  expect(await read()).toContain('Old:')
  for (const state of ['done', 'waiting for a reader', 'planned']) {
    written(61, [now, ['state', state]])
    const all = await read()
    expect(all).not.toContain('Old:')
    expect(all).toContain('written 1 h ago')
  }
  await ui.unmount()
})

test('a line with no known form, an unknown head line and a state that is no text are shown', COMMAND_ONLY, async ($, on) => {
  const s = research()
  s.ledger = {
    ...s.ledger,
    head: [['mood', 'hopeful'], ['now', 'One.'], ['now', 'Two.']],
    jobs: [{ name: 'map', title: 'The map', open: true, state: { fault: 'no text', written: null, worked_after: false } }],
    states_without_job: [{ name: 'lost', state: { ...note('', [['now', 'Lost.']]), written: null, worked_after: false } }],
  }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  for (const word of ['The hall is used on three evenings a week', 'Q-3 | Is the noise', 'Mood: hopeful', 'One.', 'Now: Two.', 'The state could not be read: no text', 'Lost.']) {
    expect(all).toContain(word)
  }
  await ui.unmount()
})

test('one line with a control character or a very long address leaves the whole page standing, and is shown', COMMAND_ONLY, async ($, on) => {
  const long = `https://example.org/${'a'.repeat(2100)}`
  const odd = { esc: '\u001b[31mred\u001b[0m', bel: 'ring\u0007', del: 'gone\u007f', c1: 'high\u009b', tab: 'a\tb\rc' }
  const s = several()
  const { world } = await started($, on, s)
  const ui = await mount($)
  const read = async () => {
    await ui.press({ key: 'refresh' })
    const all = await texts(ui)
    for (const word of ['Seat booking for the reading room', 'Waits for you', 'Checks and gates']) expect(all).toContain(word)
    return all
  }
  for (const text of Object.values(odd)) {
    // In one worker's state, in every place a text can stand in the ledger, and in what the engine says.
    const at = item('S-1', `Sentence ${text}`, [['state', text], ['tone', text], ['who', text], ['progress', text], ['link', `https://example.org/${text} ${text}`]])
    const state = { ...note(`Title ${text}`, [['now', text], ['state', text], ['mood', text]], [section(text, [at], text)]), written: before(2), worked_after: false }
    const asks = item('S-2', `Asks ${text}`, [['waits', 'you'], ['link', `${long} ${text}`]])
    const waiting = { ...asks, waits_for_you: true }
    s.ledger = { ...several().ledger, sections: [section(text, [at, waiting], text)], waiting_for_you: [waiting], jobs: [{ name: 'map', title: `Map ${text}`, for: text, open: true, state }], checks: [{ name: text, passed: true, at: before(3) }] }
    s.status = { ...several().status, progress_plain: text, checklist: [text] }
    world.scenario = s
    expect(await read()).toContain('Sentence')
  }
  s.ledger = { ...several().ledger, jobs: [{ name: 'map', title: 'The map', open: true, state: { ...note('', [['now', odd.esc]]), written: before(2), worked_after: false } }] }
  expect(await read()).toContain('\u241b[31mred\u241b[0m')
  s.ledger = { ...several().ledger, sections: [section('Work', [item('', 'Read it.', [['link', `${long} the page`]], '')])] }
  expect(await read()).toContain(`${long} the page`)
  world.failWith = `broke ${odd.esc}${odd.c1}`
  expect(await read()).toContain('broke')
  await ui.unmount()
})

test('what a session asked stays behind the fold of its job once it handed back, and is on top before that', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const asks = { ...item('', 'May the map be blue?', [['waits', 'you'], ['why', 'The client asked.']], ''), waits_for_you: true }
  const state = { ...note('', [['now', 'Drawing']], [section('Questions', [asks, item('', 'The north wall.', [['state', 'running']], '')])]), waiting_for_you: [asks], written: before(2), worked_after: false }
  const job = { name: 'map', title: 'The map', open: true, state }
  const put = (over: Record<string, unknown>) => {
    s.ledger = { ...s.ledger, jobs: [{ ...job, ...over }] }
  }
  put({})
  await started($, on, s)
  const ui = await mount($)
  await ui.press({ key: 'fold:job:map' })
  let all = await texts(ui)
  expect(all.split('May the map be blue?').length).toBe(2)
  expect(all.indexOf('May the map be blue?')).toBeLessThan(all.indexOf('Sessions'))
  for (const open of [true, false]) {
    put({ open, handback: { state: 'done', at: before(1), waits: null } })
    await ui.press({ key: 'refresh' })
    if (!open) await ui.press({ key: 'fold:closed-jobs' })
    all = await texts(ui)
    expect(all.split('May the map be blue?').length).toBe(2)
    expect(all.indexOf('May the map be blue?')).toBeGreaterThan(all.indexOf('Sessions'))
    expect(all).toContain('Nothing waits for you')
  }
  await ui.unmount()
})

test('an item that says it runs or is blocked turns old with its text, and one that is done or waits does not', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const items = ['running', 'blocked', 'done', 'waiting for a reader'].map(state => item('', `One ${state}.`, [['state', state]], ''))
  const written = (minutes: number, worked: boolean, of = items) => {
    s.ledger = { ...s.ledger, head: [['state', 'done']], sections: [section('Work', of)], ledger: { written: before(minutes), worked_after: worked } }
  }
  written(5, false)
  await started($, on, s)
  const ui = await mount($)
  const colours = async () => {
    await ui.press({ key: 'refresh' })
    const all = await ui.findAll({ type: 'Text' })
    return ['running', 'blocked', 'done', 'waiting for a reader'].map(w => all.filter((x: any) => x.text?.trim() === w).at(-1).props.backgroundColor)
  }
  const fresh = await colours()
  expect(new Set(fresh).size).toBe(4)
  expect(await texts(ui)).not.toContain('Old:')
  for (const [minutes, worked] of [[61, false], [5, true]] as const) {
    written(minutes, worked)
    const old = await colours()
    expect(old[0]).toBe(old[1])
    expect(fresh).not.toContain(old[0])
    expect(old.slice(2)).toEqual(fresh.slice(2))
    expect(await texts(ui)).toContain('Old:')
  }
  written(61, true, items.slice(2))
  await ui.press({ key: 'refresh' })
  expect(await texts(ui)).not.toContain('Old:')
  await ui.unmount()
})

test('a word that the panel does not know, a second one and a line with no text are shown as written', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const head: [string, string][] = [['now', ''], ['now', 'First.'], ['now', 'Second.'], ['state', 'running'], ['state', 'stuck again'], ['tone', 'purple'], ['mood', '']]
  const state = { ...note('Another title', head, [section('Parts', [item('', 'One.', [['state', 'done'], ['tone', 'loud'], ['why', '']], '')], 'table'), section('Old ones', [item('', 'Hidden.', [], '')], 'folded')]), written: before(2), worked_after: false }
  s.ledger = { ...s.ledger, head, sections: [section('Work', [item('', 'Two.')], 'grid')], jobs: [{ name: 'map', title: 'The map', open: true, state }] }
  await started($, on, s)
  const ui = await mount($)
  let all = await texts(ui)
  for (const word of ['First.', 'Now: Second.', 'State: stuck again', 'Tone: purple', 'Mood:', 'Draw: grid']) expect(all).toContain(word)
  await ui.press({ key: 'fold:job:map' })
  await ui.press({ key: 'fold:item:state:map:0:0:0' })
  all = await texts(ui)
  for (const word of ['Now: Second.', 'State: stuck again', 'Tone: purple', 'Mood:', 'Now:\n']) expect(all.split(word).length).toBeGreaterThan(2)
  for (const word of ['Another title', 'Draw: table', 'Tone: loud', 'Why:']) expect(all).toContain(word)
  expect(all).not.toContain('Hidden.')
  await ui.press({ key: 'fold:section:state:map:1' })
  expect(await texts(ui)).toContain('Hidden.')
  await ui.unmount()
})

// So many items, of which those at the given places say another state.
function many(count: number, name: string, over: Record<number, [string, string][]> = {}) {
  return Array.from({ length: count }, (_, i) => item('', `${name} ${i + 1}.`, over[i + 1] ?? [['state', 'done']], ''))
}

test('a long section draws its first 30 items and each press opens the next ones, and trouble is always drawn', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const trouble = { 65: [['state', 'blocked']], 66: [['state', 'failed'], ['tone', 'plain']], 67: [['state', 'held'], ['tone', 'bad']] } as Record<number, [string, string][]>
  const grouped = { name: 'Work', groups: [{ name: 'First', items: many(20, 'One') }, { name: 'Second', items: many(50, 'Two', { 45: [['state', 'blocked']] }) }, { name: 'Third', items: many(5, 'Three') }] }
  s.ledger = { ...s.ledger, sections: [section('Long', many(70, 'Step', trouble)), grouped, section('Short', many(30, 'Small'))] }
  await started($, on, s)
  const ui = await mount($)
  const count = async (name: string) => ((await texts(ui)).match(new RegExp(`^${name} \\d+\\.$`, 'gm')) ?? []).length
  expect([await count('Step'), await count('One'), await count('Two'), await count('Three'), await count('Small')]).toEqual([33, 20, 11, 0, 30])
  let all = await texts(ui)
  for (const word of ['Step 30.', 'Step 65.', 'Step 66.', 'Step 67.', 'Two 45.', 'Second']) expect(all).toContain(word)
  expect(all).not.toContain('Third')
  expect((await ui.find({ key: 'fold:more:ledger:0:1' })).props.label).toBe('and 37 more')
  expect((await ui.find({ key: 'fold:more:ledger:1:1' })).props.label).toBe('and 44 more')
  expect(await ui.find({ key: 'fold:more:ledger:2:1' })).toBe(undefined)
  await ui.press({ key: 'fold:more:ledger:0:1' })
  expect([await count('Step'), await count('Two')]).toEqual([63, 11])
  expect((await ui.find({ key: 'fold:more:ledger:0:2' })).props.label).toBe('and 7 more')
  await ui.press({ key: 'fold:more:ledger:0:2' })
  expect(await count('Step')).toBe(70)
  expect(await ui.find({ key: 'fold:more:ledger:0:3' })).toBe(undefined)
  await ui.unmount()
})

test('past 300 items of one file the rest is read there, trouble is still drawn, and the page stands', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const asks = { ...item('', 'May the map be blue?', [['waits', 'you']], ''), waits_for_you: true }
  const items = [...many(4000, 'Step', { 3500: [['state', 'failed']] }), asks]
  const state = { ...note('', [['now', 'Drawing']], [section('Parts', many(400, 'Part'))]), written: before(2), worked_after: false }
  s.ledger = { ...s.ledger, sections: [section('Long', items), section('Closed', many(50, 'Shut'), 'folded'), section('Next', many(40, 'Later'))], waiting_for_you: [asks], jobs: [{ name: 'map', title: 'The map', open: true, state }] }
  await started($, on, s)
  const ui = await mount($)
  const count = async (name: string) => ((await texts(ui)).match(new RegExp(`^${name} \\d+\\.$`, 'gm')) ?? []).length
  for (let n = 1; n <= 8; n += 1) await ui.press({ key: `fold:more:ledger:0:${n}` })
  expect([await count('Step'), await count('Later')]).toEqual([271, 30])
  let all = await texts(ui)
  for (const word of ['Step 3500.', 'May the map be blue?', '3729 more, in the ledger file', '10 more, in the ledger file', 'Checks and gates']) expect(all).toContain(word)
  expect(await ui.find({ key: 'fold:more:ledger:0:9' })).toBe(undefined)
  await ui.press({ key: 'fold:job:map' })
  for (let n = 1; n <= 9; n += 1) await ui.press({ key: `fold:more:state:map:0:${n}` })
  all = await texts(ui)
  expect(await count('Part')).toBe(300)
  expect(all).toContain('100 more, in the state file')
  await ui.unmount()
})

test('a state goes below its sentence only in one column, and then in every row of its card', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const card = (items: Record<string, unknown>[]) => {
    s.ledger = { ...s.ledger, sections: [section('Work', items)] }
  }
  const short = item('', 'Short.', [['state', 'done']], '')
  const long = item('', 'This one is a good deal longer.', [['state', 'waiting for the council']], '')
  card([short, long])
  await started($, on, s)
  const ways = async (ui: any): Promise<string[]> => {
    const out: string[] = []
    for (const i of [0, 1]) out.push((await ui.find({ key: `item:ledger:0:0:${i}` })).children[0].props.flexDirection)
    return out
  }
  for (const [columns, way] of [[40, 'column'], [64, 'row'], [120, 'row']] as const) {
    const ui = await mount($, columns)
    expect(await ways(ui)).toEqual([way, way])
    await ui.unmount()
  }
  card([short, short])
  const ui = await mount($, 40)
  await ui.press({ key: 'refresh' })
  expect(await ways(ui)).toEqual(['row', 'row'])
  await ui.unmount()
})

test('with no ledger file nothing of one is drawn', COMMAND_ONLY, async ($, on) => {
  await started($, on, waitsOnGate())
  const ui = await mount($, 120)
  const all = await texts(ui)
  expect(all).not.toContain('This session')
  expect(all).not.toContain('The whole work')
  expect(await ui.find({ key: 'columns' })).toBe(undefined)
  await ui.unmount()
})

test('the cleanup list opens with the sizes of its entries and the worktrees no entry names', COMMAND_ONLY, async ($, on) => {
  await started($, on, full())
  const ui = await mount($)
  expect(await texts(ui)).not.toContain('The human still reads it.')
  await ui.press({ key: 'fold:cleanup' })
  const all = await texts(ui)
  for (const word of ['C-1', '34 MB', 'left', 'done', 'stays', 'The human still reads it.', 'The path is gone', 'Added without a seal by cloud', 'Worktrees no entry names', '/work/forgotten']) {
    expect(all).toContain(word)
  }
  await ui.unmount()
})

test('an empty cleanup list takes no room', COMMAND_ONLY, async ($, on) => {
  await started($, on, quiet())
  const ui = await mount($)
  expect(await ui.find({ key: 'fold:cleanup' })).toBe(undefined)
  await ui.unmount()
})

test('with no intent chosen the pane says so, names the open ones and shows no error', COMMAND_ONLY, async ($, on) => {
  await started($, on, noIntent())
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('No intent chosen')
  expect(all).not.toContain('The last read failed')
  expect(all).toContain('first')
  expect(all).toContain('~ design')
  await ui.unmount()
})

test('a failed read shows a red line with the engine message and keeps the last view', async ($, on) => {
  const { world } = await started($, on, full())
  world.failWith = 'the engine broke'
  await $.turn.complete({ text: 'done' } as never)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('The last read failed: the engine broke')
  expect(all).toContain('first')
  await ui.unmount()
})

test('the page is drawn whole on every surface that asks for it', async ($, on) => {
  const { world } = engine(on, several())
  for (const surface of ['terminal', 'desktop', 'vscode', 'mobile'] as const) {
    for (const scenario of [several(), asWorker(), smallFix(), research(), full()]) {
      world.scenario = scenario
      await $.session.start({ cwd: '/', surface, isInteractive: true })
      for (const columns of [30, 40, 120, 160]) {
        const ui = await $.ui.mount({ ...PANE, surface, props: paneProps(columns) })
        expect(await ui.find({ key: 'refresh' })).toBeDefined()
        expect(await ui.find({ type: 'Text', text: 'engine' })).toBe(undefined)
        expect(await texts(ui)).toMatch(/(W|Nothing w)aits for you/)
        await ui.unmount()
      }
    }
  }
})

test('an older engine without one command: the rest is drawn, and one line says that it is older', COMMAND_ONLY, async ($, on) => {
  const { world } = await started($, on, full())
  world.unknown = ['ledger --json']
  world.version = '0.0.9'
  const said = await $.command.run({ command: 'factory-panel', args: '' } as never)
  expect(JSON.stringify(said)).toContain('bf 0.0.9')
  const ui = await mount($)
  const all = await texts(ui)
  expect(all.split('is older than this panel').length).toBe(2)
  expect(all).toContain('Waits for you')
  expect(all).not.toContain('The last read failed')
  expect(all).toContain('This part could not be read.')
  expect(await ui.find({ key: 'fold:cleanup' })).toBeDefined()
  // The engine is updated: the line goes with the next read.
  world.unknown = []
  await ui.press({ key: 'refresh' })
  expect(await texts(ui)).not.toContain('is older than this panel')
  await ui.unmount()
})

test('an engine that passes over the word of the panel and knows no states is told as older', COMMAND_ONLY, async ($, on) => {
  const s = full()
  delete s.status.texts
  const env = engine(on, s)
  env.world.version = '0.0.9'
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('is older than this panel')
  // Its progress line, its ledger and what waits are shown all the same.
  for (const word of ['verify stale', 'Wire the list.', 'Pick a name.']) expect(all).toContain(word)
  expect(all).not.toContain('The last read failed')
  await ui.unmount()
})

test('an id in what waits and in the reason of a cleanup entry says what it stands for', COMMAND_ONLY, async ($, on) => {
  const s = full()
  s.status = { ...s.status, waiting: ['L-9: Read U-7, not wip/D-6.'] }
  await started($, on, s)
  const ui = await mount($)
  let all = await texts(ui)
  expect(all).toContain('Unit U-7: The export.')
  expect(all).not.toContain('Decision D-6:')
  await ui.press({ key: 'fold:cleanup' })
  all = await texts(ui)
  expect(all).toContain('Unit U-8: The import.')
  await ui.unmount()
})

test('a promise and an entry of the engine with one id do not get the line of each other', COMMAND_ONLY, async ($, on) => {
  const s = full()
  const { ids } = (s.ledger as { engine: { glossary: { ids: Record<string, object> } } }).engine.glossary
  ids['P-2'] = { kind: 'promise', label: 'Promise', title: 'It is fast.' }
  ids['list.P-2'] = { kind: 'policy', label: 'Policy edit', title: 'An edit of the policy file.' }
  ids['P-3'] = { kind: 'promise', label: 'Promise', title: 'It is small.' }
  s.status = { ...s.status, waiting: ['The change of the policy, P-2 is on the open list and waits for you.', 'L-9: Read P-3.'] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('The change of the policy, P-2')
  expect(all).not.toContain('It is fast.')
  expect(all).not.toContain('An edit of the policy file.')
  expect(all).toContain('Promise P-3: It is small.')
  await ui.unmount()
})

// The app draws nothing of a pane of more than 20,000 nodes, and the test kit refuses such a tree the same way. The app
// cuts texts after 100,000 characters, which the size of the drawn tree shows.
test('a very long blocked list still fits what the app draws, and says how much is left', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const blocked = (name: string) => Array.from({ length: 1000 }, (_, i) => item(`L-${i}`, `${name} ${i + 1} waits for the mail server that refuses every message.`, [['state', 'blocked'], ['who', 'reminders'], ['since', '11:20'], ['progress', '1 of 3'], ['link', 'https://example.org/pulls/12 the change']]))
  const asks = blocked('Question').map(i => ({ ...i, waits_for_you: true }))
  const spread = Array.from({ length: 3000 }, (_, i) => section(`Part ${i}`, [item('', `Alone ${i + 1}.`, [['state', 'blocked']], '')]))
  await started($, on, s)
  const ui = await mount($)
  for (const [sections, asked, first] of [[[section('Blocked', blocked('Step'))], [], 'Step 1 '], [[section('Asked', asks)], asks, 'Question 1 '], [spread, [], 'Alone 1.']] as const) {
    s.ledger = { ...s.ledger, sections, waiting_for_you: asked }
    await ui.press({ key: 'refresh' })
    const { nodes, text } = sizeOf(await ui.drawn())
    expect(nodes).toBeLessThan(20_000)
    expect(text).toBeLessThan(100_000)
    const all = await texts(ui)
    expect(all).toContain(first)
    expect(all).toMatch(first === 'Alone 1.' ? /Sections not shown: \d+\. Items in them that are blocked, failed or marked as waiting for you: \d+/ : asked.length ? /and \d+ more/ : /\d+ more, in the ledger file\. Blocked, failed or marked as waiting for you among them: \d+/)
    expect(all).toContain('Factory panel')
  }
  await ui.unmount()
})

// The app also counts the keys of boxes and the addresses of links, and cuts the foot off where they add up.
test('a long list with links, or many sections, is drawn to its foot and nothing of it is cut', COMMAND_ONLY, async ($, on) => {
  const s = smallFix()
  const linked = Array.from({ length: 1200 }, (_, i) => item(`L-${i}`, `S ${i + 1}.`, [['state', 'blocked'], ['link', 'https://example.org/pulls/12 the change']]))
  const many = Array.from({ length: 400 }, (_, p) => section(`P${p}`, Array.from({ length: 10 }, (_, i) => item('', `P${p} item ${i}.`, [['state', 'blocked']], ''))))
  await started($, on, s)
  const ui = await mount($)
  for (const sections of [[section('Blocked', linked)], many]) {
    s.ledger = { ...s.ledger, sections }
    await ui.press({ key: 'refresh' })
    const drawn = JSON.stringify(await ui.drawn())
    expect(drawn).not.toContain('characters, not drawn')
    expect(drawn).toContain('Factory panel')
    expect(await texts(ui)).toMatch(/among them: \d+|Sections not shown: \d+/)
  }
  await ui.unmount()
})

test('after a later read of the ledger failed, nothing says that nothing waits', COMMAND_ONLY, async ($, on) => {
  const { world } = await started($, on, smallFix())
  const ui = await mount($)
  expect(await texts(ui)).toContain('Nothing waits for you')
  world.failWith = 'the engine broke'
  await ui.press({ key: 'refresh' })
  const all = await texts(ui)
  expect(all).toContain('The last read failed')
  expect(all).not.toContain('Nothing waits')
  await ui.unmount()
})
