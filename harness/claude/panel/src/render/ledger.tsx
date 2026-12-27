import type { FactoryPanelItem, FactoryPanelModel } from '../../types'
import { ink, size, space } from '../theme'
import { t } from '../strings'
import { told } from '../names'
import { noop } from './context'
import type { Ctx, Kids } from './context'
import { button, card, dim, heading } from './parts'

// One sentence for an item; with what the other ids in it stand for; its details wait behind a fold, with theirs.
function row(ctx: Ctx, m: FactoryPanelModel, item: FactoryPanelItem, at: string) {
  const { Box, Text } = ctx.ui
  const fold = `item:${at}`
  const open = ctx.choices.folds[fold] === true
  const seen = told([item.sentence], item.id, m.names)
  const ids = told([item.sentence, ...item.parts.map(p => p[1])], item.id, m.names).filter(line => !seen.includes(line))
  return (
    <Box key={fold} flexDirection="column" gap={space(1)}>
      <Box gap={space(2)} flexWrap="wrap" alignItems="center">
        <Text bold>{item.id}</Text>
        <Text color={ink.muted}>{item.kind}</Text>
      </Box>
      <Text>{item.sentence}</Text>
      {seen.map((line, i) => <Text key={`${fold}-seen-${i}`} color={ink.muted}>{line}</Text>)}
      {open
        ? item.parts.map(([name, text], i) => (
            <Text key={`${fold}-${i}`} color={ink.muted}>{`${name}: ${text}`}</Text>
          ))
        : null}
      {open ? ids.map((line, i) => <Text key={`${fold}-id-${i}`} color={ink.muted}>{line}</Text>) : null}
      {item.parts.length + ids.length > 0 ? button(ctx, `fold:${fold}`, open ? t('hideDetails') : t('showDetails'), noop, { plain: true }) : null}
    </Box>
  )
}

// The Ledger tab: what waits for the human first, then every section as the file has it.
export function ledgerTab(ctx: Ctx, m: FactoryPanelModel) {
  const { Box, Text } = ctx.ui
  const l = m.ledger
  if (l === null) return <Box key="ledger">{dim(ctx, t('ledgerEmpty'))}</Box>
  const rows: Kids = []
  if (l.title !== '') {
    rows.push(
      <Text key="title" bold size={size.title}>
        {l.title}
      </Text>,
    )
  }
  if (l.waits.length > 0) {
    rows.push(card(ctx, 'warn', 'ledger-waits', [heading(ctx, t('waitsOnYou')), ...l.waits.map((i, n) => row(ctx, m, i, `wait:${n}`))]))
  }
  l.sections.forEach((section, s) => {
    const inside: Kids = [heading(ctx, section.name)]
    section.groups.forEach((group, g) => {
      if (group.name !== '') {
        inside.push(
          <Text key={`group-${g}`} bold>
            {group.name}
          </Text>,
        )
      }
      group.items.forEach((item, i) => inside.push(row(ctx, m, item, `${s}:${g}:${i}`)))
    })
    rows.push(card(ctx, null, `section-${s}`, inside))
  })
  return (
    <Box key="ledger" flexDirection="column" gap={space(3)}>
      {rows}
    </Box>
  )
}
