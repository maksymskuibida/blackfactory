import type { FactoryPanelChoices, FactoryPanelSession } from '../types'
import { createRefresh } from './refresh'
import type { RefreshPorts } from './refresh'
import { t } from './strings'
import { VERSION } from './version'

export const PANE_ID = 'factory-panel'
export const COMMAND = 'factory-panel'

export type PanelOptions = { panel: 'auto' | 'command' | 'off'; pollSeconds: number; bf: string }

export const DEFAULT_OPTIONS: PanelOptions = { panel: 'auto', pollSeconds: 5, bf: 'bf' }

// The options as the engine hands them over: anything out of range falls back or is clamped.
export function normalizeOptions(raw: unknown): PanelOptions {
  const o = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>
  const panel = o.panel === 'command' || o.panel === 'off' || o.panel === 'auto' ? o.panel : 'auto'
  let poll = typeof o.pollSeconds === 'number' && Number.isFinite(o.pollSeconds) ? o.pollSeconds : 5
  if (poll <= 0) poll = 0
  else if (poll < 3) poll = 3
  const bf = typeof o.bf === 'string' && o.bf.trim() !== '' ? o.bf.trim() : 'bf'
  return { panel, pollSeconds: poll, bf }
}

export const EMPTY_SESSION: FactoryPanelSession = {
  hasSurface: false,
  hasDesktop: false,
  isClosed: false,
  wasOpened: false,
  isShown: false,
  card: '',
}

export const EMPTY_CHOICES: FactoryPanelChoices = {
  folds: {},
}

export type PanelPorts = RefreshPorts & {
  options: () => PanelOptions
  session: {
    get: () => Promise<FactoryPanelSession>
    update: (fn: (s: FactoryPanelSession) => FactoryPanelSession) => Promise<void>
  }
  choices: {
    get: () => Promise<FactoryPanelChoices>
    update: (fn: (c: FactoryPanelChoices) => FactoryPanelChoices) => Promise<void>
  }
  ui: {
    // Opens the pane; whether it was placed.
    open: () => Promise<boolean>
    isPlaced: () => Promise<boolean>
  }
  // The surfaces that are attached now: none in a session that a script runs.
  surfaces: () => Promise<readonly string[]>
  // Whether the pane was opened or closed before in this run of Claude Code, also before a `/clear`.
  hadPane: () => boolean
  // Whether the status line is on screen now: drawn, not collapsed, no survey holding the band.
  isBandDrawn: () => boolean
}

// The one line that says that the engine is older than the panel.
export function olderLine(found: string): string {
  return t('olderEngine', { found, panel: VERSION })
}

// The fold of the cleanup list: its sizes are measured when the person opens it.
export const CLEANUP_FOLD = 'cleanup'

export function createPanel(p: PanelPorts) {
  const refresh = createRefresh(p)

  async function active(): Promise<boolean> {
    const s = await p.session.get()
    return s.hasSurface && p.options().panel !== 'off'
  }

  // `/clear` empties what the panel keeps for the session, and no event of the start says so. Then the panel starts again
  // from what is attached and from what stands on the screen. Whether it did.
  async function startsAgain(): Promise<boolean> {
    if (p.options().panel === 'off' || (await p.session.get()).hasSurface) return false
    const surfaces = await p.surfaces()
    if (surfaces.length === 0) return false
    const isShown = await p.ui.isPlaced()
    await p.session.update(s => ({ ...s, isShown, wasOpened: s.wasOpened || isShown }))
    await attach(surfaces)
    return true
  }

  async function maybeOpen(): Promise<void> {
    if (p.options().panel !== 'auto') return
    const s = await p.session.get()
    // Elsewhere a pane takes room from the chat: there the status line stands until the person opens it.
    if (!s.hasDesktop || s.isClosed || s.wasOpened) return
    // `/clear` empties those three. A pane that is open stays open then, and one that was closed stays closed.
    if (p.hadPane()) return
    const d = await p.data.get()
    // The pane opens by itself only after a read succeeded in a factory folder.
    if (d.folder !== 'factory' || d.model === null || d.failed) return
    await p.session.update(x => ({ ...x, wasOpened: true }))
    const placed = await p.ui.open()
    await p.session.update(x => ({ ...x, isShown: placed }))
  }

  // The person has the cleanup list open in front of them: only then are sizes measured.
  async function sizesIfCleanup(): Promise<void> {
    if ((await p.choices.get()).folds[CLEANUP_FOLD] === true) await refresh.sizes()
  }

  // The session started or a client attached, with the surfaces that draw it: none in a session that a script runs.
  async function attach(surfaces: readonly string[]): Promise<void> {
    if (surfaces.length > 0) {
      await p.session.update(s => ({ ...s, hasSurface: true, hasDesktop: s.hasDesktop || surfaces.includes('desktop') }))
    }
    if (!(await active())) return
    await refresh.full()
    await maybeOpen()
  }

  // The card of a phone goes under this call, once what stands now was read. A read in flight is older than the call, so
  // then it is for the next time.
  async function place(call: string): Promise<void> {
    if (call === '' || (await p.session.get()).card === call || !(await active())) return
    if ((await refresh.full()) === 'busy') return
    await p.session.update(s => ({ ...s, card: call }))
  }

  return {
    refresh,
    attach,

    // `call`: the newest call for which a phone wants the card, or nothing.
    async turnComplete(call = ''): Promise<void> {
      const hasRead = await startsAgain()
      if (!(await active())) return
      if (!hasRead) await refresh.full()
      if (call !== '') await p.session.update(s => ({ ...s, card: call }))
      await maybeOpen()
    },

    // The command: it answers in words, and opens the pane when it can.
    async command(): Promise<string> {
      await startsAgain()
      const s = await p.session.get()
      if (!s.hasSurface) return t('noSurface')
      if (p.options().panel === 'off') return t('commandOff')
      await refresh.full()
      const d = await p.data.get()
      if (d.folder === 'not-factory') return t('commandNotFactory')
      if (d.folder === 'no-engine') return t('commandNoEngine', { bf: p.options().bf })
      await p.session.update(x => ({ ...x, isClosed: false, wasOpened: true }))
      const placed = await p.ui.open()
      await p.session.update(x => ({ ...x, isShown: placed }))
      if (placed) await sizesIfCleanup()
      const said = placed ? t('commandOpened') : t('commandUnplaced')
      return d.olderEngine === '' ? said : `${said} ${olderLine(d.olderEngine)}`
    },

    // The pane closed. Only the person's close keeps it closed for the session.
    async closed(origin: string): Promise<void> {
      await p.session.update(s => ({ ...s, isShown: false, isClosed: s.isClosed || origin === 'person' }))
    },

    // Whether the interval should read now: the pane is placed, or the status line is on screen.
    async shouldPoll(): Promise<boolean> {
      if (p.options().pollSeconds <= 0) return false
      if (!(await active())) return false
      const d = await p.data.get()
      // No read has ended yet, as when the first one after `/clear` was dropped.
      if (d.phase === 'loading') return true
      // A first read that failed says nothing of the folder, so it is tried again.
      if (d.folder !== 'factory' && d.folder !== 'unknown') return false
      return (await p.ui.isPlaced()) || p.isBandDrawn()
    },

    async tick(call = ''): Promise<void> {
      if (await startsAgain()) return
      await place(call)
      if (!(await this.shouldPoll())) return
      await refresh.poll()
    },

    // A press on one of the panel's buttons, by its key.
    async press(key: string): Promise<void> {
      if (key === 'refresh') {
        await refresh.full()
      } else if (key === 'open-panel') {
        await p.session.update(s => ({ ...s, isClosed: false, wasOpened: true }))
        const placed = await p.ui.open()
        await p.session.update(s => ({ ...s, isShown: placed }))
        // The pane returns with the folds as they were left.
        if (placed) await sizesIfCleanup()
      } else if (key.startsWith('fold:')) {
        const id = key.slice(5)
        await p.choices.update(c => ({ ...c, folds: { ...c.folds, [id]: !c.folds[id] } }))
        if (id === CLEANUP_FOLD) await sizesIfCleanup()
      }
    },
  }
}

export type Panel = ReturnType<typeof createPanel>
