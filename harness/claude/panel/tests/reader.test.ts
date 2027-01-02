import { expect, test } from 'claude-code/testing'

import { NOT_A_FACTORY_ANSWER, UNKNOWN_COMMAND_ANSWER, answer, full, noIntent } from '../fixtures/factory'
import { createReader, ReadRefused } from '../src/reader'
import { READS, isRead } from '../src/reads'
import { createRefresh, EMPTY_DATA } from '../src/refresh'
import { VERSION, isOlder } from '../src/version'
import type { FactoryPanelData } from '../types'

test('the reader refuses any argument list that is not in reads.ts', async () => {
  const seen: string[][] = []
  const reader = createReader(async argv => {
    seen.push(argv)
    return { exitCode: 0, stdout: '{}', stderr: '' }
  }, 'bf')
  const refused = [
    ['next'],
    ['next', '--json'],
    ['status'],
    ['status', '--json'],
    ['status', '--json', '--extra'],
    ['record', 'list', '--json'],
    ['view', 'index', '--json'],
    ['ledger'],
    ['cleanup', 'add', 'worktree', 'x'],
    ['cleanup', 'done', 'C-1', '--json'],
    ['cleanup', 'stays', 'C-1', '--json'],
    ['cleanup', 'list'],
    ['gate', 'approve', 'design'],
    [],
  ]
  for (const args of refused) {
    expect(isRead(args)).toBe(false)
    let thrown: unknown = null
    try {
      await reader.read(args)
    } catch (err) {
      thrown = err
    }
    expect(thrown instanceof ReadRefused).toBe(true)
  }
  expect(seen.length).toBe(0)
  for (const args of Object.values(READS)) {
    expect(isRead(args)).toBe(true)
    const r = await reader.read(args)
    expect(r.ok).toBe(true)
  }
  expect(seen.map(a => a.join(' '))).toEqual([
    'bf status --json --panel',
    'bf progress --json --panel',
    'bf waiting --json --panel',
    'bf ledger --json --panel',
    'bf cleanup list --no-size --json --panel',
    'bf --version --json',
    'bf cleanup list --json --panel',
  ])
})

test('the reader says which failure it is', async () => {
  const none = await createReader(async () => NOT_A_FACTORY_ANSWER, 'bf').read(READS.status)
  expect(none.ok).toBe(false)
  if (!none.ok) expect(none.reason).toBe('not-factory')

  const missing = await createReader(async () => {
    throw new Error('spawn bf ENOENT')
  }, 'bf').read(READS.status)
  if (!missing.ok) {
    expect(missing.reason).toBe('no-engine')
    expect(missing.message).toBe('spawn bf ENOENT')
  } else expect(missing.ok).toBe(false)

  const refusal = await createReader(
    async () => ({ exitCode: 2, stdout: JSON.stringify({ refused: 'read the log', because: 'the chain is broken' }), stderr: '' }),
    'bf',
  ).read(READS.status)
  if (!refusal.ok) {
    expect(refusal.reason).toBe('failed')
    expect(refusal.message).toBe('the chain is broken')
  } else expect(refusal.ok).toBe(false)

  const odd = await createReader(async () => ({ exitCode: 0, stdout: 'not json', stderr: '' }), 'bf').read(READS.status)
  expect(odd.ok).toBe(false)

  const badName = await createReader(async () => ({ exitCode: 0, stdout: '{}', stderr: '' }), 'bf; rm').read(READS.status)
  expect(badName.ok).toBe(false)
})

function harness(scenario = full()) {
  let data: FactoryPanelData = { ...EMPTY_DATA }
  let clock = 1000
  const calls: string[] = []
  let fail = false
  let failLedger = false
  let unknown: string[] = []
  let version = VERSION
  const refresh = createRefresh({
    run: async argv => {
      calls.push(argv.slice(1).join(' '))
      if (fail || (failLedger && argv[1] === 'ledger')) return { exitCode: 1, stdout: '', stderr: 'the engine broke' }
      if (unknown.includes(argv[1]!)) return UNKNOWN_COMMAND_ANSWER
      if (argv[1] === '--version') return { exitCode: 0, stdout: JSON.stringify({ version }), stderr: '' }
      return answer(scenario, argv)
    },
    now: async () => clock,
    bf: () => 'bf',
    sessionId: async () => 'one',
    data: {
      get: async () => data,
      update: async fn => {
        data = fn(data)
      },
    },
  })
  return {
    refresh,
    calls,
    scenario,
    get data() {
      return data
    },
    tick(ms: number) {
      clock += ms
    },
    failing(v: boolean) {
      fail = v
    },
    older(commands: string[], v: string) {
      unknown = commands
      version = v
    },
    failingLedger(v: boolean) {
      failLedger = v
    },
  }
}

const ALL = ['status --json --panel', 'progress --json --panel', 'waiting --json --panel', 'ledger --json --panel', 'cleanup list --no-size --json --panel']

test('a poll whose read of the ledger fails shows the error and keeps the last good view', async () => {
  const h = harness()
  await h.refresh.full()
  const readAt = h.data.readAt
  h.tick(5000)
  h.failingLedger(true)
  h.scenario.status = { ...h.scenario.status, events: 121 }
  expect(await h.refresh.poll()).toBe('failed')
  expect(h.data.failed).toBe(true)
  expect(h.data.error).toBe('the engine broke')
  expect(h.data.readAt).toBe(readAt)
  expect(h.data.model?.ledger?.title).toBe('Where the work stands')
  h.failingLedger(false)
  expect(await h.refresh.poll()).toBe('read')
  expect(h.data.failed).toBe(false)
  expect(h.data.error).toBe('')
})

test('one part that fails at the first read leaves the others, and is not taken for empty', async () => {
  const h = harness()
  h.failingLedger(true)
  expect(await h.refresh.full()).toBe('failed')
  expect(h.data.error).toBe('the engine broke')
  expect(h.data.model?.intent).toBe('first')
  expect(h.data.model?.cleanup.nobodys).toEqual(['/work/forgotten'])
  expect(h.data.unread).toEqual(['ledger'])
  h.failingLedger(false)
  await h.refresh.full()
  expect(h.data.unread).toEqual([])
})

test('each command an older engine lacks empties its own part alone', async () => {
  for (const command of ['progress', 'waiting', 'ledger', 'cleanup']) {
    const h = harness()
    h.older([command], '0.0.9')
    expect(await h.refresh.full()).toBe('read')
    expect(h.data.failed).toBe(false)
    expect(h.data.olderEngine).toBe('0.0.9')
    // The status holds the progress line and what waits too.
    expect(h.data.model?.progress).not.toBe('')
    expect(h.data.model?.waiting.length).toBe(2)
    expect(h.data.unread).toEqual(command === 'ledger' || command === 'cleanup' ? [command] : [])
    expect(h.data.model?.ledger === null).toBe(command === 'ledger')
    expect(h.data.model?.cleanup.entries.length === 0).toBe(command === 'cleanup')
    // A quiet poll keeps the line, and runs the status alone.
    h.calls.length = 0
    expect(await h.refresh.poll()).toBe('unchanged')
    expect(h.calls).toEqual(['status --json --panel'])
    expect(h.data.olderEngine).toBe('0.0.9')
    // The sizes of a list that this engine lacks are not asked for.
    if (command === 'cleanup') {
      await h.refresh.sizes()
      expect(h.data.failed).toBe(false)
    }
  }
})

test('a command that an engine of the same version lacks is an error, not an older engine', async () => {
  const h = harness()
  h.older(['ledger'], VERSION)
  expect(await h.refresh.full()).toBe('failed')
  expect(h.data.olderEngine).toBe('')
  expect(h.data.error).toBe('there is no such command')
})

test('versions are compared number by number', () => {
  expect(isOlder('0.1.9', '0.1.10')).toBe(true)
  expect(isOlder('0.1.10', '0.1.9')).toBe(false)
  expect(isOlder('0.9.9', '1.0.0')).toBe(true)
  expect(isOlder('0.1.8', '0.1.8')).toBe(false)
  expect(isOlder('', '0.1.8')).toBe(false)
})

test('a full read runs the five reads and builds the model', async () => {
  const h = harness()
  expect(await h.refresh.full()).toBe('read')
  expect(h.calls).toEqual(ALL)
  expect(h.data.phase).toBe('ready')
  expect(h.data.folder).toBe('factory')
  expect(h.data.model?.intent).toBe('first')
  expect(h.data.model?.cleanup.nobodys).toEqual(['/work/forgotten'])
  expect(h.data.readAt).toBe(1000)
})

test('a poll reads the rest only when the event count or what waits changed', async () => {
  const h = harness()
  await h.refresh.full()
  h.calls.length = 0
  h.tick(5000)
  h.scenario.status = { ...h.scenario.status, checklist: ['One thing is left.'] }
  expect(await h.refresh.poll()).toBe('unchanged')
  expect(h.calls).toEqual(['status --json --panel'])
  expect(h.data.readAt).toBe(6000)
  // The status is fresh: its lines follow even with the count the same.
  expect(h.data.model?.checklist).toEqual(['One thing is left.'])
  expect(h.data.model?.ledger?.title).toBe('Where the work stands')
  h.scenario.status = { ...h.scenario.status, events: 121 }
  h.calls.length = 0
  expect(await h.refresh.poll()).toBe('read')
  expect(h.calls).toEqual(ALL)
  expect(h.data.model?.events).toBe(121)
  h.scenario.status = { ...h.scenario.status, waiting: [] }
  h.calls.length = 0
  expect(await h.refresh.poll()).toBe('read')
  expect(h.calls).toEqual(ALL)
})

test('with no intent chosen only the status is read, until one is chosen', async () => {
  const h = harness(noIntent())
  expect(await h.refresh.full()).toBe('read')
  expect(h.calls).toEqual(['status --json --panel'])
  expect(h.data.failed).toBe(false)
  expect(h.data.model?.intent).toBe('')
  await h.refresh.sizes()
  expect(h.calls).toEqual(['status --json --panel'])
  h.scenario.status = full().status
  h.scenario.ledger = full().ledger
  h.scenario.cleanup = full().cleanup
  h.calls.length = 0
  expect(await h.refresh.poll()).toBe('read')
  expect(h.calls).toEqual(ALL)
})

test('a failed read keeps the last good model and carries the engine message', async () => {
  const h = harness()
  await h.refresh.full()
  h.failing(true)
  expect(await h.refresh.full()).toBe('failed')
  expect(h.data.failed).toBe(true)
  expect(h.data.error).toBe('the engine broke')
  expect(h.data.model?.intent).toBe('first')
  h.failing(false)
  expect(await h.refresh.full()).toBe('read')
  expect(h.data.failed).toBe(false)
  expect(h.data.error).toBe('')
})

test('a folder that is no factory and a missing engine are told apart', async () => {
  let data: FactoryPanelData = { ...EMPTY_DATA }
  const ports = (run: (argv: string[]) => Promise<{ exitCode: number; stdout: string; stderr: string }>) => ({
    run,
    now: async () => 5,
    bf: () => 'bf',
    sessionId: async () => 'one',
    data: {
      get: async () => data,
      update: async (fn: (d: FactoryPanelData) => FactoryPanelData) => {
        data = fn(data)
      },
    },
  })
  await createRefresh(ports(async () => NOT_A_FACTORY_ANSWER)).full()
  expect(data.folder).toBe('not-factory')
  expect(data.model).toBe(null)
  data = { ...EMPTY_DATA }
  await createRefresh(
    ports(async () => {
      throw new Error('not found')
    }),
  ).full()
  expect(data.folder).toBe('no-engine')
  expect(data.engine).toBe('bf')
  expect(data.error).toBe('not found')
})

test('a read that rejects after a good read keeps the last good view', async () => {
  let data: FactoryPanelData = { ...EMPTY_DATA }
  let reject = false
  const scenario = full()
  const refresh = createRefresh({
    run: async argv => {
      if (reject) throw new Error('timed out after 20000 ms')
      return answer(scenario, argv)
    },
    now: async () => 9,
    bf: () => 'bf',
    sessionId: async () => 'one',
    data: {
      get: async () => data,
      update: async (fn: (d: FactoryPanelData) => FactoryPanelData) => {
        data = fn(data)
      },
    },
  })
  expect(await refresh.full()).toBe('read')
  reject = true
  expect(await refresh.full()).toBe('failed')
  expect(data.folder).toBe('factory')
  expect(data.failed).toBe(true)
  expect(data.error).toBe('timed out after 20000 ms')
  expect(data.model?.intent).toBe('first')

  // Even a start failure after a good read leaves the last good view in place.
  reject = false
  await refresh.full()
  const gone = createRefresh({
    run: async () => {
      throw new Error('spawn bf ENOENT')
    },
    now: async () => 9,
    bf: () => 'bf',
    sessionId: async () => 'one',
    data: {
      get: async () => data,
      update: async (fn: (d: FactoryPanelData) => FactoryPanelData) => {
        data = fn(data)
      },
    },
  })
  await gone.full()
  expect(data.folder).toBe('factory')
  expect(data.model?.intent).toBe('first')
})

test('a read that times out is a failed read, not a missing engine', async () => {
  const out = await createReader(async () => {
    throw new Error('command timed out')
  }, 'bf').read(READS.status)
  expect(out.ok).toBe(false)
  if (!out.ok) expect(out.reason).toBe('failed')
})
