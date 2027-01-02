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
      texts: 'd1',
      progress: 'design open · clean 1',
      waiting: ['The gate design waits for your approval.'],
      checklist: ['On the cleanup list, not yet gone and not marked as staying: C-1 (worktree /work/c-1).'],
      open: [],
      notes: { count: 0, entries: [] },
      gates: [{ name: 'design', page_linked: true, approved: false, page: 'https://example.org/design' }],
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

// The time at which the clock of the tests starts, and a time before it as the engine writes one.
export const NOW = Date.parse('2026-05-12T14:30:00Z')
export function before(minutes: number): string {
  return new Date(NOW - minutes * 60_000).toISOString()
}

// A ledger or a state file as the engine reads it.
export function note(title: string, head: [string, string][], sections: Obj[] = []): Obj {
  const items = sections.flatMap(s => (s.groups as Obj[]).flatMap(g => g.items as Obj[]))
  return { contract: 'ledger/1', title, head, waiting_for_you: items.filter(i => i.waits_for_you === true), sections }
}

export function section(name: string, items: Obj[], draw = ''): Obj {
  return { name, draw, groups: [{ name: '', items }] }
}

// A build with several sessions: one at work, one handed back, one with old news and one that nobody took.
export function several(): Scenario {
  const s = waitsOnGate()
  const job = (name: string, title: string, over: Obj = {}): Obj => ({ name, title, for: null, branch: null, waits: null, open: true, read: null, handback: null, state: null, ...over })
  const question = item('', 'How long is a seat held when nobody comes?', [
    ['waits', 'you'],
    ['', 'my pick: 15 minutes, as the desk does it today'],
    ['link', 'https://example.org/questions answer on the page'],
  ], '')
  s.status = {
    ...s.status,
    intent: 'seat-booking',
    events: 300,
    texts: 'a1',
    progress: 'design ✓ · 2 open · clean 3',
    progress_plain: 'design approved, 2 things left, not verified yet, 3 to clean up',
    waiting: ['How long is a seat held when nobody comes?'],
    checklist: ['The last verification is missing.', 'The job sign-in is handed back and still open.'],
    gates: [{ name: 'design', page_linked: true, approved: true, page: 'https://example.org/design' }],
  }
  s.ledger = {
    ...note(
      'Seat booking for the reading room',
      [['now', 'Reading the sign-in work before it lands'], ['next', 'Put the seat map and the sign-in together'], ['progress', '3 of 7']],
      [
        section('Build', [
          item('S-1', 'Visitors see which seats are free.', [['state', 'running'], ['who', 'seat-map'], ['progress', '2 of 3']], 'step'),
          item('S-2', 'Visitors sign in with their library card.', [['state', 'waiting for a reader'], ['who', 'sign-in'], ['link', 'https://example.org/pulls/12 the change']], 'step'),
          item('S-3', 'A reminder goes out one hour before.', [['state', 'blocked'], ['who', 'reminders'], ['since', '11:20'], ['why', 'The test mail server refuses every message.']], 'step'),
          item('S-4', 'The librarian can close a room for a day.', [['state', 'planned']], 'step'),
        ]),
        section('For you', [question]),
        section('Done', [item('', 'The data model for rooms and seats.', [['state', 'done']], ''), item('', 'The import of the old bookings.', [['state', 'done, 2 rows skipped'], ['tone', 'waiting']], '')], 'folded'),
      ],
    ),
    ledger: { written: before(6), worked_after: false },
    jobs: [
      job('print', 'The printed day list'),
      job('reminders', 'Reminders by mail', {
        read: before(240),
        state: { ...note('Reminders by mail', [['now', 'Looking for why the test mail server refuses'], ['state', 'blocked']]), written: before(180), worked_after: true },
      }),
      job('seat-map', 'The seat map', {
        for: 'a builder',
        branch: 'seat-map',
        read: before(50),
        state: {
          ...note('The seat map', [['now', 'Drawing the second floor'], ['next', 'Try the map on a small phone'], ['progress', '2 of 3']], [
            section('', [item('', 'The ground floor and the first floor work.', [['state', 'done']], ''), item('', 'The lift hides two seats on a narrow screen.', [['state', 'open']], '')]),
          ]),
          written: before(4),
          worked_after: false,
        },
      }),
      job('sign-in', 'Sign in with the library card', { handback: { state: 'done', at: before(40), waits: 'a reader' } }),
      job('model', 'The data model', { open: false, handback: { state: 'done', at: before(600), waits: null } }),
    ],
    states_without_job: [],
    checks: [{ name: 'All tests', passed: true, at: before(25) }, { name: 'Style', passed: false, at: before(8) }],
    session: { job: null, own: true },
  }
  s.cleanup = { entries: [entry('C-1'), entry('C-2'), entry('C-3')], nobodys: [], ignored: [] }
  return s
}

// The same, seen by the session that works on the seat map.
export function asWorker(): Scenario {
  const s = several()
  s.ledger = { ...s.ledger, session: { job: 'seat-map', own: false } }
  return s
}

// A small fix: two plain sentences.
export function smallFix(): Scenario {
  const s = quiet()
  s.status = { ...s.status, intent: 'invoices', texts: 'b1', progress_plain: 'design approved' }
  s.ledger = {
    ...note('The invoice total is one cent off', [['now', 'Running the tests of the invoice page']], [
      section('', [item('', 'Tax was rounded for each line and not once for the sum.', [['state', 'fixed']], ''), item('', 'An invoice with 40 lines now gives the right total.', [['state', 'running']], '')]),
    ]),
    ledger: { written: before(1), worked_after: false },
    checks: [{ name: 'All tests', passed: true, at: before(120) }],
    session: { job: null, own: true },
  }
  return s
}

// Research without code. Two lines have no known form and stand as they were written.
export function research(): Scenario {
  const s = quiet()
  s.status = { ...s.status, intent: 'hall-heating', texts: 'c1', progress: 'design open', progress_plain: 'design not approved yet', gates: [], waiting: ['Q-4: Should the old boiler stay as a reserve?'] }
  const loose = { ...item('', 'The hall is used on three evenings a week, which decides most of this.', [], ''), as_written: true }
  s.ledger = {
    ...note('Which heating for the village hall', [['now', 'Comparing what the hall would cost to run per year'], ['next', 'Write the two pages for the council'], ['progress', '60%']], [
      section('', [loose]),
      section('Questions', [
        item('Q-1', 'Is the roof strong enough for solar panels?', [['state', 'answered'], ['answer', 'Yes, up to 20 kg for each square metre.'], ['link', 'https://example.org/roof the survey']], 'question'),
        item('Q-2', 'Does the grid connection allow a heat pump?', [['state', 'waiting for the grid company'], ['since', 'Monday']], 'question'),
        item('', 'Q-3 | Is the noise at night a problem for the neighbours', [], ''),
        item('Q-4', 'Should the old boiler stay as a reserve?', [['waits', 'you']], 'question'),
      ]),
      {
        name: 'What I found so far',
        groups: [
          { name: 'Heat pump', items: [item('', 'Cheapest to run, dearest to buy.', [['state', 'leading']], '')] },
          { name: 'Wood pellets', items: [item('', 'Needs a store room that the hall does not have.', [['state', 'dropped']], '')] },
        ],
      },
      section('Sources', [item('', 'The energy report of the hall.', [], ''), item('', 'Price lists of four makers.', [], ''), item('', 'A talk with the caretaker.', [], '')], 'folded'),
    ]),
    ledger: { written: before(20), worked_after: false },
    session: { job: null, own: true },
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
  return { 'gate-waits': waitsOnGate(), quiet: quiet(), full: full(), finished: finished(), 'no-intent': noIntent(), several: several(), worker: asWorker(), 'small-fix': smallFix(), research: research() }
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
  // Every read of the panel says whose it is, and an engine that does not know the word passes over it.
  const args = argv.slice(1).filter(a => a !== '--panel').join(' ')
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
