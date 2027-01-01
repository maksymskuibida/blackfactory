import type { FactoryPanelChoices, FactoryPanelSession, FactoryPanelTab } from '../types'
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
}

export const EMPTY_CHOICES: FactoryPanelChoices = {
  tab: 'overview',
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
  // Whether the status line is on screen now: drawn, not collapsed, no survey holding the band.
  isBandDrawn: () => boolean
}

// The one line that says that the engine is older than the panel.
export function olderLine(found: string): string {
  return t('olderEngine', { found, panel: VERSION })
}

const TABS: FactoryPanelTab[] = ['overview', 'ledger', 'cleanup']

export function createPanel(p: PanelPorts) {
  const refresh = createRefresh(p)

  async function active(): Promise<boolean> {
    const s = await p.session.get()
    return s.hasSurface && p.options().panel !== 'off'
  }

  async function maybeOpen(): Promise<void> {
    if (p.options().panel !== 'auto') return
    const s = await p.session.get()
    // Elsewhere a pane takes room from the chat: there the status line stands until the person opens it.
    if (!s.hasDesktop || s.isClosed || s.wasOpened) return
    const d = await p.data.get()
    // The pane opens by itself only after a read succeeded in a factory folder.
    if (d.folder !== 'factory' || d.model === null || d.failed) return
    await p.session.update(x => ({ ...x, wasOpened: true }))
    const placed = await p.ui.open()
    await p.session.update(x => ({ ...x, isShown: placed }))
  }

  // The person has the Cleanup tab in front of them: only then are sizes measured.
  async function sizesIfCleanup(): Promise<void> {
    if ((await p.choices.get()).tab === 'cleanup') await refresh.sizes()
  }

  return {
    refresh,

    // The session started or a client attached, with the surfaces that draw it: none in a session that a script runs.
    async attach(surfaces: readonly string[]): Promise<void> {
      if (surfaces.length > 0) {
        await p.session.update(s => ({ ...s, hasSurface: true, hasDesktop: s.hasDesktop || surfaces.includes('desktop') }))
      }
      if (!(await active())) return
      await refresh.full()
      await maybeOpen()
    },

    async turnComplete(): Promise<void> {
      if (!(await active())) return
      await refresh.full()
      await maybeOpen()
    },

    // The command: it answers in words, and opens the pane when it can.
    async command(): Promise<string> {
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
      if (d.folder !== 'factory') return false
      return (await p.ui.isPlaced()) || p.isBandDrawn()
    },

    async tick(): Promise<void> {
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
        // The pane returns on the tab it left.
        if (placed) await sizesIfCleanup()
      } else if (key.startsWith('tab:')) {
        const tab = key.slice(4) as FactoryPanelTab
        if (TABS.includes(tab)) {
          await p.choices.update(c => ({ ...c, tab }))
          await sizesIfCleanup()
        }
      } else if (key.startsWith('fold:')) {
        const id = key.slice(5)
        await p.choices.update(c => ({ ...c, folds: { ...c.folds, [id]: !c.folds[id] } }))
      }
    },
  }
}

export type Panel = ReturnType<typeof createPanel>
