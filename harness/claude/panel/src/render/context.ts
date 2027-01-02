import type { Elements, RenderChildren } from 'claude-code'
import type { FactoryPanelChoices, FactoryPanelData } from '../../types'

// What the screens draw with: the elements that every surface has.
export type Ui = Pick<Elements['desktop'], 'Box' | 'Text' | 'Button' | 'Link'>

// The children of an element: elements, text and nothing.
export type Kids = RenderChildren[]

// What a screen draws from: the elements, the width, the clock and the panel's values.
export type Ctx = {
  ui: Ui
  // Columns of the box the screen draws into.
  cols: number
  // Whether that box is one of two columns side by side.
  isColumn?: boolean
  // Whether the surface is a terminal, which draws whole cells only.
  isTerminal?: boolean
  // Milliseconds on the session clock, for the stamp.
  now: number
  data: FactoryPanelData
  // Set where the whole would not fit: the most rows that any one list draws.
  most?: number
  choices: FactoryPanelChoices
}

export type Width = 'narrow' | 'middle' | 'wide'

// A narrow pane stacks the header, and a wide one has two columns.
export function widthOf(cols: number): Width {
  return cols < 48 ? 'narrow' : cols < 100 ? 'middle' : 'wide'
}

// Presses are handled by the module's ui.press hook, by the button's key.
export const noop = (): void => {}
