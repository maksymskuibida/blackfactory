import type {
  FactoryPanelCleanup,
  FactoryPanelCleanupEntry,
  FactoryPanelGate,
  FactoryPanelItem,
  FactoryPanelLedger,
  FactoryPanelModel,
  FactoryPanelNames,
  FactoryPanelStanding,
} from '../types'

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
  return typeof v === 'string' ? v : ''
}
function strs(v: unknown): string[] {
  return arr(v).filter((x): x is string => typeof x === 'string' && x !== '')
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
    }
  })
  return {
    space: str(s.space),
    intent: str(s.intent),
    events: typeof s.events === 'number' ? s.events : 0,
    progress: str(s.progress),
    waiting: strs(s.waiting),
    checklist: strs(s.checklist),
    gates: gates.filter(g => g.name !== ''),
    finished: s.finished === true,
    checked: s.checked !== false,
    notes: arr(obj(s.notes).entries).map(n => ({ id: str(obj(n).id), sentence: str(obj(n).sentence) })),
  }
}

function item(json: unknown): FactoryPanelItem {
  const o = obj(json)
  const parts: [string, string][] = arr(o.parts).map(p => [str(arr(p)[0]), str(arr(p)[1])])
  return { id: str(o.id), kind: str(o.kind), sentence: str(o.sentence), parts: parts.filter(p => p[1] !== '') }
}

// The glossary beside the ledger; empty from an engine that prints none.
export function parseNames(json: unknown): FactoryPanelNames {
  const out: FactoryPanelNames = {}
  for (const [id, of] of Object.entries(obj(obj(obj(obj(json).engine).glossary).ids))) {
    const terms = [of, ...arr(obj(of).also)].map(x => ({ label: str(obj(x).label) || str(obj(x).kind), title: str(obj(x).title) }))
    out[id] = terms.filter(x => x.title !== '')
  }
  return out
}

// The ledger file's view; null while no ledger file is there.
export function parseLedger(json: unknown): FactoryPanelLedger | null {
  const l = obj(json)
  if (!Array.isArray(l.sections)) return null
  return {
    title: str(l.title),
    waits: l.waiting_for_you === undefined ? [] : arr(l.waiting_for_you).map(item),
    sections: l.sections.map(s => ({
      name: str(obj(s).name),
      groups: arr(obj(s).groups).map(g => ({ name: str(obj(g).name), items: arr(obj(g).items).map(item) })),
    })),
  }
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
    cleanup: parseCleanup(raw.cleanup),
    names: parseNames(raw.ledger),
  }
}

// The model of a session that chose no intent: there is no ledger and no cleanup list to read.
export function bareModel(status: unknown): FactoryPanelModel {
  return { ...parseStatus(status), ledger: null, cleanup: EMPTY_CLEANUP, names: {} }
}
