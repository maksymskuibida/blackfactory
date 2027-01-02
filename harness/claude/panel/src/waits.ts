import type { FactoryPanelData, FactoryPanelGate, FactoryPanelItem, FactoryPanelModel } from '../types'

// What waits for the person, each thing once: the sentences of the engine's list that no item of the ledger says, those
// items, and what a session asks in the state of its job while the work runs. The page and the status line both count this.
export type Waits = { told: string[]; mine: FactoryPanelItem[]; asked: { item: FactoryPanelItem; from: string }[] }

// The gate whose page a sentence of the engine's list asks for, and nothing when it names none with a page.
export function gateOf(m: FactoryPanelModel, sentence: string): FactoryPanelGate | undefined {
  return m.gates.find(g => g.page !== '' && !g.approved && sentence.split(/[^\w.-]+/).includes(g.name))
}

// The sentence that the engine's list has for an item of the ledger.
function isOf(sentence: string, item: FactoryPanelItem): boolean {
  return sentence === item.sentence || sentence === `${item.id}: ${item.sentence}`
}

export function waitsOf(m: FactoryPanelModel): Waits {
  const mine = m.ledger?.waits ?? []
  const states = [...m.jobs.filter(j => j.handback === null), ...m.strays.map(s => ({ state: s.state, title: s.state.title || s.name }))]
  return {
    told: m.waiting.filter(sentence => !mine.some(item => isOf(sentence, item))),
    mine,
    asked: states.flatMap(j => (j.state?.waits ?? []).map(item => ({ item, from: j.title }))),
  }
}

export function countWaits(m: FactoryPanelModel): number {
  const { told, mine, asked } = waitsOf(m)
  return told.length + mine.length + asked.length
}

// A ledger that was not read can hold what waits, so then nothing says that nothing does.
export function isWaitsUnread(data: FactoryPanelData): boolean {
  return data.unread.includes('ledger')
}
