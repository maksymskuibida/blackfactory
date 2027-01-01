// The one list of what the panel runs. Every command is an argument list for the engine,
// run with no shell. The panel runs nothing else, reads no file and writes none.

export const READS = {
  status: ['status', '--json'],
  progress: ['progress', '--json'],
  waiting: ['waiting', '--json'],
  ledger: ['ledger', '--json'],
  cleanup: ['cleanup', 'list', '--no-size', '--json'],
  // The engine's own version: run only when the engine does not know one of the commands above.
  version: ['--version', '--json'],
  // Measures sizes on disk: run when the person opens the Cleanup tab, never on a poll.
  cleanupSizes: ['cleanup', 'list', '--json'],
} as const

// Whether an argument list (without the engine's name) is one of the reads above.
export function isRead(args: readonly string[]): boolean {
  return Object.values(READS).some(fixed => same(args, fixed))
}

function same(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((x, i) => x === b[i])
}

// The engine's name is a bare command or a path: no spaces, quotes or shell characters.
export function isEngineName(bf: string): boolean {
  return /^[A-Za-z0-9_./~+-]{1,200}$/.test(bf)
}

export function argv(bf: string, args: readonly string[]): string[] {
  return [bf, ...args]
}
