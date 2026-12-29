import { invoke } from '@tauri-apps/api/core'
import type { AiProviderId } from './polish/contract'

/**
 * API keys live in Windows Credential Manager. The window can save, delete and check for a key,
 * but never read one back: the native side adds it to the request.
 */
/** The speech service's key. Not an AI provider: only the native recorder uses it. */
export const SPEECH_KEY_ID = 'qwen_speech'
type KeyId = AiProviderId | typeof SPEECH_KEY_ID

export const hasApiKey = (provider: KeyId) => invoke<boolean>('secret_has', { provider })
export const saveApiKey = (provider: KeyId, key: string) => invoke<void>('secret_set', { provider, key })
export const deleteApiKey = (provider: KeyId) => invoke<void>('secret_delete', { provider })
