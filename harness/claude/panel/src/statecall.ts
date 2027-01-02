// Which tool calls of a session say where its work stands: one that wrote the ledger or a state file with a file tool, and
// one that asked the engine for it. A phone draws no pane, so the card stands under the last of them.

// The ledger of an intent, or the state file of a job, which is a plain name in the folder `states`.
const FILES = /(^|[\\/])(ledger\.md|states[\\/][\w-]+)$/

// `bf` by its name or by a path, at the start of a command or after another one, and one of the commands that show it.
const ASKS = /(^|[\s;&|(])([\w./~-]*\/)?bf\s+(ledger|status|progress)(?![\w-])/

export function isStateCall(tool: string, input: unknown): boolean {
  const of = (input && typeof input === 'object' ? input : {}) as Record<string, unknown>
  if (tool === 'Bash') return typeof of.command === 'string' && ASKS.test(of.command)
  return (tool === 'Edit' || tool === 'Write') && typeof of.file_path === 'string' && FILES.test(of.file_path)
}
