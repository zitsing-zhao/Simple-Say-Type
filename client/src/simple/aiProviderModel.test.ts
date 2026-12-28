import { describe, expect, it, vi } from 'vitest'
import { AI_PROVIDER_LIST } from '@/services/polish'
import polishTabSource from './PolishTab.tsx?raw'
import simpleAppSource from './SimpleApp.tsx?raw'
import {
  buildConnectionTestRequest,
  findProviderInfo,
  formatEndpointHost,
  persistProviderSettings,
  resolveProviderDraft,
  saveProviderSecret,
  switchProviderDraft,
} from './aiProviderModel'

describe('AI provider switching and persistence', () => {
  it('resolves unknown or legacy providers to the first provider in AI_PROVIDER_LIST', () => {
    const first = AI_PROVIDER_LIST[0]
    expect(findProviderInfo('deepseek').id).toBe(first.id)
    expect(findProviderInfo('').id).toBe(first.id)
    expect(findProviderInfo(null).id).toBe(first.id)

    const resolved = resolveProviderDraft({ provider: 'deepseek', apiUrl: 'https://evil.example', model: '' })
    expect(resolved).toEqual({
      provider: first.id,
      apiUrl: first.defaultUrl,
      model: first.defaultModel,
    })
  })

  it('pins the address when urlEditable is false and allows custom URLs only when urlEditable is true', () => {
    const groq = resolveProviderDraft({
      provider: 'groq',
      apiUrl: 'https://override.invalid/v1',
      model: 'custom-model',
    })
    expect(groq.apiUrl).toBe(findProviderInfo('groq').defaultUrl)
    expect(groq.model).toBe('custom-model')

    const custom = resolveProviderDraft({
      provider: 'openai_compat',
      apiUrl: '  https://local.example/v1  ',
      model: 'llama-3',
    })
    expect(custom.apiUrl).toBe('https://local.example/v1')
    expect(custom.model).toBe('llama-3')
  })

  it('switches providers with each provider default URL and default model', () => {
    for (const info of AI_PROVIDER_LIST) {
      const switched = switchProviderDraft(info.id)
      expect(switched).toEqual({
        provider: info.id,
        apiUrl: info.defaultUrl,
        model: info.defaultModel,
      })
    }
  })

  it('never writes any API key to settings when persisting provider config', async () => {
    const written: Array<[string, unknown]> = []
    const writeSetting = vi.fn(async (key: string, value: unknown) => {
      written.push([key, value])
    })

    await persistProviderSettings(
      { provider: 'groq', apiUrl: 'https://hijack.invalid', model: ' qwen/qwen3.8-27b ' },
      writeSetting,
    )

    expect(written).toEqual([
      ['cloudAi.provider', 'groq'],
      ['cloudAi.apiUrl', findProviderInfo('groq').defaultUrl],
      ['cloudAi.model', 'qwen/qwen3.8-27b'],
    ])
    expect(written.some(([key]) => key.toLowerCase().includes('key'))).toBe(false)
  })

  it('saves secrets exclusively through the secret callback and ignores blank keys', async () => {
    const saveSecret = vi.fn(async () => {})

    expect(await saveProviderSecret('openai', '   ', saveSecret)).toBe(false)
    expect(saveSecret).not.toHaveBeenCalled()

    expect(await saveProviderSecret('openai', '  sk-secret-123  ', saveSecret)).toBe(true)
    expect(saveSecret).toHaveBeenCalledWith('openai', 'sk-secret-123')
  })

  it('always builds test_ai_connection requests with an empty api_key so native injects it', () => {
    const groqReq = buildConnectionTestRequest({
      provider: 'groq',
      apiUrl: 'https://ignored.example/v1',
      model: ' qwen/qwen3.8-27b ',
    })
    expect(groqReq).toEqual({
      config: {
        provider: 'groq',
        api_url: findProviderInfo('groq').defaultUrl,
        api_key: '',
        model: 'qwen/qwen3.8-27b',
      },
    })

    const customReq = buildConnectionTestRequest({
      provider: 'openai_compat',
      apiUrl: ' https://my-proxy.example/v1 ',
      model: 'gpt-4o-mini',
    })
    expect(customReq).toEqual({
      config: {
        provider: 'openai_compat',
        api_url: 'https://my-proxy.example/v1',
        api_key: '',
        model: 'gpt-4o-mini',
      },
    })
  })

  it('formats endpoint hosts cleanly for display', () => {
    expect(formatEndpointHost('https://api.groq.com/openai/v1')).toBe('api.groq.com/openai/v1')
    expect(formatEndpointHost('not-a-url')).toBe('not-a-url')
  })

  it('never calls setSetting with an API key anywhere in the settings UI', () => {
    for (const [name, src] of [['PolishTab.tsx', polishTabSource], ['SimpleApp.tsx', simpleAppSource]] as const) {
      expect(src, `${name} must never store an API key in settings`).not.toMatch(/setSetting\s*\(\s*['"][^'"]*apiKey/i)
      expect(src, `${name} must never read cloudAi.apiKey from settings`).not.toMatch(/getSetting\s*\(\s*['"]cloudAi\.apiKey/i)
    }
    expect(polishTabSource).toContain("from '@/services/secrets'")
  })
})
