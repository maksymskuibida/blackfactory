// Invented factories for the tests: what the engine's read commands print. Each scenario is plain
// data with the shapes of the real commands; `answer` maps an argument list to what the engine prints.

type Obj = Record<string, unknown>

export type Scenario = {
  // `bf status --json`. Its `progress` and `waiting` are what the two reads of those names print too.
  status: Obj
  // `bf ledger --json` without the engine part.
  ledger: Obj
  // `bf cleanup list --no-size --json`.
  cleanup: Obj
}

export function item(id: string, sentence: string, parts: [string, string][] = [], kind = 'task'): Obj {
  return { id, kind, sentence, waits_for_you: parts.some(p => p[0] === 'waits' && p[1] === 'you'), parts, line: 1 }
}

export function entry(key: string, over: Obj = {}): Obj {
  return {
    key,
    kind: 'worktree',
    target: `/work/${key.toLowerCase()}`,
    why: 'A place to try a change.',
    state: 'left',
    stays_why: '',
    present: true,
    size: null,
    who: 's1',
    sealed: true,
    ...over,
  }
}

// A design gate that waits, one thing left to clean up and no ledger file.
export function waitsOnGate(): Scenario {
  return {
    status: {
      space: 'default',
      intent: 'first',
      events: 40,
      progress: 'design open · clean 1',
      waiting: ['The gate design waits for your approval.'],
      checklist: ['On the cleanup list, not yet gone and not marked as staying: C-1 (worktree /work/c-1).'],
      open: [],
      notes: { count: 0, entries: [] },
      gates: [{ name: 'design', page_linked: true, approved: false }],
      design_approved: false,
      final_approved: false,
      absent: false,
      finished: false,
      ignored_events: [],
    },
    ledger: {},
    cleanup: { entries: [entry('C-1')], nobodys: [], ignored: [] },
  }
}

// Nothing waits and nothing is left.
export function quiet(): Scenario {
  const s = waitsOnGate()
  s.status = { ...s.status, progress: 'design ✓', waiting: [], checklist: [], gates: [{ name: 'design', page_linked: true, approved: true }] }
  s.cleanup = { entries: [], nobodys: [], ignored: [] }
  return s
}

// A ledger with items that wait, and a cleanup list with every state and a worktree of nobody's.
export function full(): Scenario {
  const s = waitsOnGate()
  s.status = {
    ...s.status,
    events: 120,
    progress: 'design ✓ · 2 open · verify stale · clean 1',
    waiting: ['The gate final waits for your approval.', 'L-1: Pick a name.'],
    checklist: ['The last verification is out of date.', 'D-2: Kept the list in one file.'],
    gates: [
      { name: 'design', page_linked: true, approved: true },
      { name: 'final', page_linked: false, approved: false },
    ],
  }
  const waits = item('L-1', 'Pick a name.', [['waits', 'you'], ['why', 'The page needs one. See D-64.']])
  s.ledger = {
    contract: 'ledger/1',
    engine: {
      glossary: {
        contract: 'glossary/1',
        ids: {
          'D-6': { kind: 'decision', label: 'Decision', title: 'Another one.' },
          'U-7': { kind: 'unit', label: 'Unit', title: 'The export.' },
          'U-8': { kind: 'unit', label: 'Unit', title: 'The import.' },
          'D-64': { kind: 'decision', label: 'Decision', title: 'Bookings are kept for a year.' },
        },
      },
    },
    title: 'Where the work stands',
    waiting_for_you: [waits],
    sections: [
      { name: 'Now', groups: [{ name: '', items: [waits, item('L-2', 'Write the test.')] }, { name: 'Build', items: [item('L-3', 'Wire the list.')] }] },
      { name: 'Later', groups: [{ name: '', items: [item('L-4', 'Add a second list.', [], 'idea')] }] },
    ],
  }
  s.cleanup = {
    entries: [
      entry('C-1', { why: 'A place to try U-8.' }),
      entry('C-2', { kind: 'build', state: 'done', present: false }),
      entry('C-3', { kind: 'copy', state: 'stays', stays_why: 'The human still reads it.' }),
      entry('from-ab', { kind: 'other', target: 'a test account', present: null, sealed: false, who: 'cloud' }),
    ],
    nobodys: ['/work/forgotten'],
    ignored: [],
  }
  return s
}

// A finished intent.
export function finished(): Scenario {
  const s = quiet()
  s.status = { ...s.status, progress: 'finished', finished: true, design_approved: true, final_approved: true }
  return s
}

// A session that chose no intent: the engine names none and refuses the reads of one.
export function noIntent(): Scenario {
  return {
    status: {
      space: null,
      intent: null,
      state: 'none-chosen',
      intents: [{ space: 'default', intent: 'first', state: '~ design', current: false }],
      open_intents: [{ space: 'default', intent: 'first' }],
    },
    ledger: {},
    cleanup: {},
  }
}

// The states the frames run draws when it has no captures.
export function frameStates(): Record<string, Scenario> {
  return { 'gate-waits': waitsOnGate(), quiet: quiet(), full: full(), finished: finished(), 'no-intent': noIntent() }
}

export type Answer = { exitCode: number; stdout: string; stderr: string }

// The sizes `bf cleanup list --json` adds for paths that are still there.
function measured(cleanup: Obj): Obj {
  const entries = ((cleanup.entries as Obj[] | undefined) ?? []).map(e =>
    e.present === true && e.state !== 'stays' ? { ...e, size: { bytes: 34_000_000, files: 12, partial: false } } : e,
  )
  return { ...cleanup, entries }
}

export function answer(s: Scenario, argv: readonly string[]): Answer {
  const args = argv.slice(1).join(' ')
  const ok = (v: unknown): Answer => ({ exitCode: 0, stdout: JSON.stringify(v), stderr: '' })
  const where = { space: s.status.space, intent: s.status.intent }
  if (args === 'status --json') return ok(s.status)
  if (args === 'progress --json') return ok({ ...where, line: s.status.progress ?? '' })
  if (args === 'waiting --json') return ok({ ...where, waiting: s.status.waiting ?? [] })
  if (s.status.intent === null) return { exitCode: 2, stdout: JSON.stringify({ refused: 'read', because: 'no intent' }), stderr: '' }
  if (args === 'ledger --json') return ok({ ...where, engine: {}, ...s.ledger })
  if (args === 'cleanup list --no-size --json') return ok({ ...where, ...s.cleanup })
  if (args === 'cleanup list --json') return ok({ ...where, ...measured(s.cleanup) })
  return { exitCode: 1, stdout: '', stderr: `unexpected: ${args}` }
}

export const NOT_A_FACTORY_ANSWER: Answer = {
  exitCode: 2,
  stdout: JSON.stringify({
    ok: false,
    refused: 'use a Black Factory project here',
    because: 'no `factory/config.toml` was found in this folder or any folder above it',
    do_this: ['Change into the project folder.'],
  }),
  stderr: '',
}

// What an engine says of a command that it does not have.
export const UNKNOWN_COMMAND_ANSWER: Answer = {
  exitCode: 2,
  stdout: JSON.stringify({ ok: false, refused: 'run this command', because: 'there is no such command' }),
  stderr: '',
}
