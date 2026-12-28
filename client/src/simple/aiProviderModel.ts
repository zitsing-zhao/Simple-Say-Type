import { AI_PROVIDER_LIST, type AiProviderId, type AiProviderInfo } from '@/services/polish'

export interface ProviderDraft {
  provider: AiProviderId
  apiUrl: string
  model: string
}

export type ConnectionTestPayload = {
  config: {
    provider: AiProviderId
    api_url: string
    api_key: ''
    model: string
  }
}

export function findProviderInfo(id: string | null | undefined): AiProviderInfo {
  return AI_PROVIDER_LIST.find((item) => item.id === id) ?? AI_PROVIDER_LIST[0]
}

export function resolveProviderDraft(stored: {
  provider?: string | null
  apiUrl?: string | null
  model?: string | null
}): ProviderDraft {
  const info = findProviderInfo(stored.provider)
  const storedUrl = typeof stored.apiUrl === 'string' ? stored.apiUrl.trim() : ''
  const storedModel = typeof stored.model === 'string' ? stored.model.trim() : ''
  return {
    provider: info.id,
    apiUrl: info.urlEditable ? (storedUrl || info.defaultUrl) : info.defaultUrl,
    model: storedModel || info.defaultModel,
  }
}

export function switchProviderDraft(nextId: AiProviderId): ProviderDraft {
  const info = findProviderInfo(nextId)
  return {
    provider: info.id,
    apiUrl: info.defaultUrl,
    model: info.defaultModel,
  }
}

/**
 * Persists only provider, address, and model to settings.
 * API keys are NEVER written to settings; they belong solely in Credential Manager.
 */
export async function persistProviderSettings(
  draft: ProviderDraft,
  writeSetting: (key: string, value: unknown) => Promise<void>,
): Promise<void> {
  const info = findProviderInfo(draft.provider)
  const effectiveUrl = info.urlEditable ? draft.apiUrl.trim() : info.defaultUrl
  const effectiveModel = draft.model.trim()
  await writeSetting('cloudAi.provider', info.id)
  await writeSetting('cloudAi.apiUrl', effectiveUrl)
  await writeSetting('cloudAi.model', effectiveModel)
}

/**
 * Saves an API key exclusively through the Credential Manager secret command.
 * Returns true if saved, false if the key was blank.
 */
export async function saveProviderSecret(
  provider: AiProviderId,
  rawKey: string,
  saveSecret: (provider: AiProviderId, key: string) => Promise<void>,
): Promise<boolean> {
  const trimmed = rawKey.trim()
  if (!trimmed) return false
  await saveSecret(provider, trimmed)
  return true
}

/**
 * Builds the test_ai_connection payload with an intentionally empty api_key.
 * The native side injects the saved Credential Manager key before making the request.
 */
export function buildConnectionTestRequest(draft: ProviderDraft): ConnectionTestPayload {
  const info = findProviderInfo(draft.provider)
  return {
    config: {
      provider: info.id,
      api_url: info.urlEditable ? draft.apiUrl.trim() : info.defaultUrl,
      api_key: '',
      model: draft.model.trim(),
    },
  }
}

export function formatEndpointHost(url: string): string {
  try {
    const parsed = new URL(url)
    return `${parsed.host}${parsed.pathname.replace(/\/$/, '')}`
  } catch {
    return url
  }
}
