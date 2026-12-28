import { AI_PROVIDER_LIST, type AiProviderId } from '@/services/polish'

export const BACKUP_PRIMARY = AI_PROVIDER_LIST.find((p) => p.id === 'groq')!
export const BACKUP_PROVIDER = AI_PROVIDER_LIST.find((p) => p.id === 'openrouter')!
export const MAX_LIMIT_CENTS = 10_000

/** Dollars typed by the user to whole cents. null = not a limit we can use. */
export function parseLimit(input: string): number | null {
  const match = /^\$?\s*(\d{1,3})(?:[.,](\d{1,2}))?$/.exec(input.trim())
  if (!match) return null
  const cents = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'))
  return cents >= 1 && cents <= MAX_LIMIT_CENTS ? cents : null
}

export const formatCents = (cents: number) => (cents / 100).toFixed(2)

/** A saved limit from settings; anything invalid counts as no limit, as in quotaCap. */
export const storedLimit = (value: unknown) =>
  typeof value === 'number' && Number.isInteger(value) && value > 0 && value <= MAX_LIMIT_CENTS ? value : 0

export type BackupStatus = 'off' | 'needs-key' | 'needs-limit' | 'paused' | 'limit-reached' | 'on'

export function backupStatus(input: {
  enabled: boolean
  keySaved: boolean
  limitCents: number
  /** null = the spending record could not be read */
  usedCents: number | null
  provider: AiProviderId
  model: string
}): BackupStatus {
  if (!input.enabled) return 'off'
  if (!input.limitCents) return 'needs-limit'
  if (!input.keySaved) return 'needs-key'
  if (input.provider !== BACKUP_PRIMARY.id || input.model.trim() !== BACKUP_PRIMARY.defaultModel) return 'paused'
  if (input.usedCents !== null && input.usedCents >= input.limitCents) return 'limit-reached'
  return 'on'
}
