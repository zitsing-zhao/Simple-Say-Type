import { invoke } from '@tauri-apps/api/core'
import { addRuntimeEvent } from '../debugLog'
import { AI_PROVIDER_LIST } from '../polish'
import { hasApiKey } from '../secrets'
import { getSetting } from '../store'

/**
 * UI contract. Require explicit consent before setting enabled to true.
 * On transient failure the same transcript, prompt and (for edits) selection
 * may also go to OpenRouter and its inference provider. During Groq cooldown
 * they go directly there. No audio or surrounding text. Separate managed keys.
 * Backup may incur charges. Integer USD cents, 0 disables backup, max 10000.
 * Per installation and UTC month. Reservations round up and include failures.
 * Does not cover the existing Groq account, other usage, taxes or credit fees.
 */
export const QUOTA_ENABLED = 'cloudAi.quotaFallbackEnabled'
export const QUOTA_CAP = 'cloudAi.backupMonthlyCapCents'
/** Recorder window event. event.detail: provider, and reason 'key' or 'credit' (account out of credit). */
export const QUOTA_WARNING = 'simple-say-type:quota-credential-warning'
const primary = AI_PROVIDER_LIST.find(p => p.id === 'groq')!
const backup = AI_PROVIDER_LIST.find(p => p.id === 'openrouter')!
const blockedUntil = new Map<string, number>()

export async function quotaCap(provider: string, model: string) {
  if (provider !== primary.id || model !== primary.defaultModel) return 0
  if (await getSetting<boolean>(QUOTA_ENABLED, false) !== true) return 0
  const cap = await getSetting<number>(QUOTA_CAP, 0)
  return Number.isInteger(cap) && cap > 0 && cap <= 10000 ? cap : 0
}

function delay(value: string, retry: boolean) {
  if (/^\d+(\.\d+)?$/.test(value)) {
    const n = Number(value)
    if (!retry && n >= 1e9) return Math.max(0, (n >= 1e12 ? n : n * 1000) - Date.now())
    return n * 1000
  }
  if (/^(?:\d+(?:\.\d+)?(?:ms|s|m|h|d))+$/.test(value)) {
    const units: Record<string, number> = { ms: 1, s: 1000, m: 60000, h: 3600000, d: 86400000 }
    return [...value.matchAll(/(\d+(?:\.\d+)?)(ms|s|m|h|d)/g)]
      .reduce((sum, [, count, unit]) => sum + Number(count) * units[unit], 0)
  }
  return Math.max(0, Date.parse(value) - Date.now()) || 0
}

function recordStatus(provider: string, error: unknown) {
  let status = 0
  let limits: Record<string, string> = {}
  try {
    const parsed = JSON.parse(String(error))
    status = parsed.status
    limits = parsed.limits ?? {}
  } catch { /* transport and local failures never trigger another send */ }
  if (status === 401 || status === 402 || status === 403 || error === 'credential') {
    const reason = status === 402 ? 'credit' : 'key'
    addRuntimeEvent('warn', 'ai', 'Check the saved API key and provider access', { provider, reason })
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent(QUOTA_WARNING, { detail: { provider, reason } }))
    }
  }
  const transient = [429, 500, 502, 503, 504].includes(status)
  const exhausted = Object.entries(limits).some(([k, v]) => k.includes('remaining') && v === '0')
  if (!transient && !exhausted) return false
  let wait = 0
  for (const [key, value] of Object.entries(limits)) {
    if (key === 'retry-after') wait = Math.max(wait, delay(value, true))
    else if (key.includes('reset')) {
      const remaining = limits[key.replace('reset', 'remaining')]
      if (remaining === undefined || Number(remaining) === 0) wait = Math.max(wait, delay(value, false))
    }
  }
  if (wait || status === 429 || exhausted) {
    blockedUntil.set(provider, Math.max(blockedUntil.get(provider) ?? 0, Date.now() + Math.ceil(wait || 60000)))
  }
  return transient
}

export async function quotaPolish(input: {
  text: string
  prompt: string | null
  selected?: string
  cap: number
  until: number
  current: () => boolean
  onAttempt: (provider: string, model: string) => void
}) {
  const started = Date.now()
  const check = () => {
    if (!input.current()) throw Error('cancelled')
    if (Date.now() >= input.until) throw Error('timed out')
  }
  async function run() {
    for (const p of [primary, backup]) {
      check()
      if ((blockedUntil.get(p.id) ?? 0) > Date.now()) continue
      if (p === backup) {
        if (!await hasApiKey(p.id)) throw Error('missing backup key')
        input.cap = Math.min(input.cap, await quotaCap(primary.id, primary.defaultModel))
        if (!input.cap) throw Error('backup disabled')
      }
      check()
      input.onAttempt(p.id, p.defaultModel)
      try {
        const result = await invoke<{ text: string; quota_status?: string }>('cloud_polish', { request: {
          text: input.text,
          system_prompt: input.prompt,
          text_context: input.selected ? { selectedText: input.selected } : null,
          ai_config: { provider: p.id, model: p.defaultModel, api_key: '', api_url: p.defaultUrl },
          quota_deadline_ms: input.until,
          backup_cap_cents: input.cap,
        } })
        if (result.quota_status) recordStatus(p.id, result.quota_status)
        check()
        return { text: result.text, elapsed_ms: Date.now() - started }
      } catch (error) {
        if (!recordStatus(p.id, error) || p === backup) {
          throw Error(error === 'timeout' || Date.now() >= input.until ? 'timed out' : 'cleanup failed')
        }
      }
    }
    throw Error('cooldown')
  }
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    return await Promise.race([run(), new Promise<never>((_, reject) => {
      timer = setTimeout(() => reject(Error('timed out')), Math.max(0, input.until - started))
    })])
  } finally {
    clearTimeout(timer)
  }
}
