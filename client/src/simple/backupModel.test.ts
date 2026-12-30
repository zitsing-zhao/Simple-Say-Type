import { describe, expect, it } from 'vitest'
import { quotaCap } from '@/services/transcription/quotaFallback'
import backupSource from './PolishAdvanced.tsx?raw'
import { BACKUP_PRIMARY, BACKUP_PROVIDER, backupStatus, formatCents, parseLimit, storedLimit } from './backupModel'

describe('backup spending limit', () => {
  it.each([
    ['1', 100], ['1.00', 100], ['0.01', 1], ['2,5', 250], ['$ 3.07', 307], [' 100 ', 10_000],
  ])('reads %s as %i cents', (input, cents) => {
    expect(parseLimit(input)).toBe(cents)
    expect(parseLimit(formatCents(cents))).toBe(cents)
  })

  it.each(['', '0', '0.00', '100.01', '1000', '-1', '1.005', '1e2', 'abc', '1.', '.5'])('rejects %j', (input) => {
    expect(parseLimit(input)).toBeNull()
  })

  it.each([0, -1, 0.5, 10_001, '100', null, NaN])('treats a saved %s as no limit', (value) => {
    expect(storedLimit(value)).toBe(0)
  })
})

describe('backup status', () => {
  const on = {
    enabled: true, keySaved: true, limitCents: 100, usedCents: 3,
    provider: BACKUP_PRIMARY.id, model: BACKUP_PRIMARY.defaultModel,
  }

  it('is on only with consent, a key, a limit, and Groq with its default model', () => {
    expect(backupStatus(on)).toBe('on')
    expect(backupStatus({ ...on, enabled: false })).toBe('off')
    expect(backupStatus({ ...on, keySaved: false })).toBe('needs-key')
    expect(backupStatus({ ...on, limitCents: 0 })).toBe('needs-limit')
    expect(backupStatus({ ...on, model: 'other' })).toBe('paused')
    expect(backupStatus({ ...on, provider: BACKUP_PROVIDER.id })).toBe('paused')
  })

  it('reports a used-up limit, and stays on when the record cannot be read', () => {
    expect(backupStatus({ ...on, usedCents: 100 })).toBe('limit-reached')
    expect(backupStatus({ ...on, usedCents: null })).toBe('on')
  })

  it('agrees with the service about which provider pauses it', async () => {
    expect(await quotaCap(BACKUP_PROVIDER.id, BACKUP_PRIMARY.defaultModel)).toBe(0)
    expect(await quotaCap(BACKUP_PRIMARY.id, 'other')).toBe(0)
  })
})

it('keeps the OpenRouter key out of settings', () => {
  expect(backupSource).not.toMatch(/[gs]etSetting[^\n]*[kK]ey/)
  expect(backupSource).toContain("from '@/services/secrets'")
})
