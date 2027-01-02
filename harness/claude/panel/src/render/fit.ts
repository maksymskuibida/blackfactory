import type { RenderChildren } from 'claude-code'

// What the app takes of one drawing. Past 20,000 nodes (elements and texts) it draws nothing of the pane, and past
// 100,000 characters it cuts the rest off, the foot and its buttons with it. It counts the texts, the labels, the
// address of a link and the key of a box. Both bounds are held a little under.
export const MOST_NODES = 18_000
export const MOST_TEXT = 90_000

// The numbers of rows that a list is tried with, from the longest, until the whole fits.
export const ROOMS = [300, 150, 80, 40, 20, 10, 5]

export function sizeOf(tree: RenderChildren): { nodes: number; text: number } {
  let nodes = 0
  let text = 0
  const walk = (x: unknown): void => {
    if (x === null || x === undefined || typeof x === 'boolean') return
    if (Array.isArray(x)) {
      x.forEach(walk)
      return
    }
    nodes += 1
    if (typeof x !== 'object') {
      text += String(x).length
      return
    }
    const { type, key, props, children } = x as { type?: unknown; key?: unknown; props?: Record<string, unknown>; children?: unknown }
    const named = type === 'Box' ? (props?.key ?? key) : undefined
    if (typeof named === 'string') text += named.length + 1
    for (const name of ['label', 'href', 'alt']) {
      const value = props?.[name]
      if (typeof value === 'string') text += value.length
    }
    walk(children ?? props?.children)
  }
  walk(tree)
  return { nodes, text }
}

export function isFit(tree: RenderChildren): boolean {
  const { nodes, text } = sizeOf(tree)
  return nodes <= MOST_NODES && text <= MOST_TEXT
}
