import type {
  FactoryPanelCheck,
  FactoryPanelCleanup,
  FactoryPanelCleanupEntry,
  FactoryPanelGate,
  FactoryPanelItem,
  FactoryPanelJob,
  FactoryPanelModel,
  FactoryPanelNames,
  FactoryPanelNote,
  FactoryPanelStanding,
} from '../types'
import { visible } from './visible'

// What the reads returned, as parsed JSON, turned into what the screens draw. Nothing here is
// trusted to be complete, and no word is made here: every text is the engine's.

type Obj = Record<string, unknown>

function obj(v: unknown): Obj {
  return v && typeof v === 'object' && !Array.isArray(v) ? (v as Obj) : {}
}
function arr(v: unknown): unknown[] {
  return Array.isArray(v) ? v : []
}
function str(v: unknown): string {
  return typeof v === 'string' ? visible(v) : ''
}
function strs(v: unknown): string[] {
  return arr(v).map(str).filter(x => x !== '')
}

// A time of the engine in milliseconds since the epoch; 0 for none.
function time(v: unknown): number {
  const at = typeof v === 'string' ? Date.parse(v) : NaN
  return Number.isFinite(at) ? at : 0
}

export const EMPTY_CLEANUP: FactoryPanelCleanup = { entries: [], nobodys: [] }

// What `bf status --json` says on its own. With no intent chosen the engine names none, and the
// rest of the object is empty.
export function parseStatus(json: unknown): FactoryPanelStanding {
  const s = obj(json)
  const gates: FactoryPanelGate[] = arr(s.gates).map(g => {
    const o = obj(g)
    return {
      name: str(o.name),
      pageLinked: o.page_linked === true,
      approved: o.approved === true,
      notCounted: str(o.outdated) !== '' || o.moved === true,
      turnedDown: str(o.turned_down) !== '',
      answeredLater: o.answered_later === true,
      page: str(o.page),
    }
  })
  return {
    space: str(s.space),
    intent: str(s.intent),
    events: typeof s.events === 'number' ? s.events : 0,
    progress: str(s.progress),
    plain: str(s.progress_plain),
    texts: str(s.texts),
    waiting: strs(s.waiting),
    checklist: strs(s.checklist),
    gates: gates.filter(g => g.name !== ''),
    finished: s.finished === true,
    checked: s.checked !== false,
    notes: arr(obj(s.notes).entries).map(n => ({ id: str(obj(n).id), sentence: str(obj(n).sentence) })),
  }
}

// A name with no text is a line that somebody wrote, and it is shown.
function isSaid([name, text]: [string, string]): boolean {
  return name !== '' || text !== ''
}

function item(json: unknown): FactoryPanelItem {
  const o = obj(json)
  const parts: [string, string][] = arr(o.parts).map(p => [str(arr(p)[0]), str(arr(p)[1])])
  return {
    id: str(o.id),
    kind: str(o.kind),
    sentence: str(o.sentence),
    parts: parts.filter(isSaid),
    waitsForYou: o.waits_for_you === true,
    asWritten: o.as_written === true,
  }
}

// The glossary beside the ledger; empty from an engine that prints none.
export function parseNames(json: unknown): FactoryPanelNames {
  const out: FactoryPanelNames = {}
  for (const [id, of] of Object.entries(obj(obj(obj(obj(json).engine).glossary).ids))) {
    const terms = [of, ...arr(obj(of).also)].map(x => ({ label: str(obj(x).label) || str(obj(x).kind), title: str(obj(x).title) }))
    out[id] = terms.filter(x => x.title !== '')
  }
  // The engine gives an entry of its own the id `list.P-1` when a promise has the id P-1 too. A sentence names both as P-1,
  // and only its words say which of them it means, so the id gets no line here: it could be about the other one.
  for (const id of Object.keys(out).filter(x => x.startsWith('list.'))) {
    delete out[id.slice('list.'.length)]
    delete out[id]
  }
  return out
}

// A ledger or a state file as the engine read it. `stamp` holds its time, which stands beside the ledger and in a state.
function note(json: unknown, stamp: unknown): FactoryPanelNote {
  const l = obj(json)
  const head: [string, string][] = arr(l.head).map(h => [str(arr(h)[0]), str(arr(h)[1])])
  return {
    title: str(l.title),
    head: head.filter(isSaid),
    waits: arr(l.waiting_for_you).map(item),
    sections: arr(l.sections).map(s => ({
      name: str(obj(s).name),
      draw: str(obj(s).draw),
      groups: arr(obj(s).groups).map(g => ({ name: str(obj(g).name), items: arr(obj(g).items).map(item) })),
    })),
    written: time(obj(stamp).written),
    workedAfter: obj(stamp).worked_after === true,
    fault: str(l.fault),
  }
}

// The ledger file's view; null while no ledger file is there.
export function parseLedger(json: unknown): FactoryPanelNote | null {
  return Array.isArray(obj(json).sections) ? note(json, obj(json).ledger) : null
}

function state(json: unknown): FactoryPanelNote | null {
  return json !== null && typeof json === 'object' ? note(json, json) : null
}

export function parseJobs(json: unknown): FactoryPanelJob[] {
  const jobs = arr(obj(json).jobs).map(j => {
    const o = obj(j)
    const back = obj(o.handback)
    return {
      name: str(o.name),
      title: str(o.title) || str(o.name),
      isOpen: o.open !== false,
      who: str(o.for),
      branch: str(o.branch),
      waits: str(o.waits),
      read: time(o.read),
      handback: o.handback ? { state: str(back.state), at: time(back.at), waits: str(back.waits) } : null,
      state: state(o.state),
    }
  })
  return jobs.filter(j => j.name !== '')
}

// What stands beside the ledger in its read: the jobs, the last runs, and what the session of this panel works on.
function beside(json: unknown): Pick<FactoryPanelModel, 'jobs' | 'strays' | 'checks' | 'here'> {
  const o = obj(json)
  const checks: FactoryPanelCheck[] = arr(o.checks).map(c => ({ name: str(obj(c).name), passed: obj(c).passed === true, at: time(obj(c).at) }))
  const strays = arr(o.states_without_job).flatMap(s => {
    const of = state(obj(s).state)
    return of === null ? [] : [{ name: str(obj(s).name), state: of }]
  })
  const here = obj(o.session)
  return { jobs: parseJobs(json), strays, checks: checks.filter(c => c.name !== ''), here: { job: str(here.job), isOwn: here.own === true } }
}

function size(json: unknown): FactoryPanelCleanupEntry['size'] {
  const o = obj(json)
  return typeof o.bytes === 'number' ? { bytes: o.bytes, partial: o.partial === true } : null
}

export function parseCleanup(json: unknown): FactoryPanelCleanup {
  const c = obj(json)
  const entries: FactoryPanelCleanupEntry[] = arr(c.entries).map(e => {
    const o = obj(e)
    return {
      key: str(o.key),
      kind: str(o.kind),
      target: str(o.target),
      why: str(o.why),
      state: str(o.state),
      staysWhy: str(o.stays_why),
      present: typeof o.present === 'boolean' ? o.present : null,
      size: size(o.size),
      elsewhere: str(o.elsewhere),
      who: str(o.who),
      sealed: o.sealed !== false,
    }
  })
  return { entries: entries.filter(e => e.key !== ''), nobodys: strs(c.nobodys) }
}

// The version in `bf --version --json`.
export function parseVersion(json: unknown): string {
  return str(obj(json).version)
}

export type RawReads = { status: unknown; progress: unknown; waiting: unknown; ledger: unknown; cleanup: unknown }

// The five reads joined; a read that gave nothing is null. The progress line and what waits come from their own reads,
// and from the status when those gave nothing.
export function buildModel(raw: RawReads): FactoryPanelModel {
  const standing = parseStatus(raw.status)
  return {
    ...standing,
    progress: str(obj(raw.progress).line) || standing.progress,
    waiting: Array.isArray(obj(raw.waiting).waiting) ? strs(obj(raw.waiting).waiting) : standing.waiting,
    ledger: parseLedger(raw.ledger),
    ...beside(raw.ledger),
    openIntents: [],
    cleanup: parseCleanup(raw.cleanup),
    names: parseNames(raw.ledger),
  }
}

// The model of a session that chose no intent: there is no ledger and no cleanup list to read.
export function bareModel(status: unknown): FactoryPanelModel {
  const open = arr(obj(status).intents).map(i => ({ space: str(obj(i).space), intent: str(obj(i).intent), state: str(obj(i).state) }))
  return { ...parseStatus(status), ledger: null, ...beside(null), openIntents: open.filter(i => i.intent !== ''), cleanup: EMPTY_CLEANUP, names: {} }
}
