import { expect, test } from 'claude-code/testing'

import { full } from '../fixtures/factory'
import { BAND_FOR_TESTS, PANE, bandProps, engine, paneProps, statusCalls } from './support'

const COMMAND_ONLY = { options: { panel: 'command' } } as const

function restCalls(calls: string[]): number {
  return calls.filter(c => c !== 'status --json').length
}

async function begin($: any, on: any) {
  const env = engine(on, full())
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  return env
}

function change(world: any, over: Record<string, unknown>) {
  if (typeof world.scenario !== 'string') world.scenario.status = { ...world.scenario.status, ...over }
}

test('nothing is polled while the pane is not placed and the status line is not on screen', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  expect(statusCalls(world)).toBe(1)
  await clock.advance(60_000)
  expect(statusCalls(world)).toBe(1)
})

// `/clear` empties the values of the session and no event of the start follows, as here, where nothing was attached at first.
test('with nothing known of the session the interval finds what is attached and reads', COMMAND_ONLY, async ($, on) => {
  const surfaces: string[] = []
  const { world, clock } = engine(on, full(), undefined, surfaces)
  await $.session.start({ cwd: '/', surface: null, isInteractive: true })
  await clock.advance(20_000)
  expect(world.calls).toEqual([])
  surfaces.push('terminal')
  await clock.advance(5_000)
  expect(statusCalls(world)).toBe(1)
  expect(restCalls(world.calls)).toBeGreaterThan(0)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'terminal', props: bandProps() })
  expect((await ui.find({ key: 'open-panel' }))!.text).toContain('first')
  await ui.unmount()
})

test('what was read for the session before a /clear is not written into the next one', COMMAND_ONLY, async ($, on) => {
  const { world } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  const row = async () => (await ui.find({ key: 'open-panel' }))!.text
  change(world, { intent: 'second' })
  world.during = () => {
    world.session = 'session-2'
  }
  await $.turn.complete({ text: 'done' } as never)
  expect(await row()).toContain('first')
  await $.turn.complete({ text: 'done' } as never)
  expect(await row()).toContain('second')
  await ui.unmount()
})

test('with the status line on screen the engine runs one status read per interval', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  const rest = restCalls(world.calls)
  await clock.advance(5_000)
  expect(statusCalls(world)).toBe(2)
  await clock.advance(5_000)
  expect(statusCalls(world)).toBe(3)
  await clock.advance(15_000)
  expect(statusCalls(world)).toBe(6)
  expect(restCalls(world.calls)).toBe(rest)
  await ui.unmount()
})

test('the rest is read once when the event count changed', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  const rest = restCalls(world.calls)
  change(world, { events: 999 })
  await clock.advance(5_000)
  expect(restCalls(world.calls)).toBe(rest + 4)
  await clock.advance(5_000)
  expect(restCalls(world.calls)).toBe(rest + 4)
  await ui.unmount()
})

test('the rest is read once when a ledger, a job or a state was written', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  const rest = restCalls(world.calls)
  change(world, { texts: 'another' })
  await clock.advance(10_000)
  expect(restCalls(world.calls)).toBe(rest + 4)
  expect(world.argvs.every(a => a.endsWith(' --panel'))).toBe(true)
  await ui.unmount()
})

test('a poll of the pane follows the status, and never measures sizes', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  await $.command.run({ command: 'factory-panel', args: '' } as never)
  const ui = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(64) })
  await ui.press({ key: 'fold:cleanup' })
  const sized = () => world.calls.filter(c => c === 'cleanup list --json').length
  expect(sized()).toBe(1)
  change(world, { events: 999 })
  await clock.advance(30_000)
  expect(sized()).toBe(1)
  change(world, { waiting: ['A new thing waits.'] })
  await clock.advance(5_000)
  expect(await ui.find({ type: 'Text', text: 'A new thing waits.' })).toBeDefined()
  await ui.unmount()
})

test('a collapsed status line is not polled for', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps({ isCollapsed: true }) })
  await clock.advance(30_000)
  expect(statusCalls(world)).toBe(1)
  await ui.unmount()
})

test('a survey holding the band stops the poll too', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps({ hasSurvey: true }) })
  await clock.advance(30_000)
  expect(statusCalls(world)).toBe(1)
  await ui.unmount()
})

test('while the pane is placed the poll runs', COMMAND_ONLY, async ($, on) => {
  const { world, clock } = await begin($, on)
  const result = await $.command.run({ command: 'factory-panel', args: '' } as never)
  expect(JSON.stringify(result)).toContain('open')
  expect(world.panes.length).toBe(1)
  const before = statusCalls(world)
  await clock.advance(10_000)
  expect(statusCalls(world)).toBe(before + 2)
  const ui = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(64) })
  expect((await ui.find({ key: 'refresh' }))?.key).toBe('refresh')
  await ui.unmount()
})

test('a poll of 0 is off and one under 3 seconds counts as 3', { options: { panel: 'command', pollSeconds: 0 } }, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  await clock.advance(60_000)
  expect(statusCalls(world)).toBe(1)
  await ui.unmount()
})

test('a poll of 1 second is read as 3', { options: { panel: 'command', pollSeconds: 1 } }, async ($, on) => {
  const { world, clock } = await begin($, on)
  const ui = await $.ui.mount({ ...BAND_FOR_TESTS, surface: 'desktop', props: bandProps() })
  await clock.advance(3_000)
  expect(statusCalls(world)).toBe(2)
  await ui.unmount()
})

test('the stamp moves with each read', COMMAND_ONLY, async ($, on) => {
  const { clock } = await begin($, on)
  await $.command.run({ command: 'factory-panel', args: '' } as never)
  const ui = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(64) })
  expect((await ui.find({ type: 'Text', text: /read/ }))?.text).toMatch(/read (just now|\d+s ago)/)
  await clock.advance(5_000)
  expect((await ui.find({ type: 'Text', text: /read/ }))?.text).toMatch(/read (just now|\d+s ago)/)
  await ui.unmount()
})
