import { expect, test } from 'claude-code/testing'

import { asWorker, before, item, noIntent, note, quiet, section, several } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { isStateCall } from '../src/statecall'
import { BAND_FOR_TESTS, PANE, bandProps, engine, paneProps } from './support'

const LEDGER = '/work/intents/rooms/ledger.md'

// The app on a phone asks for the row of a call, and again when something it shows changed.
async function phone($: any, on: any, scenario: Scenario | 'not-factory', surfaces = ['mobile']) {
  const env = engine(on, scenario, undefined, surfaces)
  await $.session.start({ cwd: '/', surface: surfaces[0], isInteractive: true })
  const row = async (id: string, input: { tool: string } & Record<string, unknown>, over: Record<string, unknown> = {}, surface = 'mobile') => {
    const props = { tool_use_id: id, tool: input.tool, input, isRunning: false, isErrored: false, isInterrupted: false, ...over }
    const ui = await $.ui.mount({ plugin: 'factory-panel', component: 'ToolUse', requestId: id, surface, props })
    await env.clock.advance(5000)
    const card = await ui.find({ key: 'state-card' })
    const all = (await ui.findAll({ type: 'Text' })).map((x: any) => x.text ?? '').join('\n')
    const links = (await ui.findAll({ type: 'Link' })).map((x: any) => String(x.props.href))
    await ui.unmount()
    return { card, all, links }
  }
  return { ...env, row }
}

const edit = (file: string) => ({ tool: 'Edit', file_path: file, old_string: 'a', new_string: 'b' })
const bash = (command: string) => ({ tool: 'Bash', command })

test('a call that wrote the ledger or a state, or asked the engine for it, is told from every other one', () => {
  const yes = [edit(LEDGER), edit('/work/intents/rooms/states/seat-map'), { tool: 'Write', file_path: 'ledger.md' }, bash('bf ledger --json'), bash('cd x && target/release/bf status'), bash('bf progress')]
  const no = [edit('/work/my-ledger.md'), edit('/work/src/states/open.ts'), edit('/work/states/a/b'), { tool: 'Read', file_path: LEDGER }, bash('bf next'), bash('git status'), bash('echo abf status'), bash('bf status-line'), bash('bf gate open'), { tool: 'Bash' }]
  for (const input of yes) expect(`${JSON.stringify(input)} ${isStateCall(input.tool, input)}`).toContain(' true')
  for (const input of no) expect(`${JSON.stringify(input)} ${isStateCall(input.tool, input)}`).toContain(' false')
  expect(isStateCall('Bash', null)).toBe(false)
})

test('on a phone one card stands in the chat, under the last call that said where the work stands', async ($, on) => {
  const { row } = await phone($, on, several())
  const { card, all, links } = await row('one', edit(LEDGER))
  expect(card.props.borderStyle).toBe('round')
  for (const word of ['engine', 'Reading the sign-in work before it lands', 'Next: Put the seat map', 'Waits for you', 'Sessions: ', 'The seat map: running', 'Sign in with the library card: waits for a reader']) expect(all).toContain(word)
  expect(links).toContain('https://example.org/questions')
  for (const over of [{ isRunning: true }, { isErrored: true }, { isInterrupted: true }]) expect((await row('two', bash('bf status'), over)).card).toBe(undefined)
  expect((await row('three', bash('ls'))).card).toBe(undefined)
  for (const surface of ['terminal', 'desktop', 'vscode']) {
    const other = await row('four', edit(LEDGER), {}, surface)
    expect(other.card).toBe(undefined)
    expect(other.all).toBe('engine')
  }
  expect((await row('one', edit(LEDGER))).card).toBeDefined()
  expect((await row('five', bash('bf ledger --json'))).card).toBeDefined()
  // The older row is asked for again, and the card stays where it is.
  expect((await row('one', edit(LEDGER))).card).toBe(undefined)
  expect((await row('five', bash('bf ledger --json'))).card).toBeDefined()
})

test('the card says what was written by that call, and the state of its own job in a session that works on one', async ($, on) => {
  const { row, world } = await phone($, on, quiet())
  world.scenario = asWorker()
  const { all } = await row('one', edit('/work/states/seat-map'))
  expect(all).toContain('Drawing the second floor')
  expect(all).not.toContain('The seat map: running')
})

test('many rows at once, as a phone that joins asks for, share few reads and leave one card', async ($, on) => {
  const { row, world, clock } = await phone($, on, several())
  const before = world.calls.length
  const ids = Array.from({ length: 30 }, (_, i) => `call-${i}`)
  const mounted = ids.map(id => $.ui.mount({ plugin: 'factory-panel', component: 'ToolUse', requestId: id, surface: 'mobile', props: { tool_use_id: id, tool: 'Edit', input: edit(LEDGER), isRunning: false, isErrored: false, isInterrupted: false } }))
  for (const ui of await Promise.all(mounted)) await ui.unmount()
  await clock.advance(15_000)
  // One read is the status and the four of the intent, and there is one for each step of the interval at most.
  expect(world.calls.length - before).toBeLessThan(5 * 3 + 1)
  const cards: unknown[] = []
  for (const id of ids) cards.push((await row(id, edit(LEDGER))).card)
  expect(cards.filter(c => c !== undefined).length).toBe(1)
})

test('the card is short, and says how many more wait', async ($, on) => {
  const s = quiet()
  const asks = (n: number) => ({ ...item('', `May room ${n} be blue?`, [['waits', 'you']], ''), waits_for_you: true })
  const all5 = [1, 2, 3, 4, 5].map(asks)
  s.ledger = { ...s.ledger, head: [['now', '\u001b[31mred']], sections: [section('For you', all5)], waiting_for_you: all5, jobs: all5.map((_, i) => ({ name: `job-${i}`, title: `Job ${i}`, open: true, state: { ...note('', [['now', 'Going']]), written: before(1), worked_after: false } })) }
  const { row } = await phone($, on, s)
  const { all } = await row('one', edit(LEDGER))
  for (const word of ['\u241b[31mred', 'May room 3', 'and 2 more', 'Job 2: running · and 2 more']) expect(all).toContain(word)
  for (const word of ['May room 4', 'Job 3']) expect(all).not.toContain(word)
})

test('there is no card outside a factory, with no intent, or while another app shows the pane', async ($, on) => {
  const surfaces = ['desktop', 'mobile']
  const { row, world } = await phone($, on, several(), surfaces)
  expect(world.panes.length).toBe(1)
  expect((await row('one', edit(LEDGER))).card).toBe(undefined)
  // The other app is closed, and the phone is all there is.
  surfaces.shift()
  expect((await row('one', edit(LEDGER))).card).toBeDefined()
  for (const [i, scenario] of (['not-factory', noIntent()] as const).entries()) {
    world.scenario = scenario
    expect((await row(`none-${i}`, edit(LEDGER))).card).toBe(undefined)
  }
})

test('a call of the session before /clear gets no card in the next one', async ($, on) => {
  const { row, world, clock } = await phone($, on, several())
  const old = { tool_use_id: 'one', tool: 'Edit', input: edit(LEDGER), isRunning: false, isErrored: false, isInterrupted: false }
  const ui = await $.ui.mount({ plugin: 'factory-panel', component: 'ToolUse', requestId: 'one', surface: 'mobile', props: old })
  world.session = 'session-2'
  await clock.advance(15_000)
  await $.turn.complete({ text: 'done' } as never)
  expect(await ui.find({ key: 'state-card' })).toBe(undefined)
  await ui.unmount()
  expect((await row('two', edit(LEDGER))).card).toBeDefined()
  // Back in the first one the phone asks for its rows again.
  world.session = 'session-1'
  expect((await row('one', edit(LEDGER))).card).toBeDefined()
})

test('the card comes at the end of a turn where nothing is read on an interval', { options: { pollSeconds: 0 } }, async ($, on) => {
  const { row } = await phone($, on, several())
  expect((await row('one', edit(LEDGER))).card).toBe(undefined)
  await $.turn.complete({ text: 'done' } as never)
  expect((await row('one', edit(LEDGER))).card).toBeDefined()
})

test('with the option off there is no card and nothing is read', { options: { panel: 'off' } }, async ($, on) => {
  const { row, world } = await phone($, on, several())
  expect((await row('one', edit(LEDGER))).card).toBe(undefined)
  expect(world.calls).toEqual([])
})

test('a read that failed is said on the card, above the last good view, until a read succeeds', async ($, on) => {
  const { row, world } = await phone($, on, several())
  expect((await row('one', edit(LEDGER))).all).not.toContain('The last read failed')
  world.failWith = 'the engine broke'
  await $.turn.complete({ text: 'done' } as never)
  const failed = await row('one', edit(LEDGER))
  for (const word of ['engine', 'The last read failed: the engine broke', 'Reading the sign-in work before it lands']) expect(failed.all).toContain(word)
  world.failWith = null
  await $.turn.complete({ text: 'done' } as never)
  expect((await row('one', edit(LEDGER))).all).not.toContain('The last read failed')
})

test('a first read that failed gives a card that says so and nothing else', async ($, on) => {
  const { world } = engine(on, several(), undefined, 'mobile')
  world.failWith = 'the engine broke'
  await $.session.start({ cwd: '/', surface: 'mobile', isInteractive: true })
  const props = { tool_use_id: 'one', tool: 'Edit', input: edit(LEDGER), isRunning: false, isErrored: false, isInterrupted: false }
  const ui = await $.ui.mount({ plugin: 'factory-panel', component: 'ToolUse', requestId: 'one', surface: 'mobile', props })
  await $.turn.complete({ text: 'done' } as never)
  expect(await ui.find({ key: 'state-card' })).toBeDefined()
  const all = (await ui.findAll({ type: 'Text' })).map((x: any) => x.text ?? '').join('\n')
  expect(all).toContain('engine')
  expect(all).toContain('The last read failed: the engine broke')
  expect(all).not.toContain('waits')
  await ui.unmount()
})

test('a ledger that could not be read is said, and nothing says that nothing waits', async ($, on) => {
  const { world } = engine(on, quiet(), undefined, ['mobile', 'terminal'])
  world.unknown = ['ledger --json']
  world.version = '0.0.9'
  await $.session.start({ cwd: '/', surface: 'mobile', isInteractive: true })
  const props = { tool_use_id: 'one', tool: 'Edit', input: edit(LEDGER), isRunning: false, isErrored: false, isInterrupted: false }
  const card = await $.ui.mount({ plugin: 'factory-panel', component: 'ToolUse', requestId: 'one', surface: 'mobile', props })
  await $.turn.complete({ text: 'done' } as never)
  const pane = await $.ui.mount({ ...PANE, surface: 'terminal', props: paneProps(64) })
  const band = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'terminal', props: bandProps() })
  const textsOf = async (ui: any) => (await ui.findAll({ type: 'Text' })).map((x: any) => x.text ?? '').join('\n')
  for (const ui of [card, pane]) {
    const all = await textsOf(ui)
    expect(all).toContain('The ledger could not be read')
    expect(all).not.toContain('Nothing waits')
  }
  expect((await band.find({ key: 'open-panel' }))!.text).toContain('ledger not read')
  expect((await band.find({ key: 'open-panel' }))!.text).not.toContain('Nothing waits')
  for (const ui of [card, pane, band]) await ui.unmount()
})
