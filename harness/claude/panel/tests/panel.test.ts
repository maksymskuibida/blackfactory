import { expect, test } from 'claude-code/testing'

import { NOT_A_FACTORY_ANSWER, answer, full } from '../fixtures/factory'
import { EMPTY_CHOICES, EMPTY_SESSION, createPanel, normalizeOptions } from '../src/panel'
import type { PanelOptions } from '../src/panel'
import { EMPTY_DATA } from '../src/refresh'
import type { FactoryPanelChoices, FactoryPanelData, FactoryPanelSession } from '../types'

// The test runner has it, and the types of a plugin name neither a browser nor Node.
declare function setTimeout(done: (value: unknown) => void, ms: number): unknown

// The panel's decisions, run on ports with no engine at all.
function rig(over: { options?: Partial<PanelOptions>; surface?: null; run?: 'ok' | 'not-factory' | 'no-engine' } = {}) {
  const options: PanelOptions = { panel: 'auto', pollSeconds: 5, bf: 'bf', ...over.options }
  let data: FactoryPanelData = { ...EMPTY_DATA }
  let session: FactoryPanelSession = { ...EMPTY_SESSION, hasSurface: over.surface !== null }
  let choices: FactoryPanelChoices = { ...EMPTY_CHOICES }
  const log = { opens: 0, runs: [] as string[], placed: false, band: false, pane: false, surfaces: [] as string[], hadPane: false, id: 'one', fails: false, during: null as null | (() => void) }
  const mode = over.run ?? 'ok'
  const panel = createPanel({
    run: async argv => {
      log.runs.push(argv.slice(1).join(' '))
      const during = log.during
      log.during = null
      during?.()
      if (log.fails) return { exitCode: 1, stdout: '', stderr: 'broken' }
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
        log.hadPane = true
        log.pane = true
        return true
      },
      isPlaced: async () => log.pane,
    },
    sessionId: async () => log.id,
    surfaces: async () => log.surfaces,
    hadPane: () => log.hadPane,
    isBandDrawn: () => log.band,
  })
  // What Claude Code does with the values of the session on `/clear`.
  const clear = () => {
    data = { ...EMPTY_DATA }
    session = { ...EMPTY_SESSION }
    choices = { ...EMPTY_CHOICES }
    log.id += '+'
  }
  return { panel, log, clear, get session() { return session }, get data() { return data }, get choices() { return choices } }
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
  expect(r.log.runs[0]).toBe('status --json --panel')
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
    expect(r.log.runs[0]).toBe('status --json --panel')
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

test('after /clear the panel starts again by itself, with the pane where it was', async () => {
  for (const [how, go] of [['tick', 'tick'], ['the end of a turn', 'turnComplete'], ['the command', 'command']] as const) {
    for (const isOpen of [true, false]) {
      const r = rig()
      r.log.surfaces = ['terminal']
      await r.panel.attach(['terminal'])
      if (isOpen) await r.panel.command()
      const opens = r.log.opens
      r.clear()
      await r.panel[go]()
      expect(`${how}: ${r.data.folder}`).toBe(`${how}: factory`)
      expect(r.data.model?.intent).toBe('first')
      expect(r.session.hasSurface).toBe(true)
      if (go !== 'command') {
        expect(r.session.isShown).toBe(isOpen)
        expect(r.log.opens).toBe(opens)
      }
    }
  }
})

test('a read in flight across /clear writes nothing into the new session, and the next interval reads it', async () => {
  const r = rig()
  r.log.surfaces = ['terminal']
  await r.panel.attach(['terminal'])
  r.log.during = r.clear
  await r.panel.refresh.full()
  expect(r.data).toEqual(EMPTY_DATA)
  await r.panel.tick()
  expect(r.data.model?.intent).toBe('first')
  // The same when the panel started again while the old read still ran.
  r.log.during = () => {
    r.clear()
    void r.panel.tick()
  }
  await r.panel.refresh.full()
  await new Promise(done => setTimeout(done, 5))
  expect(r.data.model).toBe(null)
  await r.panel.tick()
  expect(r.data.model?.intent).toBe('first')
})

test('a first read after /clear that failed is tried again on the interval', async () => {
  const r = rig()
  r.log.surfaces = ['terminal']
  await r.panel.attach(['terminal'])
  r.clear()
  r.log.fails = true
  r.log.band = true
  await r.panel.tick()
  expect(r.data.failed).toBe(true)
  r.log.fails = false
  await r.panel.tick()
  expect(r.data.failed).toBe(false)
  expect(r.data.model?.intent).toBe('first')
})

test('in the desktop app a pane that the person closed stays closed after /clear, and an open one stays', async () => {
  for (const isOpen of [true, false]) {
    const r = rig()
    r.log.surfaces = ['desktop']
    await r.panel.attach(['desktop'])
    expect(r.log.opens).toBe(1)
    if (!isOpen) {
      r.log.pane = false
      await r.panel.closed('person')
    }
    r.clear()
    await r.panel.tick()
    await r.panel.turnComplete()
    expect(r.log.opens).toBe(1)
    expect(r.session.isShown).toBe(isOpen)
    expect(r.data.folder).toBe('factory')
  }
})

test('a desktop app that attaches after /clear opens the pane when there was none before, and only then', async () => {
  for (const waits of [true, false]) {
    // Begun in a terminal, where nobody opened the pane.
    const fresh = rig()
    fresh.log.surfaces = ['terminal']
    await fresh.panel.attach(['terminal'])
    fresh.clear()
    if (waits) await fresh.panel.tick()
    await fresh.panel.attach(['desktop'])
    expect(fresh.log.opens).toBe(1)
    // Closed by the person, and the app attaches again, maybe before the first interval.
    const closed = rig()
    closed.log.surfaces = ['desktop']
    await closed.panel.attach(['desktop'])
    closed.log.pane = false
    await closed.panel.closed('person')
    closed.clear()
    if (waits) await closed.panel.tick()
    await closed.panel.attach(['desktop'])
    expect(closed.log.opens).toBe(1)
  }
})

test('a session that draws nowhere reads nothing on the interval, and neither does one with the option off', async () => {
  for (const over of [{ surface: null }, { options: { panel: 'off' } }] as const) {
    const r = rig(over)
    await r.panel.tick()
    await r.panel.turnComplete()
    expect(r.log.runs.length).toBe(0)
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

test('presses fold items, and nothing else', async () => {
  const r = rig({ options: { panel: 'command' } })
  await r.panel.attach(['desktop'])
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

test('sizes are measured only when the person opens the cleanup list', async () => {
  const r = rig({ options: { panel: 'command' } })
  const sized = () => r.log.runs.filter(x => x === 'cleanup list --json --panel').length
  await r.panel.attach(['desktop'])
  await r.panel.turnComplete()
  await r.panel.press('refresh')
  await r.panel.press('fold:section:Done:0')
  r.log.band = true
  await r.panel.tick()
  expect(sized()).toBe(0)
  await r.panel.press('fold:cleanup')
  expect(sized()).toBe(1)
  // A refresh and a poll with the list open measure nothing, and what was measured stays.
  await r.panel.press('refresh')
  await r.panel.tick()
  expect(sized()).toBe(1)
  expect(r.data.sizes['C-1']?.bytes).toBe(34_000_000)
  // The pane reopens with the list open: the person has it in front of them again.
  await r.panel.press('open-panel')
  expect(sized()).toBe(2)
  // To close it measures nothing.
  await r.panel.press('fold:cleanup')
  expect(sized()).toBe(2)
  await r.panel.press('fold:cleanup')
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
  expect(r.log.runs.slice(base)).toEqual(['status --json --panel'])
  r.log.band = false
  r.log.pane = true
  await r.panel.tick()
  expect(r.log.runs.length).toBe(base + 2)
})
