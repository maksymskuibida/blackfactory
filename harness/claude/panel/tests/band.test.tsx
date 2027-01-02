import { expect, test } from 'claude-code/testing'

import { before, finished, full, item, noIntent, note, quiet, section, several } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { PANE, bandProps, engine, paneProps } from './support'

const BAND = { plugin: 'factory-panel', component: 'AbovePrompt', requestId: 'band' } as const
const COMMAND_ONLY = { options: { panel: 'command' } } as const

async function band($: any, on: any, scenario: Scenario | 'not-factory' | 'no-engine', props = bandProps()) {
  const env = engine(on, scenario)
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  const ui = await $.ui.mount({ ...BAND, surface: 'desktop', props })
  return { ...env, ui }
}

async function rowText(ui: any): Promise<string> {
  const row = await ui.find({ key: 'open-panel' })
  return row?.text ?? ''
}

test('the row names the intent, the progress line as printed and how much waits', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, full())
  const text = await rowText(ui)
  expect(text).toContain('first')
  expect(text).toContain('design ✓ · 2 open · verify stale · clean 1')
  expect(text).toContain('2 wait')
  expect(text).not.toContain('Nothing waits for you')
  expect(text).toContain('Open panel')
  await ui.unmount()
})

test('the row says nothing waits when the list is empty', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, quiet())
  expect(await rowText(ui)).toContain('Nothing waits for you')
  await ui.unmount()
})

test('the row counts what a session asks in its state, and the same things as the page', COMMAND_ONLY, async ($, on) => {
  const s = quiet()
  const asks = { ...item('', 'May the map be blue?', [['waits', 'you']], ''), waits_for_you: true }
  const state = { ...note('', [['now', 'Drawing']], [section('Questions', [asks])]), waiting_for_you: [asks], written: before(2), worked_after: false }
  s.ledger = { ...s.ledger, jobs: [{ name: 'map', title: 'The map', open: true, state }] }
  const { ui, world } = await band($, on, s)
  expect(await rowText(ui)).toContain('1 wait')
  expect(await rowText(ui)).not.toContain('Nothing waits for you')
  for (const scenario of [full(), several()]) {
    world.scenario = scenario
    await $.turn.complete({ text: 'done' } as never)
    const pane = await $.ui.mount({ ...PANE, surface: 'desktop', props: paneProps(64) })
    const rows = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map(i => pane.find({ key: `wait-row-${i}` }))
    const count = (await Promise.all(rows)).filter(r => r !== undefined).length
    expect(count).toBeGreaterThan(0)
    expect(await rowText(ui)).toContain(` ${count} wait`)
    await pane.unmount()
  }
  await ui.unmount()
})

test('a finished intent says so in the engine line', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, finished())
  expect(await rowText(ui)).toContain('finished')
  await ui.unmount()
})

test('with no intent chosen the row says that', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, noIntent())
  const text = await rowText(ui)
  expect(text).toContain('No intent chosen')
  expect(text).not.toContain('Nothing waits for you')
  await ui.unmount()
})

test('read failed: a dim line that says so and still opens the panel', COMMAND_ONLY, async ($, on) => {
  const env = engine(on, full())
  await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
  env.world.failWith = 'the engine broke'
  await $.turn.complete({ text: 'done' } as never)
  const ui = await $.ui.mount({ ...BAND, surface: 'desktop', props: bandProps() })
  const text = await rowText(ui)
  expect(text).toContain('Panel could not read the factory')
  expect(text).toContain('Open panel')
  await ui.press({ key: 'open-panel' })
  expect(env.world.panes.some(p => p.id === 'factory-panel')).toBe(true)
  await ui.unmount()
})

test('a press anywhere on the row opens the pane', COMMAND_ONLY, async ($, on) => {
  const { ui, world } = await band($, on, full())
  expect(world.panes.length).toBe(0)
  await ui.press({ key: 'open-panel' })
  expect(world.panes.map(p => p.id)).toEqual(['factory-panel'])
  await ui.unmount()
})

test('nothing is drawn while the pane is shown', COMMAND_ONLY, async ($, on) => {
  const { world, ui } = await band($, on, full())
  await ui.press({ key: 'open-panel' })
  expect(world.panes.length).toBe(1)
  const again = await $.ui.mount({ ...BAND, requestId: 'band-2', surface: 'desktop', props: bandProps() })
  expect(await again.find({ key: 'open-panel' })).toBe(undefined)
  expect((await again.find({ type: 'Text' }))?.text).toBe('engine')
  await again.unmount()
  await ui.unmount()
})

test('nothing is drawn while a survey holds the band', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, full(), bandProps({ hasSurvey: true }))
  expect(await ui.find({ key: 'open-panel' })).toBe(undefined)
  await ui.unmount()
})

test('nothing is drawn with the option panel off', { options: { panel: 'off' } }, async ($, on) => {
  const { ui } = await band($, on, full())
  expect(await ui.find({ key: 'open-panel' })).toBe(undefined)
  await ui.unmount()
})

test('nothing is drawn outside a factory or with the engine missing', COMMAND_ONLY, async ($, on) => {
  const env = engine(on, 'not-factory')
  for (const scenario of ['not-factory', 'no-engine'] as const) {
    env.world.scenario = scenario
    await $.session.start({ cwd: '/', surface: 'desktop', isInteractive: true })
    const ui = await $.ui.mount({ ...BAND, surface: 'desktop', props: bandProps() })
    expect(await ui.find({ key: 'open-panel' })).toBe(undefined)
    await ui.unmount()
  }
})

for (const surface of ['terminal', 'vscode', 'mobile'] as const) {
  test(`with the default option the ${surface} gets the row and no pane until the row is pressed`, async ($, on) => {
    const { world } = engine(on, full(), undefined, surface)
    await $.session.start({ cwd: '/', surface, isInteractive: true })
    await $.turn.complete({ text: 'done' } as never)
    expect(world.opened).toBe(0)
    const ui = await $.ui.mount({ ...BAND, surface, props: bandProps() })
    expect(await rowText(ui)).toContain('2 wait')
    await ui.press({ key: 'open-panel' })
    expect(world.panes.map(p => p.id)).toEqual(['factory-panel'])
    await ui.unmount()
  })
}
