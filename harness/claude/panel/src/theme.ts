import { tokens } from './tokens'
import type { ToneName } from './tokens'

// Text, background and accent follow the app's own theme colours: the API does not tell the
// panel whether the app is light or dark. Tags keep the tokens' tones and carry their own
// background, so they read in either look.
export const ink = {
  text: 'text',
  muted: 'inactive',
  accent: 'suggestion',
  warn: 'warning',
  bad: 'error',
  good: 'success',
  track: 'promptBorder',
} as const

export type Tone = { bg: string; fg: string; dot: string }

export function tone(name: ToneName): Tone {
  return tokens.tones[name].light
}

// The panel's type scale is the pages' scale; the desktop draws five named sizes.
export function textSize(px: number): 'caption' | 'footnote' | 'body' | 'heading' | 'title' {
  const t = tokens.type
  if (px >= t['h1']) return 'title'
  if (px >= t['fact']) return 'heading'
  if (px >= t['base']) return 'body'
  if (px >= t['sm']) return 'footnote'
  return 'caption'
}

export const size = {
  title: textSize(tokens.type['h1']),
  heading: textSize(tokens.type['fact']),
  body: textSize(tokens.type['base']),
  small: textSize(tokens.type['sm']),
}

const SPACES = ['xs', 'sm', 'md', 'lg', 'xl'] as const
// The pages' spacing steps, in order, as the desktop's named spaces.
export function space(step: 1 | 2 | 3 | 4 | 5): (typeof SPACES)[number] {
  const keys = Object.keys(tokens.space)
  const i = Math.min(keys.indexOf(String(step)), SPACES.length - 1)
  return SPACES[Math.max(i, 0)]!
}
