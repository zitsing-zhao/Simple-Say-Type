import { invoke } from '@tauri-apps/api/core'
import type { AiProviderId } from './polish/contract'

/**
 * API keys live in Windows Credential Manager. The window can save, delete and check for a key,
 * but never read one back: the native side adds it to the request.
 */
export const hasApiKey = (provider: AiProviderId) => invoke<boolean>('secret_has', { provider })
export const saveApiKey = (provider: AiProviderId, key: string) => invoke<void>('secret_set', { provider, key })
export const deleteApiKey = (provider: AiProviderId) => invoke<void>('secret_delete', { provider })
