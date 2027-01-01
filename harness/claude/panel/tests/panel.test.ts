import { expect, test } from 'claude-code/testing'

import { NOT_A_FACTORY_ANSWER, answer, full } from '../fixtures/factory'
import { EMPTY_CHOICES, EMPTY_SESSION, createPanel, normalizeOptions } from '../src/panel'
import type { PanelOptions } from '../src/panel'
import { EMPTY_DATA } from '../src/refresh'
import type { FactoryPanelChoices, FactoryPanelData, FactoryPanelSession } from '../types'

// The panel's decisions, run on ports with no engine at all.
function rig(over: { options?: Partial<PanelOptions>; surface?: null; run?: 'ok' | 'not-factory' | 'no-engine' } = {}) {
  const options: PanelOptions = { panel: 'auto', pollSeconds: 5, bf: 'bf', ...over.options }
  let data: FactoryPanelData = { ...EMPTY_DATA }
  let session: FactoryPanelSession = { ...EMPTY_SESSION, hasSurface: over.surface !== null }
  let choices: FactoryPanelChoices = { ...EMPTY_CHOICES }
  const log = { opens: 0, runs: [] as string[], placed: false, band: false, pane: false }
  const mode = over.run ?? 'ok'
  const panel = createPanel({
    run: async argv => {
      log.runs.push(argv.slice(1).join(' '))
      if (mode === 'no-engine') throw new Error('not found')
      if (mode === 'not-factory') return NOT_A_FACTORY_ANSWER
      return answer(full(), argv)
    },
    now: async () => 10,
    bf: () => options.bf,
    data: {
      get: async () => data,
      update: async fn => {
        data = fn(data)
      },
    },
    options: () => options,
    session: {
      get: async () => session,
      update: async fn => {
        session = fn(session)
      },
    },
    choices: {
      get: async () => choices,
      update: async fn => {
        choices = fn(choices)
      },
    },
    ui: {
      open: async () => {
        log.opens += 1
        log.pane = true
        return true
      },
      isPlaced: async () => log.pane,
    },
    isBandDrawn: () => log.band,
  })
  return { panel, log, get session() { return session }, get data() { return data }, get choices() { return choices } }
}

test('the options are clamped: the poll is 0 or at least 3 seconds', () => {
  expect(normalizeOptions({}).pollSeconds).toBe(5)
  expect(normalizeOptions({ pollSeconds: 0 }).pollSeconds).toBe(0)
  expect(normalizeOptions({ pollSeconds: 2 }).pollSeconds).toBe(3)
  expect(normalizeOptions({ pollSeconds: 12 }).pollSeconds).toBe(12)
  expect(normalizeOptions({ panel: 'other' }).panel).toBe('auto')
  expect(normalizeOptions({ panel: 'off' }).panel).toBe('off')
  expect(normalizeOptions({ bf: '  ' }).bf).toBe('bf')
})

test('in the desktop app in a factory the pane opens by itself after a read succeeded', async () => {
  const r = rig()
  await r.panel.attach(['desktop'])
  expect(r.log.runs[0]).toBe('status --json')
  expect(r.log.opens).toBe(1)
  expect(r.session.isShown).toBe(true)
  await r.panel.attach(['desktop'])
  expect(r.log.opens).toBe(1)
})

test('outside the desktop app it opens only when the person asks, and a desktop app that attaches later opens it', async () => {
  for (const surface of ['terminal', 'vscode', 'mobile']) {
    const r = rig()
    await r.panel.attach([surface])
    await r.panel.turnComplete()
    expect(r.log.runs[0]).toBe('status --json')
    expect(r.log.opens).toBe(0)
    await r.panel.command()
    expect(r.log.opens).toBe(1)
    const pressed = rig()
    await pressed.panel.attach([surface])
    await pressed.panel.press('open-panel')
    expect(pressed.log.opens).toBe(1)
    const later = rig()
    await later.panel.attach([surface])
    await later.panel.attach(['desktop'])
    expect(later.log.opens).toBe(1)
  }
})

test('it does not open by itself with the option command or off', async () => {
  for (const panel of ['command', 'off'] as const) {
    const r = rig({ options: { panel } })
    await r.panel.attach(['desktop'])
    expect(r.log.opens).toBe(0)
  }
})

test('off reads nothing at all', async () => {
  const r = rig({ options: { panel: 'off' } })
  await r.panel.attach(['desktop'])
  await r.panel.turnComplete()
  expect(r.log.runs.length).toBe(0)
})

test('with nothing to draw on nothing is read or opened and the command says so', async () => {
  const r = rig({ surface: null })
  await r.panel.attach([])
  await r.panel.turnComplete()
  expect(r.log.runs.length).toBe(0)
  expect(r.log.opens).toBe(0)
  expect(await r.panel.command()).toContain('nothing to draw')
})

test('a pane the person closed stays closed for the session', async () => {
  const r = rig()
  await r.panel.attach(['desktop'])
  await r.panel.closed('person')
  expect(r.session.isClosed).toBe(true)
  expect(r.session.isShown).toBe(false)
  await r.panel.turnComplete()
  await r.panel.attach(['desktop'])
  expect(r.log.opens).toBe(1)
  // The command and the status line open it again.
  expect(await r.panel.command()).toContain('open')
  expect(r.log.opens).toBe(2)
  expect(r.session.isClosed).toBe(false)
})

test('a close by the plugin itself is not the person closing it', async () => {
  const r = rig()
  await r.panel.attach(['desktop'])
  await r.panel.closed('plugin')
  expect(r.session.isClosed).toBe(false)
})

test('the command says which of the two it is when nothing opens', async () => {
  const none = rig({ run: 'not-factory', options: { panel: 'command' } })
  await none.panel.attach(['desktop'])
  expect(await none.panel.command()).toContain('not a factory')
  expect(none.log.opens).toBe(0)
  const missing = rig({ run: 'no-engine', options: { bf: 'factory-bf' } })
  await missing.panel.attach(['desktop'])
  const said = await missing.panel.command()
  expect(said).toContain('factory-bf')
  expect(said).toContain('could not be run')
  expect(missing.log.opens).toBe(0)
})

test('nothing opens by itself in a folder that is no factory', async () => {
  const r = rig({ run: 'not-factory' })
  await r.panel.attach(['desktop'])
  expect(r.log.opens).toBe(0)
})

test('presses choose the tab and fold items, and nothing else', async () => {
  const r = rig({ options: { panel: 'command' } })
  await r.panel.attach(['desktop'])
  await r.panel.press('tab:ledger')
  expect(r.choices.tab).toBe('ledger')
  await r.panel.press('tab:nothing')
  expect(r.choices.tab).toBe('ledger')
  await r.panel.press('fold:item:wait:0')
  expect(r.choices.folds['item:wait:0']).toBe(true)
  await r.panel.press('fold:item:wait:0')
  expect(r.choices.folds['item:wait:0']).toBe(false)
  const before = r.log.runs.length
  await r.panel.press('refresh')
  expect(r.log.runs.length).toBe(before + 5)
  await r.panel.press('open-panel')
  expect(r.log.opens).toBe(1)
  expect(r.log.runs.length).toBe(before + 5)
})

test('sizes are measured only when the person opens the Cleanup tab', async () => {
  const r = rig({ options: { panel: 'command' } })
  const sized = () => r.log.runs.filter(x => x === 'cleanup list --json').length
  await r.panel.attach(['desktop'])
  await r.panel.turnComplete()
  await r.panel.press('refresh')
  await r.panel.press('tab:ledger')
  r.log.band = true
  await r.panel.tick()
  expect(sized()).toBe(0)
  await r.panel.press('tab:cleanup')
  expect(sized()).toBe(1)
  // A refresh and a poll with the tab open measure nothing, and what was measured stays.
  await r.panel.press('refresh')
  await r.panel.tick()
  expect(sized()).toBe(1)
  expect(r.data.sizes['C-1']?.bytes).toBe(34_000_000)
  // The pane reopens on the Cleanup tab: the person has it in front of them again.
  await r.panel.press('open-panel')
  expect(sized()).toBe(2)
  await r.panel.press('tab:overview')
  await r.panel.press('tab:cleanup')
  expect(sized()).toBe(3)
})

test('the interval reads only while the pane is placed or the status line is drawn', async () => {
  const r = rig({ options: { panel: 'command' } })
  await r.panel.attach(['desktop'])
  const base = r.log.runs.length
  await r.panel.tick()
  expect(r.log.runs.length).toBe(base)
  r.log.band = true
  await r.panel.tick()
  // A poll with nothing new reads the status and nothing else.
  expect(r.log.runs.slice(base)).toEqual(['status --json'])
  r.log.band = false
  r.log.pane = true
  await r.panel.tick()
  expect(r.log.runs.length).toBe(base + 2)
})
