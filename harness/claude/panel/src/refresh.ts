import type { FactoryPanelData, FactoryPanelModel, FactoryPanelPart } from '../types'
import { bareModel, buildModel, parseCleanup, parseStatus, parseVersion } from './model'
import { createReader } from './reader'
import type { ReadFailure, ReadResult, RunPort } from './reader'
import { READS } from './reads'
import { VERSION, isOlder } from './version'
import { visible } from './visible'

// What the refresh needs from the outside. It runs the engine's reads through `run`, tells time
// through `now` and keeps what it learned through `data`. Nothing else.
export type RefreshPorts = {
  run: RunPort
  now: () => Promise<number>
  bf: () => string
  // The id of the session, which `/clear` changes.
  sessionId: () => Promise<string>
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
  unread: [],
  olderEngine: '',
  readAt: 0,
  sizes: {},
}

export type RefreshOutcome = 'read' | 'unchanged' | 'failed' | 'busy'

// What makes a poll read the rest again: another intent, a new event, another list of what waits, or a ledger, a job or a
// state that somebody wrote.
function mark(m: { space: string; intent: string; events: number; waiting: string[]; texts: string }): string {
  return JSON.stringify([m.space, m.intent, m.events, m.waiting, m.texts])
}

// Sizes belong to the keys of one intent's list.
function sizesFor(d: FactoryPanelData, m: FactoryPanelModel): FactoryPanelData['sizes'] {
  return d.model !== null && d.model.space === m.space && d.model.intent === m.intent ? d.sizes : {}
}

// One refresh per session. `full` reads everything; `poll` reads the status and reads the rest only
// when what it marks changed. A read in flight is shared by
// every call, so two triggers never run the engine twice at once.
let busy = false

export function createRefresh(outer: RefreshPorts) {
  // The session that the read in flight began in. `/clear` starts another one, and what was read for the last is not written
  // into it.
  let began: string | null = null
  const isSame = async () => began === null || (await outer.sessionId()) === began
  const ports: RefreshPorts = {
    ...outer,
    data: {
      get: outer.data.get,
      update: async fn => {
        if (await isSame()) await outer.data.update(fn)
      },
    },
  }

  async function fail(f: ReadFailure): Promise<RefreshOutcome> {
    await ports.data.update(d => {
      if (f.reason === 'not-factory') {
        return { ...d, phase: 'ready', folder: 'not-factory', model: null, error: '', failed: false, unread: [], olderEngine: '' }
      }
      if (f.reason === 'no-engine' && d.model === null) {
        return { ...d, phase: 'ready', folder: 'no-engine', engine: visible(ports.bf()), model: null, error: f.message, failed: true }
      }
      // A failed read keeps the last good model and says why.
      return { ...d, phase: 'ready', error: f.message, failed: true }
    })
    return 'failed'
  }

  async function keep(model: FactoryPanelModel, unread: FactoryPanelPart[], olderEngine: string): Promise<void> {
    const at = await ports.now()
    await ports.data.update(d => ({
      ...d,
      phase: 'ready',
      folder: 'factory',
      model,
      error: '',
      failed: false,
      unread,
      olderEngine,
      readAt: at,
      sizes: sizesFor(d, model),
    }))
  }

  async function readRest(status: unknown): Promise<RefreshOutcome> {
    // With no intent chosen the engine refuses the reads of one intent: the status is all there is.
    if (parseStatus(status).intent === '') {
      await keep(bareModel(status), [], '')
      return 'read'
    }
    const reader = createReader(ports.run, ports.bf())
    const [progress, waiting, ledger, cleanup] = await Promise.all([
      reader.read(READS.progress),
      reader.read(READS.waiting),
      reader.read(READS.ledger),
      reader.read(READS.cleanup),
    ])
    const reads = [progress, waiting, ledger, cleanup]
    const failures = reads.filter((r): r is ReadFailure => !r.ok)
    const unknown = failures.find(f => f.reason === 'unknown')
    // An engine that gives no mark of the texts is older, or says so of none of its commands.
    const olderEngine = unknown || parseStatus(status).texts === '' ? await olderVersion() : ''
    // Each part stands by itself. What an older engine does not know is no failure: the panel says once that it is older.
    const broken = failures.find(f => f.reason !== 'unknown' || olderEngine === '')
    const json = (r: ReadResult) => (r.ok ? r.json : null)
    const model = buildModel({ status, progress: json(progress), waiting: json(waiting), ledger: json(ledger), cleanup: json(cleanup) })
    const unread: FactoryPanelPart[] = []
    // A part whose read failed keeps what was read before of the same intent.
    const before = await ports.data.get()
    const last = before.model !== null && before.model.space === model.space && before.model.intent === model.intent ? before : null
    const keeps = (part: FactoryPanelPart, r: ReadResult): FactoryPanelModel | null => {
      if (r.ok) return null
      if (r.reason !== 'unknown' && last !== null && !last.unread.includes(part)) return last.model
      unread.push(part)
      return null
    }
    const oldLedger = keeps('ledger', ledger)
    if (oldLedger !== null) {
      const { ledger: kept, names, jobs, strays, checks, here } = oldLedger
      Object.assign(model, { ledger: kept, names, jobs, strays, checks, here })
    }
    const oldCleanup = keeps('cleanup', cleanup)
    if (oldCleanup !== null) model.cleanup = oldCleanup.cleanup
    if (broken === undefined) {
      await keep(model, unread, olderEngine)
      return 'read'
    }
    await ports.data.update(d => ({ ...d, folder: 'factory', model, unread, olderEngine, sizes: sizesFor(d, model) }))
    return fail(broken)
  }

  // The version of the engine when it is older than the panel, else nothing.
  async function olderVersion(): Promise<string> {
    const r = await createReader(ports.run, ports.bf()).read(READS.version)
    const found = r.ok ? parseVersion(r.json) : ''
    return isOlder(found, VERSION) ? found : ''
  }

  async function run(mode: 'full' | 'poll'): Promise<RefreshOutcome> {
    if (busy) return 'busy'
    busy = true
    try {
      began = await outer.sessionId()
      const reader = createReader(ports.run, ports.bf())
      const status = await reader.read(READS.status)
      if (!status.ok) return await fail(status)
      if (mode === 'poll') {
        const { model: before, failed, unread, olderEngine } = await ports.data.get()
        const now = parseStatus(status.json)
        if (before !== null && !failed && mark(before) === mark(now)) {
          // The status is fresh: its lines follow the disk even when no event was written.
          await keep({ ...before, ...now }, unread, olderEngine)
          return 'unchanged'
        }
      }
      return await readRest(status.json)
    } finally {
      began = null
      busy = false
    }
  }

  // The cleanup list with the sizes on disk, for the person who opened it.
  async function sizes(): Promise<void> {
    const { model, unread, olderEngine } = await ports.data.get()
    if (model === null || model.intent === '') return
    // An older engine has no cleanup list to measure.
    if (olderEngine !== '' && unread.includes('cleanup')) return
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
      return { ...d, model: { ...d.model, cleanup }, sizes: measured, unread: d.unread.filter(part => part !== 'cleanup') }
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
