/**
 * Minimal typed i18n runtime.
 *
 * Simple Say Type is English-only in the UI, regardless of the Windows system
 * language or any previously saved language setting. Speech recognition and
 * output languages are configured separately and are unaffected.
 */
import en from './locales/en.json'
import zhCN from './locales/zh-CN.json'

export const LOCALES = ['zh-CN', 'en'] as const
export type Locale = (typeof LOCALES)[number]

/** Persisted preference type kept for compatibility; always resolves to English. */
export type LanguagePreference = 'auto' | Locale

/** Source key table (English). */
export type TranslationKey = keyof typeof en

/** Keep type-level parity check against the upstream locale table. */
const _PARITY_CHECK: Record<TranslationKey, string> = zhCN
void _PARITY_CHECK

const DEFAULT_LOCALE: Locale = 'en'

let currentLocale: Locale = DEFAULT_LOCALE
const listeners = new Set<() => void>()

export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && (LOCALES as readonly string[]).includes(value)
}

/** Always resolves to English, regardless of OS or browser language tags. */
export function resolveLocale(_raw: string | null | undefined): Locale {
  return 'en'
}

/** Always normalizes interface language preference to English. */
export function normalizePreference(_value: unknown): LanguagePreference {
  return 'en'
}

export function getLocale(): Locale {
  return currentLocale
}

/**
 * Applies the UI locale. Simple Say Type always locks the interface to English
 * and keeps `<html lang="en">` so Windows uses crisp Latin typography with CJK fallback.
 */
export function setLocale(_locale: Locale): void {
  applyDocumentLocale('en')
  if (currentLocale === 'en') return
  currentLocale = 'en'
  listeners.forEach((listener) => listener())
}

function applyDocumentLocale(locale: Locale): void {
  if (typeof document === 'undefined') return
  document.documentElement.lang = locale
}

/** For useSyncExternalStore. */
export function subscribeLocale(listener: () => void): () => void {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/**
 * Look up an English UI string and interpolate `{name}` placeholders.
 */
export function t(key: TranslationKey, params?: Record<string, string | number>): string {
  const template = en[key] ?? key
  if (!params) return template
  return template.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name]
    return value === undefined ? match : String(value)
  })
}
