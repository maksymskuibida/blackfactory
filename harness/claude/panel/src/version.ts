// The panel's version: the engine's own, as in Cargo.toml and .claude-plugin/plugin.json (a test checks all three).
export const VERSION = '0.1.10'

// Whether a version `1.2.3` comes before another. A text that is no version is not older.
export function isOlder(found: string, than: string): boolean {
  const numbers = (v: string) => /^(\d+)\.(\d+)\.(\d+)/.exec(v)?.slice(1).map(Number)
  const a = numbers(found)
  const b = numbers(than)
  if (!a || !b) return false
  const at = a.findIndex((n, i) => n !== b[i])
  return at >= 0 && a[at]! < b[at]!
}
