import { argv, isEngineName, isRead } from './reads'
import { visible } from './visible'

// The reader takes one port: how to run an argument list. Nothing else touches the host.
export type RunResult = { exitCode: number; stdout: string; stderr: string }
export type RunPort = (argv: string[]) => Promise<RunResult>

export type ReadFailure = {
  ok: false
  // not-factory: the folder holds no factory; no-engine: the command could not be run;
  // unknown: the engine has no such command, as an older one says;
  // failed: the engine answered with a refusal or something that is not JSON.
  reason: 'not-factory' | 'no-engine' | 'unknown' | 'failed'
  message: string
}
export type ReadSuccess = { ok: true; json: unknown }
export type ReadResult = ReadSuccess | ReadFailure

// What the engine says when the folder holds no factory (its own refusal).
export const NOT_A_FACTORY = 'use a Black Factory project here'

// What the engine says of a command it does not have.
export const NO_SUCH_COMMAND = 'there is no such command'

export class ReadRefused extends Error {
  constructor(args: readonly string[]) {
    super(`not a read of the panel: ${args.join(' ')}`)
  }
}

export function createReader(run: RunPort, bf: string) {
  async function read(args: readonly string[]): Promise<ReadResult> {
    if (!isRead(args)) throw new ReadRefused(args)
    if (!isEngineName(bf)) {
      return { ok: false, reason: 'no-engine', message: visible(bf) }
    }
    let out: RunResult
    try {
      out = await run(argv(bf, args))
    } catch (err) {
      // A command that started and then ran out of time is a failed read, not a missing engine.
      const message = errorText(err)
      const reason = /time(d)?[ -]?out/i.test(message) ? 'failed' : 'no-engine'
      return { ok: false, reason, message }
    }
    return classify(out)
  }
  return { read }
}

export type Reader = ReturnType<typeof createReader>

export function classify(out: RunResult): ReadResult {
  let json: unknown
  let parsed = false
  try {
    json = JSON.parse(out.stdout)
    parsed = true
  } catch {
    parsed = false
  }
  if (out.exitCode === 0 && parsed) return { ok: true, json }
  if (parsed && json && typeof json === 'object') {
    const refusal = json as Record<string, unknown>
    if (refusal.refused === NOT_A_FACTORY) {
      return { ok: false, reason: 'not-factory', message: text(refusal.because) }
    }
    const because = text(refusal.because)
    const refused = text(refusal.refused)
    const error = text(refusal.error)
    const reason = because === NO_SUCH_COMMAND ? 'unknown' : 'failed'
    return { ok: false, reason, message: because || refused || error || visible(out.stderr.trim()) }
  }
  const message = out.stderr.trim() || out.stdout.trim()
  return { ok: false, reason: 'failed', message: visible(message.slice(0, 400)) }
}

function text(v: unknown): string {
  return typeof v === 'string' ? visible(v) : ''
}

function errorText(err: unknown): string {
  return visible(err instanceof Error ? err.message : String(err))
}
