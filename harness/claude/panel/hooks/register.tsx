import { atom, read, update } from 'claude-code'
import type { Register } from 'claude-code'

import type { FactoryPanelChoices, FactoryPanelData, FactoryPanelSession } from '../types'
import { COMMAND, EMPTY_CHOICES, EMPTY_SESSION, PANE_ID, createPanel, normalizeOptions } from '../src/panel'
import type { PanelOptions, PanelPorts } from '../src/panel'
import { EMPTY_DATA } from '../src/refresh'
import { phoneCard } from '../src/render/card'
import { pane } from '../src/render/pane'
import { statusRow } from '../src/render/statusline'
import { isStateCall } from '../src/statecall'
import { t } from '../src/strings'

// Only this file touches the engine interface. Everything else takes ports.

// The width that a card on a phone is laid out for.
const PHONE_COLUMNS = 40

const PLUGIN = 'factory-panel'
const choices = atom({ plugin: 'factory-panel', key: 'choices' } as const, EMPTY_CHOICES, {
  shape: 'choices-3',
})
const data = atom({ plugin: 'factory-panel', key: 'data' } as const, EMPTY_DATA, { shape: 'data-4' })
const session = atom({ plugin: 'factory-panel', key: 'session' } as const, EMPTY_SESSION, {
  shape: 'session-3',
})

// Whether the status line was on screen at its last drawing: drawn, not collapsed, no survey.
// The interval reads it to know whether anything is looking. A reload starts it false and the
// next drawing sets it again.
let isBandDrawn = false
// Whether the pane was opened or closed in this run. It outlives `/clear`, which empties the values of the session.
let hadPane = false
let timer: { cancel: () => void } | null = null

// The calls whose rows a phone asked for, and the last of them that was new. A drawing may write nothing, so the interval
// and the end of a turn put the card there.
// They belong to one session: after `/clear` or `/resume` none of them counts.
const drawnCalls = new Set<string>()
let newestCall = ''
let callsOf = ''

function noteCall(session: string, call: string): void {
  if (session !== callsOf) {
    drawnCalls.clear()
    newestCall = ''
    callsOf = session
  }
  if (drawnCalls.has(call)) return
  drawnCalls.add(call)
  newestCall = call
}

// An id that cannot be had is the same one each time, so that it holds up no read.
async function sessionOf($: any): Promise<string> {
  try {
    return await $.session.id()
  } catch {
    return ''
  }
}

async function newestIn($: any): Promise<string> {
  return (await sessionOf($)) === callsOf ? newestCall : ''
}

function portsOf($: any, options: PanelOptions): PanelPorts {
  return {
    run: argv => $.process.run(argv, { timeoutMs: 20000 }),
    now: () => $.clock.now(),
    bf: () => options.bf,
    data: {
      get: () => read($, data) as Promise<FactoryPanelData>,
      update: async fn => {
        await update($, data, fn)
      },
    },
    options: () => options,
    session: {
      get: () => read($, session) as Promise<FactoryPanelSession>,
      update: async fn => {
        await update($, session, fn)
      },
    },
    choices: {
      get: () => read($, choices) as Promise<FactoryPanelChoices>,
      update: async (fn: (c: FactoryPanelChoices) => FactoryPanelChoices) => {
        await update($, choices, fn)
      },
    },
    ui: {
      open: async () => {
        hadPane = true
        const opened = await $.ui.open({ id: PANE_ID, title: t('paneTitle') })
        return opened.isPlaced === true
      },
      isPlaced: async () => {
        const panes = await $.ui.panes()
        return panes.some((p: { id: string; isPlaced: boolean }) => p.id === PANE_ID && p.isPlaced)
      },
    },
    sessionId: () => sessionOf($),
    surfaces: () => $.session.surfaces(),
    hadPane: () => hadPane,
    isBandDrawn: () => isBandDrawn,
  }
}

function panelOf($: any, options: PanelOptions) {
  return createPanel(portsOf($, options))
}

// A hook that fails is skipped; the panel's own reads must never take the session's hooks with them.
async function safely(work: () => Promise<unknown>): Promise<void> {
  try {
    await work()
  } catch {
    // The failure is already in the data the screens draw; nothing else to do.
  }
}

export const register: Register = (on, raw) => {
  const options = normalizeOptions(raw)

  on('session.start', async ($, e, next) => {
    await $.command.register({ name: COMMAND, description: t('openPanelLabel') })
    const surfaces = await $.session.surfaces()
    // A session run by a script has nothing to draw on, and then nothing is read.
    const drawnOn = e.surface === null ? surfaces : [e.surface, ...surfaces]
    const panel = panelOf($, options)
    if (timer) timer.cancel()
    timer = null
    if (options.panel !== 'off' && options.pollSeconds > 0) {
      timer = $.clock.every(options.pollSeconds * 1000, () => {
        void safely(async () => panelOf($, options).tick(await newestIn($)))
      })
    }
    await safely(() => panel.attach(drawnOn))
    return next(e)
  })

  on('session.attach', async ($, e, next) => {
    await safely(() => panelOf($, options).attach([e.surface]))
    return next(e)
  })

  on('command.run', { command: 'factory-panel' }, async $ => {
    try {
      const text = await panelOf($, options).command()
      return { text }
    } catch {
      return { text: t('commandFailed') }
    }
  })

  on('ui.close', { id: 'factory-panel' }, async ($, e, next) => {
    hadPane = true
    await safely(() => panelOf($, options).closed(e.origin.kind))
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    await safely(async () => panelOf($, options).turnComplete(await newestIn($)))
    return next(e)
  })

  // One card in the chat on a phone, under the last call that said where the work stands. The panel stands in no tool call:
  // it knows of one only when the phone asks for its row. So after a phone joined, the card can stand under an older row,
  // and the next such call brings it down.
  on('ui.render', { component: 'ToolUse' }, async ($, e, next) => {
    const p = e.props
    if (e.surface !== 'mobile' || options.panel === 'off' || p.isRunning || p.isErrored || p.isInterrupted) return next(e)
    if (!isStateCall(p.tool, p.input)) return next(e)
    const s = (await read($, session)) as FactoryPanelSession
    noteCall(await sessionOf($), p.tool_use_id)
    if (s.card !== p.tool_use_id) return next(e)
    // Where another app shows the pane, that is enough.
    if (s.isShown && (await $.session.surfaces()).some((x: string) => x !== 'mobile')) return next(e)
    const ctx = {
      ui: $.ui.resolve(e),
      cols: PHONE_COLUMNS,
      now: await $.clock.now(),
      data: (await read($, data)) as FactoryPanelData,
      choices: (await read($, choices)) as FactoryPanelChoices,
    }
    const row = await next(e)
    return phoneCard(ctx, row) ?? row
  })

  on('ui.press', { plugin: 'factory-panel' }, async ($, e, next) => {
    await safely(() => panelOf($, options).press(e.element))
    return next(e)
  })

  on('ui.render', { component: 'Pane', requestId: 'factory-panel' }, async ($, e, next) => {
    if (options.panel === 'off') return next(e)
    const ui = $.ui.resolve(e)
    const ctx = {
      ui,
      cols: e.props.bodyColumns,
      isTerminal: e.surface === 'terminal',
      now: await $.clock.now(),
      data: (await read($, data)) as FactoryPanelData,
      choices: (await read($, choices)) as FactoryPanelChoices,
    }
    return pane(ctx)
  })

  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    isBandDrawn = false
    if (options.panel === 'off' || e.props.hasSurvey) return next(e)
    const s = (await read($, session)) as FactoryPanelSession
    if (s.isShown) return next(e)
    const ui = $.ui.resolve(e)
    const ctx = {
      ui,
      cols: e.props.bodyColumns,
      isTerminal: e.surface === 'terminal',
      now: await $.clock.now(),
      data: (await read($, data)) as FactoryPanelData,
      choices: (await read($, choices)) as FactoryPanelChoices,
    }
    const row = statusRow(ctx)
    if (row === null) return next(e)
    isBandDrawn = !e.props.isCollapsed
    const { Box } = ui
    return <Box>{row}</Box>
  })
}
