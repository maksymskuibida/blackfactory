import type { Elements, RenderChildren } from 'claude-code'
import type { FactoryPanelChoices, FactoryPanelData } from '../../types'

// What the screens draw with: the three elements that every surface has.
export type Ui = Pick<Elements['desktop'], 'Box' | 'Text' | 'Button'>

// The children of an element: elements, text and nothing.
export type Kids = RenderChildren[]

// What a screen draws from: the elements, the width, the clock and the panel's values.
export type Ctx = {
  ui: Ui
  // Columns of the box the screen draws into.
  cols: number
  // Milliseconds on the session clock, for the stamp.
  now: number
  data: FactoryPanelData
  choices: FactoryPanelChoices
}

export type Width = 'narrow' | 'wide'

// A narrow pane stacks what a wider one sets side by side.
export function widthOf(cols: number): Width {
  return cols < 48 ? 'narrow' : 'wide'
}

// Presses are handled by the module's ui.press hook, by the button's key.
export const noop = (): void => {}
