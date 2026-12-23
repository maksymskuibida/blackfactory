import type { FactoryPanelData, FactoryPanelModel } from '../types'
import { bareModel, buildModel, parseCleanup, parseStatus } from './model'
import { createReader } from './reader'
import type { ReadFailure, RunPort } from './reader'
import { READS } from './reads'

// What the refresh needs from the outside. It runs the engine's reads through `run`, tells time
// through `now` and keeps what it learned through `data`. Nothing else.
export type RefreshPorts = {
  run: RunPort
  now: () => Promise<number>
  bf: () => string
  data: {
    get: () => Promise<FactoryPanelData>
    update: (fn: (d: FactoryPanelData) => FactoryPanelData) => Promise<void>
  }
}

export const EMPTY_DATA: FactoryPanelData = {
  phase: 'loading',
  folder: 'unknown',
  model: null,
  engine: '',
  error: '',
  failed: false,
  readAt: 0,
  sizes: {},
}

export type RefreshOutcome = 'read' | 'unchanged' | 'failed' | 'busy'

// What makes a poll read the rest again: another intent, a new event, or another list of what waits.
function mark(m: { space: string; intent: string; events: number; waiting: string[] }): string {
  return JSON.stringify([m.space, m.intent, m.events, m.waiting])
}

// Sizes belong to the keys of one intent's list.
function sizesFor(d: FactoryPanelData, m: FactoryPanelModel): FactoryPanelData['sizes'] {
  return d.model !== null && d.model.space === m.space && d.model.intent === m.intent ? d.sizes : {}
}

// One refresh per session. `full` reads everything; `poll` reads the status and reads the rest only
// when the engine's event count (or the intent, or what waits) changed. A read in flight is shared by
// every call, so two triggers never run the engine twice at once.
let busy = false

export function createRefresh(ports: RefreshPorts) {
  async function fail(f: ReadFailure): Promise<RefreshOutcome> {
    await ports.data.update(d => {
      if (f.reason === 'not-factory') {
        return { ...d, phase: 'ready', folder: 'not-factory', model: null, error: '', failed: false }
      }
      if (f.reason === 'no-engine' && d.model === null) {
        return { ...d, phase: 'ready', folder: 'no-engine', engine: ports.bf(), model: null, error: f.message, failed: true }
      }
      // A failed read keeps the last good model and says why.
      return { ...d, phase: 'ready', error: f.message, failed: true }
    })
    return 'failed'
  }

  async function keep(model: FactoryPanelModel): Promise<void> {
    const at = await ports.now()
    await ports.data.update(d => ({
      ...d,
      phase: 'ready',
      folder: 'factory',
      model,
      error: '',
      failed: false,
      readAt: at,
      sizes: sizesFor(d, model),
    }))
  }

  async function readRest(status: unknown): Promise<RefreshOutcome> {
    // With no intent chosen the engine refuses the reads of one intent: the status is all there is.
    if (parseStatus(status).intent === '') {
      await keep(bareModel(status))
      return 'read'
    }
    const reader = createReader(ports.run, ports.bf())
    const [progress, waiting, ledger, cleanup] = await Promise.all([
      reader.read(READS.progress),
      reader.read(READS.waiting),
      reader.read(READS.ledger),
      reader.read(READS.cleanup),
    ])
    if (!progress.ok) return fail(progress)
    if (!waiting.ok) return fail(waiting)
    if (!ledger.ok) return fail(ledger)
    if (!cleanup.ok) return fail(cleanup)
    await keep(buildModel({ status, progress: progress.json, waiting: waiting.json, ledger: ledger.json, cleanup: cleanup.json }))
    return 'read'
  }

  async function run(mode: 'full' | 'poll'): Promise<RefreshOutcome> {
    if (busy) return 'busy'
    busy = true
    try {
      const reader = createReader(ports.run, ports.bf())
      const status = await reader.read(READS.status)
      if (!status.ok) return await fail(status)
      if (mode === 'poll') {
        const before = (await ports.data.get()).model
        const failed = (await ports.data.get()).failed
        const now = parseStatus(status.json)
        if (before !== null && !failed && mark(before) === mark(now)) {
          // The status is fresh: its lines follow the disk even when no event was written.
          await keep({ ...before, ...now })
          return 'unchanged'
        }
      }
      return await readRest(status.json)
    } finally {
      busy = false
    }
  }

  // The cleanup list with the sizes on disk, for the person who opened the Cleanup tab.
  async function sizes(): Promise<void> {
    const model = (await ports.data.get()).model
    if (model === null || model.intent === '') return
    const r = await createReader(ports.run, ports.bf()).read(READS.cleanupSizes)
    if (!r.ok) {
      await fail(r)
      return
    }
    const cleanup = parseCleanup(r.json)
    const measured: FactoryPanelData['sizes'] = {}
    for (const e of cleanup.entries) if (e.size !== null) measured[e.key] = e.size
    await ports.data.update(d => {
      // An answer for an intent the session has left is dropped.
      if (d.model === null || d.model.space !== model.space || d.model.intent !== model.intent) return d
      return { ...d, model: { ...d.model, cleanup }, sizes: measured }
    })
  }

  return {
    // At session start and attach, on Refresh and when a turn completes.
    full: () => run('full'),
    // On the interval while the pane or the status line is on screen.
    poll: () => run('poll'),
    sizes,
  }
}

export type Refresh = ReturnType<typeof createRefresh>
