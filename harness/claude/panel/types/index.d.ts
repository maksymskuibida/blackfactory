// The panel's contract: the model its reads are joined into, the session values of the person's
// choices, the strings function and the tokens module. The screens of later units draw from these
// and add no read of their own: src/reads.ts is the whole list of commands.

// A gate as `bf status --json` names it.
// `notCounted`: the word of the human came and the final gate does not count, so it waits for Claude.
// `turnedDown`: the human's last message on it was no yes, so it is not approved and waits for Claude.
// `answeredLater`: never approved, and they approved a later gate with all it asked, so it waits for nothing.
export type FactoryPanelGate = { name: string; pageLinked: boolean; approved: boolean; notCounted: boolean; turnedDown: boolean; answeredLater: boolean }

// What `bf status --json` says: every text is the engine's. `space` and `intent` are empty when the
// session chose no intent.
export type FactoryPanelStanding = {
  space: string
  intent: string
  events: number
  // The progress line exactly as the engine prints it.
  progress: string
  // What waits on the human, one sentence each.
  waiting: string[]
  // What is left to do, one sentence each.
  checklist: string[]
  gates: FactoryPanelGate[]
  finished: boolean
  // False on a machine without the project's key: nothing the log says was checked there.
  checked: boolean
  // The notes behind the open list, one sentence each.
  notes: { id: string; sentence: string }[]
}

// One item of the ledger file; `parts` are its details as name and text.
export type FactoryPanelItem = { id: string; kind: string; sentence: string; parts: [string, string][] }

export type FactoryPanelLedger = {
  title: string
  waits: FactoryPanelItem[]
  sections: { name: string; groups: { name: string; items: FactoryPanelItem[] }[] }[]
}

export type FactoryPanelSize = { bytes: number; partial: boolean }

export type FactoryPanelCleanupEntry = {
  key: string
  kind: string
  target: string
  why: string
  state: 'left' | 'done' | 'stays' | string
  staysWhy: string
  // Whether the path is still there; null for an entry that names no path this machine can look at.
  present: boolean | null
  size: FactoryPanelSize | null
  // `machine` or `remote` when the thing is not on this machine, else empty.
  elsewhere: string
  who: string
  sealed: boolean
}

export type FactoryPanelCleanup = {
  entries: FactoryPanelCleanupEntry[]
  // Worktrees no entry names.
  nobodys: string[]
}

// What each id stands for, from the glossary of the engine: what it means now first, then what it meant in an old run.
export type FactoryPanelNames = Record<string, { label: string; title: string }[]>

export type FactoryPanelModel = FactoryPanelStanding & {
  // Null while there is no ledger file.
  ledger: FactoryPanelLedger | null
  cleanup: FactoryPanelCleanup
  names: FactoryPanelNames
}

// The parts of the model that come from a read of their own and that no other read holds.
export type FactoryPanelPart = 'ledger' | 'cleanup'

export type FactoryPanelTab = 'overview' | 'ledger' | 'cleanup'

// The person's choices in the panel, kept for the session and nowhere else.
export type FactoryPanelChoices = {
  tab: FactoryPanelTab
  folds: Record<string, boolean>
}

export type FactoryPanelFolder = 'unknown' | 'factory' | 'not-factory' | 'no-engine'

// What the last reads left: the model, when it was read and the engine's message when a read failed.
export type FactoryPanelData = {
  phase: 'loading' | 'ready'
  folder: FactoryPanelFolder
  model: FactoryPanelModel | null
  // The engine command the panel ran when it could not be run (the bf option).
  engine: string
  error: string
  // True while the last read failed; the model above is then the last good one.
  failed: boolean
  // The parts of the model that could not be read, so that nobody takes them for empty.
  unread: FactoryPanelPart[]
  // The engine's version when it lacks a command of the panel because it is older; else empty.
  olderEngine: string
  // Milliseconds on the session clock; 0 before the first read.
  readAt: number
  // The sizes measured when the Cleanup tab was opened, by entry key.
  sizes: Record<string, FactoryPanelSize>
}

// What the hooks know about the session.
export type FactoryPanelSession = {
  // Something is attached that can draw: a terminal, the desktop app, an editor or a phone.
  hasSurface: boolean
  // The desktop app is among them: only there the pane opens by itself.
  hasDesktop: boolean
  // The person closed the pane: it stays closed for the session.
  isClosed: boolean
  // The pane was opened once by the panel itself.
  wasOpened: boolean
  // The pane is placed now: the status line yields to it.
  isShown: boolean
}

export type FactoryPanelStringKey = string

// The strings function: the panel's own words by key. An empty string hides its element.
export type FactoryPanelStrings = (key: FactoryPanelStringKey, values?: Record<string, string | number>) => string

export type FactoryPanelToneColors = { bg: string; fg: string; dot: string }

// The tokens module (src/tokens.ts), written by views/dev/build.py from views/tokens/tokens.json.
export type FactoryPanelTokens = {
  version: number
  light: Record<string, string>
  dark: Record<string, string>
  type: Record<string, number>
  space: Record<string, number>
  radius: Record<string, number>
  fonts: { body: string; mono: string }
  tones: Record<string, { light: FactoryPanelToneColors; dark: FactoryPanelToneColors }>
}

declare module 'claude-code' {
  interface PluginState {
    'factory-panel': {
      choices: Shaped<FactoryPanelChoices>
      data: Shaped<FactoryPanelData>
      session: Shaped<FactoryPanelSession>
    }
  }
}
