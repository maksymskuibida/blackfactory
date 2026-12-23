import { expect, test } from 'claude-code/testing'

import { finished, full, noIntent, quiet, waitsOnGate } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
import { PANE, bandProps, engine } from './support'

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
  expect(text).not.toContain('Nothing waits on you')
  expect(text).toContain('Open panel')
  await ui.unmount()
})

test('the row says nothing waits when the list is empty', COMMAND_ONLY, async ($, on) => {
  const { ui } = await band($, on, quiet())
  expect(await rowText(ui)).toContain('Nothing waits on you')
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
  expect(text).not.toContain('Nothing waits on you')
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

test('nothing is drawn on the terminal surface, the pane included', COMMAND_ONLY, async ($, on) => {
  engine(on, full())
  await $.session.start({ cwd: '/', surface: 'terminal', isInteractive: true })
  const ui = await $.ui.mount({ ...BAND, surface: 'terminal', props: bandProps() })
  expect(await ui.find({ key: 'open-panel' })).toBe(undefined)
  expect((await ui.find({ type: 'Text' }))?.text).toBe('engine')
  await ui.unmount()
  const pane = await $.ui.mount({
    ...PANE,
    surface: 'terminal',
    props: { title: 'x', isFocused: false, bodyColumns: 80, placement: 'dock', scroll: { offset: 0, bodyRows: 20 }, view: {} },
  })
  expect(await pane.find({ key: 'refresh' })).toBe(undefined)
  await pane.unmount()
})
