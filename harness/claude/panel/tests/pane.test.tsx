import { expect, test } from 'claude-code/testing'

import { full, noIntent, quiet, waitsOnGate } from '../fixtures/factory'
import type { Scenario } from '../fixtures/factory'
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

test('the overview shows progress, what waits, what is left and the gates at every width', COMMAND_ONLY, async ($, on) => {
  const s = full()
  await started($, on, s)
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    const all = await texts(ui)
    expect(all).toContain('default')
    expect(all).toContain('first')
    expect(all).toContain(String(s.status.progress))
    for (const line of [...(s.status.waiting as string[]), ...(s.status.checklist as string[])]) expect(all).toContain(line)
    expect(all).toContain('final')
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
  expect(all).not.toContain('waits for you')
  await ui.unmount()
})

test('a gate whose last message was no yes is not approved and does not wait for them', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'design', page_linked: true, approved: false, turned_down: 'change' }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('not approved, your last message was no yes')
  expect(all).not.toContain('waits for you')
  await ui.unmount()
})

test('a gate that a later one answered does not wait for them', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'design-1', page_linked: true, approved: false, answered_later: true }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('you approved a later gate with all it asked')
  expect(all).not.toContain('waits for you')
  await ui.unmount()
})

test('a final gate that a sync moved has to be opened again', COMMAND_ONLY, async ($, on) => {
  const s = waitsOnGate()
  s.status = { ...s.status, waiting: [], gates: [{ name: 'final', page_linked: true, approved: false, moved: true }] }
  await started($, on, s)
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('has to be opened again')
  expect(all).not.toContain('waits for you')
  await ui.unmount()
})

test('a gate with a linked page waits for the human, and a quiet intent says so', COMMAND_ONLY, async ($, on) => {
  const { world } = await started($, on, waitsOnGate())
  const ui = await mount($)
  expect(await texts(ui)).toContain('waits for you')
  world.scenario = quiet()
  await ui.press({ key: 'refresh' })
  const all = await texts(ui)
  expect(all).toContain('Nothing waits on you')
  expect(all).toContain('Nothing is left to do')
  await ui.unmount()
})

test('the Ledger tab shows what waits first, then the sections, with details behind a fold', COMMAND_ONLY, async ($, on) => {
  await started($, on, full())
  const ui = await mount($)
  await ui.press({ key: 'tab:ledger' })
  let all = await texts(ui)
  expect(all).toContain('Where the work stands')
  expect(all.indexOf('Waits on you')).toBeLessThan(all.indexOf('Now'))
  expect(all.indexOf('Now')).toBeLessThan(all.indexOf('Later'))
  for (const word of ['L-1', 'Pick a name.', 'Build', 'Wire the list.', 'Add a second list.']) expect(all).toContain(word)
  expect(all).not.toContain('why: The page needs one.')
  await ui.press({ key: 'fold:item:wait:0' })
  all = await texts(ui)
  expect(all).toContain('why: The page needs one.')
  expect(all).toContain('Decision D-64: Bookings are kept for a year.')
  expect(all).not.toContain('Decision D-6:')
  await ui.unmount()
})

test('with no ledger file the Ledger tab says so', COMMAND_ONLY, async ($, on) => {
  await started($, on, waitsOnGate())
  const ui = await mount($)
  await ui.press({ key: 'tab:ledger' })
  expect(await texts(ui)).toContain('There is no ledger file yet')
  await ui.unmount()
})

test('the Cleanup tab shows the entries with their sizes and the worktrees no entry names', COMMAND_ONLY, async ($, on) => {
  await started($, on, full())
  for (const columns of WIDTHS) {
    const ui = await mount($, columns)
    await ui.press({ key: 'tab:cleanup' })
    const all = await texts(ui)
    for (const word of ['C-1', '34 MB', 'left', 'done', 'stays', 'The human still reads it.', 'The path is gone', 'Added without a seal by cloud', 'Worktrees no entry names', '/work/forgotten']) {
      expect(all).toContain(word)
    }
    await ui.unmount()
  }
})

test('an empty cleanup list says so and names no worktree', COMMAND_ONLY, async ($, on) => {
  await started($, on, quiet())
  const ui = await mount($)
  await ui.press({ key: 'tab:cleanup' })
  const all = await texts(ui)
  expect(all).toContain('The cleanup list is empty')
  expect(all).not.toContain('Worktrees no entry names')
  await ui.unmount()
})

test('with no intent chosen the pane says so, with no tabs and no error', COMMAND_ONLY, async ($, on) => {
  await started($, on, noIntent())
  const ui = await mount($)
  const all = await texts(ui)
  expect(all).toContain('No intent chosen')
  expect(all).not.toContain('The last read failed')
  expect(await ui.find({ key: 'tab:ledger' })).toBe(undefined)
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

test('every tab of the pane is drawn on every surface that asks for it', async ($, on) => {
  engine(on, full())
  for (const surface of ['terminal', 'desktop', 'vscode', 'mobile'] as const) {
    await $.session.start({ cwd: '/', surface, isInteractive: true })
    for (const columns of [40, 120]) {
      const ui = await $.ui.mount({ ...PANE, surface, props: paneProps(columns) })
      for (const tab of ['ledger', 'cleanup', 'overview']) {
        await ui.press({ key: `tab:${tab}` })
        expect(await ui.find({ key: 'refresh' })).toBeDefined()
        expect(await ui.find({ type: 'Text', text: 'engine' })).toBe(undefined)
      }
      expect(await texts(ui)).toContain('Waits on you')
      await ui.unmount()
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
  expect(all).toContain('Waits on you')
  expect(all).not.toContain('The last read failed')
  await ui.press({ key: 'tab:ledger' })
  expect(await texts(ui)).toContain('This part could not be read.')
  expect(await texts(ui)).not.toContain('There is no ledger file yet')
  await ui.press({ key: 'tab:cleanup' })
  expect(await texts(ui)).toContain('Cleanup list')
  // The engine is updated: the line goes with the next read.
  world.unknown = []
  await ui.press({ key: 'refresh' })
  expect(await texts(ui)).not.toContain('is older than this panel')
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
  await ui.press({ key: 'tab:cleanup' })
  all = await texts(ui)
  expect(all).toContain('Unit U-8: The import.')
  await ui.unmount()
})
