import { expect, test } from 'claude-code/testing'

import { linkOf, shareOf, toneOf } from '../src/tones'

test('the most worrying known word of a state gives its colour', () => {
  const of: Record<string, string[]> = {
    ok: ['done', 'Merged today', 'answered'],
    info: ['running', 'testing on the phone'],
    warn: ['waiting for the tests to be done', 'paused'],
    crit: ['blocked', 'done but one check failed', 'waiting, and stuck'],
    neutral: ['planned', 'not done', 'never started', 'unblocked', ''],
  }
  for (const [tone, states] of Object.entries(of)) for (const state of states) expect(`${state}: ${toneOf(state)}`).toBe(`${state}: ${tone}`)
})

test('a tone that is told wins, and one that nobody knows does not', () => {
  expect(toneOf('done, 2 rows skipped', 'wait')).toBe('warn')
  expect(toneOf('failed', ' Plain ')).toBe('neutral')
  expect(toneOf('failed', 'purple')).toBe('crit')
  expect(toneOf('failed', 'constructor')).toBe('crit')
})

test('a progress is a share in three forms, and never more than the whole', () => {
  expect(shareOf('3 of 4')).toBe(0.75)
  expect(shareOf('1/4')).toBe(0.25)
  expect(shareOf(' 60% ')).toBe(0.6)
  expect(shareOf('9 of 3')).toBe(1)
  for (const text of ['nearly', '3 of 0', '-1 of 2', '']) expect(shareOf(text)).toBe(null)
})

test('a link is an address with a name, or its own name', () => {
  expect(linkOf('https://example.org/a the page')).toEqual({ href: 'https://example.org/a', label: 'the page' })
  expect(linkOf('https://example.org/a')?.label).toBe('https://example.org/a')
  expect(linkOf(`https://example.org/${'a'.repeat(2028)} x`)?.label).toBe('x')
  for (const end of ['a'.repeat(2029), '\u00e9'.repeat(400)]) expect(linkOf(`https://example.org/${end} x`)).toBe(null)
  for (const text of ['the page', 'ftp://example.org', 'javascript:alert(1) x']) expect(linkOf(text)).toBe(null)
})
