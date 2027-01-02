// The panel's contract: the model its reads are joined into, the session values of the person's
// choices, the strings function and the tokens module. The screens of later units draw from these
// and add no read of their own: src/reads.ts is the whole list of commands.

// A gate as `bf status --json` names it.
// `notCounted`: the word of the human came and the final gate does not count, so it waits for Claude.
// `turnedDown`: the human's last message on it was no yes, so it is not approved and waits for Claude.
// `page`: the address of its page, empty while none is linked.
// `answeredLater`: never approved, and they approved a later gate with all it asked, so it waits for nothing.
export type FactoryPanelGate = { name: string; pageLinked: boolean; approved: boolean; notCounted: boolean; turnedDown: boolean; answeredLater: boolean; page: string }

// What `bf status --json` says: every text is the engine's. `space` and `intent` are empty when the
// session chose no intent.
export type FactoryPanelStanding = {
  space: string
  intent: string
  events: number
  // The progress line exactly as the engine prints it, and the same in plain words (empty from an older engine).
  progress: string
  plain: string
  // Changes when the ledger, a job, a hand-back or a state file does; empty from an engine that does not say it.
  texts: string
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

// One item of a ledger or a state file; `parts` are its details as name and text. `asWritten`: a line that is no item and
// stands as it was written.
export type FactoryPanelItem = { id: string; kind: string; sentence: string; parts: [string, string][]; waitsForYou: boolean; asWritten: boolean }

export type FactoryPanelSection = { name: string; draw: string; groups: { name: string; items: FactoryPanelItem[] }[] }

// A ledger or the state file of a job.
export type FactoryPanelNote = {
  title: string
  // The head lines in file order, keys in lower case.
  head: [string, string][]
  waits: FactoryPanelItem[]
  sections: FactoryPanelSection[]
  // When the text was written, in milliseconds since the epoch; 0 when nobody knows.
  written: number
  // Its session ended a later turn with work in it.
  workedAfter: boolean
  // Why the file could not be read as text; else empty.
  fault: string
}

export type FactoryPanelLedger = FactoryPanelNote

// A job for another session, with what came back and what its session says it does now.
export type FactoryPanelJob = {
  name: string
  title: string
  isOpen: boolean
  who: string
  branch: string
  waits: string
  // When a session of this machine read it last; 0 for never.
  read: number
  handback: { state: string; at: number; waits: string } | null
  state: FactoryPanelNote | null
}

// The last run of a check.
export type FactoryPanelCheck = { name: string; passed: boolean; at: number }

// What the session of this panel works on: a job, or the whole when the human tied it to the intent itself.
export type FactoryPanelHere = { job: string; isOwn: boolean }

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
  jobs: FactoryPanelJob[]
  // State files that no job has.
  strays: { name: string; state: FactoryPanelNote }[]
  checks: FactoryPanelCheck[]
  here: FactoryPanelHere
  // The open intents, for a session that works on none.
  openIntents: { space: string; intent: string; state: string }[]
  cleanup: FactoryPanelCleanup
  names: FactoryPanelNames
}

// The parts of the model that come from a read of their own and that no other read holds.
export type FactoryPanelPart = 'ledger' | 'cleanup'

// The person's choices in the panel, kept for the session and nowhere else.
export type FactoryPanelChoices = {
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
  // The sizes measured when the cleanup list was opened, by entry key.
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
  // The tool call that the card on a phone stands under, by its id. Empty for none.
  card: string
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
