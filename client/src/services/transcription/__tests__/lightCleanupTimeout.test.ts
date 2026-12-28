import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { ActiveAppContext, TextContext } from '@/types/appContext'
import {
  AI_PROVIDER_LIST,
  POLISH_TIMEOUT_MS,
  detectWritingContext,
  type AiProviderId,
  type PolishOptions,
  type VocabularyEntry,
} from '../../polish'
import { polishWithClientAi } from '../clientAiPolish'
import { resolveAiPolicy } from '../aiPolicy'
import { LIGHT_CLEANUP_PROMPT, LIGHT_CLEANUP_TIMEOUT_MS, VOICE_EDIT_PROMPT } from '../lightPrompts'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  getSetting: vi.fn(),
  hasApiKey: vi.fn(),
  log: vi.fn(),
}))

vi.mock('../../store', () => ({ getSetting: (...args: unknown[]) => mocks.getSetting(...args) }))
vi.mock('../../secrets', () => ({ hasApiKey: (...args: unknown[]) => mocks.hasApiKey(...args) }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => mocks.invoke(...args) }))
vi.mock('../../debugLog', () => ({
  addRuntimeEvent: (...args: unknown[]) => mocks.log(...args),
  AI_LOG_SOURCE: 'ai',
  AI_EVENT_REQUEST: 'request',
  AI_EVENT_OUTCOME: 'outcome',
}))

const vocab: VocabularyEntry[] = [
  { id: '1', term: 'Tauri', aliases: ['tory'], match: 'always' },
  { id: '2', term: 'Claude', aliases: ['Cloud'], match: 'context' },
  { id: '3', term: 'UnusedSecretWord', aliases: ['never_seen'], match: 'context' },
]

const livePolicy = (aiEnabled = true) => resolveAiPolicy({
  workMode: 'local',
  aiEnabled,
  aiMinDurationSec: 0,
  serverAiSource: 'custom',
  audioDurationSec: 12,
})

function setSettings(overrides: Record<string, unknown> = {}) {
  mocks.getSetting.mockImplementation(async (key: string, fallback: unknown) =>
    key in overrides ? overrides[key] : fallback,
  )
}

function runPolish(
  asrText: string,
  polish: PolishOptions,
  extra: {
    aiEnabled?: boolean
    appContext?: ActiveAppContext
    isCurrent?: () => boolean
    aiTimeoutMs?: number
    aiTimeoutFixed?: boolean
  } = {},
) {
  return polishWithClientAi({
    asrText,
    startOptions: {
      runId: 1,
      polish,
      appContext: extra.appContext,
      aiTimeoutMs: extra.aiTimeoutMs ?? POLISH_TIMEOUT_MS,
      aiTimeoutFixed: extra.aiTimeoutFixed ?? true,
    },
    policy: livePolicy(extra.aiEnabled ?? true),
    outcomeContext: { operationId: crypto.randomUUID(), trigger: 'live' },
    logSource: 'local',
    isCurrent: extra.isCurrent,
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  setSettings({ 'cloudAi.provider': 'groq' })
  mocks.hasApiKey.mockResolvedValue(true)
})

afterEach(() => {
  vi.useRealTimers()
})

describe('opt-in quota fallback', () => {
  const smart = { style: 'smart', context: 'neutral', vocabulary: vocab } as const
  const settings = { 'cloudAi.quotaFallbackEnabled': true, 'cloudAi.backupMonthlyCapCents': 100 }
  const ok = { text: 'Hello.', elapsed_ms: 10 }
  const failure = (status: number, limits = {}) => JSON.stringify({ status, limits })
  const providers = () => mocks.invoke.mock.calls.map(([, arg]) => arg.request.ai_config.provider)
  beforeEach(() => {
    setSettings(settings)
    mocks.invoke.mockReset().mockResolvedValue(ok)
  })

  it.each([0, -1, 0.1, 10001, '10', NaN])('no backup for invalid cap %s', async cap => {
    setSettings({ ...settings, 'cloudAi.backupMonthlyCapCents': cap })
    mocks.invoke.mockRejectedValueOnce(failure(503))
    await runPolish('hello', smart)
    expect(providers()).toEqual(['groq'])
  })

  it('respects disabled, custom model and Raw', async () => {
    mocks.invoke.mockRejectedValue(failure(503))
    setSettings({ ...settings, 'cloudAi.quotaFallbackEnabled': false })
    await runPolish('hello', smart)
    setSettings({ ...settings, 'cloudAi.model': 'other' })
    await runPolish('hello', smart)
    setSettings(settings)
    await runPolish('hello', { ...smart, style: 'raw' })
    expect(providers()).toEqual(['groq', 'groq'])
  })

  it.each(['smart', 'light'] as const)('short %s uses sequential managed keys', async style => {
    mocks.invoke.mockRejectedValueOnce(failure(503))
    const result = await runPolish('hello', { ...smart, style })
    expect(providers()).toEqual(['groq', 'openrouter'])
    expect(mocks.hasApiKey.mock.calls).toEqual([['groq'], ['openrouter']])
    expect(result).toMatchObject({ llmText: 'Hello.', aiProvider: 'openrouter' })
    const requests = mocks.invoke.mock.calls.map(([, arg]) => arg.request)
    expect(requests.map(r => r.ai_config.model)).toEqual(['qwen/qwen3.8-27b', 'deepseek/deepseek-v4.1-flash'])
    expect(requests[0].quota_deadline_ms).toBe(requests[1].quota_deadline_ms)
    for (const r of requests) expect(r).toMatchObject({ text_context: null, ai_config: { api_key: '' }, backup_cap_cents: 100 })
  })

  it.each(['offline', 'timeout', failure(400), failure(401), failure(403), 'secret_marker'])('stops on %s', async err => {
    mocks.invoke.mockRejectedValueOnce(err)
    expect((await runPolish('tory', smart))?.llmText).toBe('Tauri')
    expect(providers()).toEqual(['groq'])
    expect(JSON.stringify(mocks.log.mock.calls)).not.toContain('secret_marker')
    if (err.includes('401') || err.includes('403')) expect(JSON.stringify(mocks.log.mock.calls)).toContain('saved API key')
  })

  it('preserves the selection when backup budget is exhausted and sends only the edit', async () => {
    mocks.invoke.mockRejectedValueOnce(failure(502)).mockRejectedValueOnce('budget')
    const result = await polishWithClientAi({
      asrText: 'shorten', policy: livePolicy(), logSource: 'local',
      outcomeContext: { operationId: crypto.randomUUID(), trigger: 'live' },
      startOptions: { runId: 1, systemPrompt: VOICE_EDIT_PROMPT,
        textContext: { source: 'private', selectedText: 'Original.', textBefore: 'private', textAfter: 'private', selectionTruncated: false } },
    })
    expect(result).toMatchObject({ llmText: 'Original.', contextApplied: false })
    expect(providers()).toEqual(['groq', 'openrouter'])
    for (const [, arg] of mocks.invoke.mock.calls) expect(arg.request.text_context).toEqual({ selectedText: 'Original.' })
    expect(JSON.stringify(mocks.invoke.mock.calls)).not.toContain('"private"')
  })

  it('lets a slow voice edit finish within its usual limit', async () => {
    vi.useFakeTimers()
    mocks.invoke.mockImplementationOnce(() => new Promise(resolve => setTimeout(() => resolve({ text: 'Short.', elapsed_ms: 3000 }), 3000)))
    const result = polishWithClientAi({
      asrText: 'shorten', policy: livePolicy(), logSource: 'local',
      outcomeContext: { operationId: crypto.randomUUID(), trigger: 'live' },
      startOptions: { runId: 1, systemPrompt: VOICE_EDIT_PROMPT,
        textContext: { source: 'uia', selectedText: 'Original.', textBefore: '', textAfter: '', selectionTruncated: false } },
    })
    await vi.advanceTimersByTimeAsync(3000)
    expect(await result).toMatchObject({ llmText: 'Short.', contextApplied: true, aiProvider: 'groq' })
  })

  it('reports an OpenRouter account without credit and keeps the local text', async () => {
    mocks.invoke.mockRejectedValueOnce(failure(503)).mockRejectedValueOnce(failure(402))
    expect((await runPolish('tory', smart))?.llmText).toBe('Tauri')
    expect(JSON.stringify(mocks.log.mock.calls)).toContain('"credit"')
  })

  it('rechecks cancellation after credential lookup', async () => {
    let current = true
    mocks.invoke.mockRejectedValueOnce(failure(503))
    mocks.hasApiKey.mockResolvedValueOnce(true).mockImplementationOnce(async () => { current = false; return true })
    expect(await runPolish('hello', smart, { isCurrent: () => current })).toBeNull()
    expect(providers()).toEqual(['groq'])
  })

  it('uses only the remaining 200 ms and ignores late success', async () => {
    vi.useFakeTimers()
    mocks.invoke.mockImplementationOnce(() => new Promise((_, reject) => setTimeout(() => reject(failure(503)), 1800)))
      .mockImplementationOnce(() => new Promise(resolve => setTimeout(() => resolve(ok), 300)))
    const result = runPolish('hello', smart)
    await vi.advanceTimersByTimeAsync(2000)
    expect(await result).toMatchObject({ llmText: 'hello', aiStatus: 'failed', aiReason: 'call_timeout' })
    await vi.advanceTimersByTimeAsync(500)
    expect(providers()).toEqual(['groq', 'openrouter'])
  })

  it('honors exhaustion on a successful response', async () => {
    vi.useFakeTimers()
    mocks.invoke.mockResolvedValueOnce({ ...ok, quota_status: failure(200, {
      'x-ratelimit-remaining-tokens': '0', 'x-ratelimit-reset-tokens': '2s',
    }) })
    await runPolish('hello', smart)
    await runPolish('hello', smart)
    expect(providers()).toEqual(['groq', 'openrouter'])
    await vi.advanceTimersByTimeAsync(2000)
  })

  it('skips both exhausted providers until their respective resets', async () => {
    vi.useFakeTimers()
    await vi.advanceTimersByTimeAsync(3000)
    mocks.invoke.mockRejectedValueOnce(failure(429, { 'retry-after': '2', 'x-ratelimit-reset-requests': '1m2s' }))
      .mockRejectedValueOnce(failure(429, { 'x-ratelimit-reset': String(Date.now() + 5000) }))
    await runPolish('hello', smart)
    await vi.advanceTimersByTimeAsync(3000)
    await runPolish('hello', smart)
    expect(providers()).toEqual(['groq', 'openrouter'])
    await vi.advanceTimersByTimeAsync(3000)
    await runPolish('hello', smart)
    await vi.advanceTimersByTimeAsync(56000)
    await runPolish('hello', smart)
    expect(providers()).toEqual(['groq', 'openrouter', 'openrouter', 'groq'])
  })
})

describe('light cleanup fallback (legacy systemPrompt path)', () => {
  const raw = '嗯 deploy the API 到 staging '.repeat(40)
  const cleanup = () => polishWithClientAi({
    asrText: raw,
    startOptions: {
      runId: 1,
      systemPrompt: LIGHT_CLEANUP_PROMPT,
      selectionAiConfig: { provider: 'groq', apiUrl: 'https://api.example/v1', apiKey: 'should-not-be-sent', model: 'm' },
      aiTimeoutMs: LIGHT_CLEANUP_TIMEOUT_MS,
      aiTimeoutFixed: true,
    },
    policy: livePolicy(true),
    outcomeContext: { operationId: crypto.randomUUID(), trigger: 'live' },
    logSource: 'local',
  })

  it('gives up after two seconds even for long text and returns the raw transcript', async () => {
    vi.useFakeTimers()
    mocks.invoke.mockReturnValue(new Promise(() => { }))
    const pending = cleanup()
    await vi.advanceTimersByTimeAsync(1_950)
    let settled = false
    void pending.then(() => { settled = true })
    await vi.advanceTimersByTimeAsync(0)
    expect(settled).toBe(false)
    await vi.advanceTimersByTimeAsync(100)
    expect((await pending)?.llmText).toBe(raw)
  })

  it('returns the raw transcript when offline', async () => {
    mocks.invoke.mockRejectedValue(new Error('network unreachable'))
    expect((await cleanup())?.llmText).toBe(raw)
  })
})

describe('polish request path, privacy, and credential handling', () => {
  it.each<AiProviderId>(AI_PROVIDER_LIST.map((p) => p.id))(
    'sends api_key: "" and checks hasApiKey for %s without ever reading cloudAi.apiKey',
    async (provider) => {
      setSettings({
        'cloudAi.provider': provider,
        'cloudAi.apiUrl': provider === 'openai_compat' ? 'https://custom.example.invalid/v1' : '',
        'cloudAi.model': provider === 'openai_compat' ? 'custom-model' : '',
        'cloudAi.apiKey': 'LEGACY_PLAINTEXT_SECRET',
      })
      mocks.invoke.mockResolvedValue({ text: 'Build with Tauri and ask Claude.', elapsed_ms: 80 })

      const res = await runPolish('build with tory and ask Cloud', {
        style: 'smart',
        context: 'coding',
        vocabulary: vocab,
      })

      expect(res?.llmText).toBe('Build with Tauri and ask Claude.')
      expect(mocks.hasApiKey).toHaveBeenCalledWith(provider)
      expect(mocks.getSetting.mock.calls.map(([k]) => k)).not.toContain('cloudAi.apiKey')
      expect(mocks.invoke).toHaveBeenCalledTimes(1)

      const payload = mocks.invoke.mock.calls[0][1] as { request: { ai_config: { api_key: string; provider: string } } }
      expect(payload.request.ai_config.provider).toBe(provider)
      expect(payload.request.ai_config.api_key).toBe('')
      expect(JSON.stringify(mocks.invoke.mock.calls)).not.toContain('LEGACY_PLAINTEXT_SECRET')
    },
  )

  it('full serialized request contains only the category, never app name, window title, URL, surrounding text, or unmatched vocabulary', async () => {
    const app: ActiveAppContext = {
      processName: 'Cursor.exe',
      exePath: 'C:\\Users\\alice\\AppData\\Cursor\\Cursor.exe',
      windowTitle: 'secret-client-repo - https://internal.corp/pr/99 - Cursor',
      focusedName: 'Editor Input',
      textContext: {
        source: 'uia',
        textBefore: 'SURROUNDING_BEFORE_SECRET',
        selectedText: 'SURROUNDING_SELECTED_SECRET',
        textAfter: 'SURROUNDING_AFTER_SECRET',
        selectionTruncated: false,
      },
    }
    const category = detectWritingContext(app)
    expect(category).toBe('coding')

    setSettings({
      'cloudAi.provider': 'openai_compat',
      'cloudAi.apiUrl': 'https://private-relay.internal/v1',
      'cloudAi.model': 'fast-model',
    })
    mocks.invoke.mockResolvedValue({ text: 'Ask Claude about Tauri.', elapsed_ms: 50 })

    await runPolish('ask Cloud about tory', {
      style: 'smart',
      context: category,
      vocabulary: vocab,
    }, { appContext: app })

    expect(mocks.invoke).toHaveBeenCalledTimes(1)
    const serializedRequest = JSON.stringify(mocks.invoke.mock.calls[0])
    expect(serializedRequest).toContain('coding')
    expect(serializedRequest).toContain('"text":"ask Cloud about Tauri"')
    expect(serializedRequest).toContain('Claude')
    for (const leaked of [
      'Cursor.exe',
      'secret-client-repo',
      'internal.corp',
      'SURROUNDING_BEFORE_SECRET',
      'SURROUNDING_SELECTED_SECRET',
      'SURROUNDING_AFTER_SECRET',
      'UnusedSecretWord',
      'never_seen',
    ]) {
      expect(serializedRequest).not.toContain(leaked)
    }

    // Logs must never contain text, keys, prompts, vocabulary, or custom address
    const serializedLogs = JSON.stringify(mocks.log.mock.calls)
    for (const leaked of [
      'ask Cloud about',
      'Tauri',
      'Claude',
      'private-relay.internal',
      'UnusedSecretWord',
      'You polish dictated text',
    ]) {
      expect(serializedLogs).not.toContain(leaked)
    }
  })

  it('voice edit keeps using VOICE_EDIT_PROMPT and textContext with polish unset', async () => {
    const textContext: TextContext = {
      source: 'uia',
      textBefore: '',
      selectedText: 'Original paragraph.',
      textAfter: '',
      selectionTruncated: false,
    }
    mocks.invoke.mockResolvedValue({ text: 'Shorter paragraph.', elapsed_ms: 40 })

    const result = await polishWithClientAi({
      asrText: 'make it shorter',
      startOptions: {
        runId: 1,
        systemPrompt: VOICE_EDIT_PROMPT,
        textContext,
      },
      policy: livePolicy(true),
      outcomeContext: { operationId: crypto.randomUUID(), trigger: 'live' },
      logSource: 'local',
    })

    expect(result).toMatchObject({ llmText: 'Shorter paragraph.', contextApplied: true, aiStatus: 'applied' })
    const sent = mocks.invoke.mock.calls[0][1] as { request: { system_prompt: string; text_context: TextContext; ai_config: { api_key: string } } }
    expect(sent.request.system_prompt).toBe(VOICE_EDIT_PROMPT)
    expect(sent.request.text_context).toEqual(textContext)
    expect(sent.request.ai_config.api_key).toBe('')
  })
})

describe('fallback paths and late replies', () => {
  const input = 'build with tory and ask Cloud'
  const expectedLocalText = 'build with Tauri and ask Cloud'

  it('raw style makes zero AI calls and still inserts locally corrected PreparedPolish.text', async () => {
    const res = await runPolish(input, { style: 'raw', context: 'coding', vocabulary: vocab }, { aiEnabled: false })
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(mocks.hasApiKey).not.toHaveBeenCalled()
    expect(res).toMatchObject({ llmText: expectedLocalText, aiStatus: 'skipped', aiAttempted: false })
  })

  it('raw style makes zero AI calls even when policy.allowCall is true', async () => {
    const res = await runPolish(input, { style: 'raw', context: 'coding', vocabulary: vocab }, { aiEnabled: true })
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(res).toMatchObject({ llmText: expectedLocalText, aiStatus: 'skipped', aiAttempted: false })
  })

  it('falls back to PreparedPolish.text when no API key is saved', async () => {
    mocks.hasApiKey.mockResolvedValue(false)
    const res = await runPolish(input, { style: 'smart', context: 'neutral', vocabulary: vocab })
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(res).toMatchObject({ llmText: expectedLocalText, aiStatus: 'unavailable', aiReason: 'config_incomplete', aiAttempted: false })
  })

  it('falls back to PreparedPolish.text when custom provider is missing URL or model', async () => {
    setSettings({ 'cloudAi.provider': 'openai_compat', 'cloudAi.apiUrl': '', 'cloudAi.model': '' })
    const res = await runPolish(input, { style: 'smart', context: 'neutral', vocabulary: vocab })
    expect(mocks.invoke).not.toHaveBeenCalled()
    expect(res).toMatchObject({ llmText: expectedLocalText, aiStatus: 'unavailable', aiReason: 'config_incomplete' })
  })

  it.each<[string, () => void, string]>([
    ['provider error', () => mocks.invoke.mockRejectedValue(new Error('sayit_error:provider_unreachable:https://secret-host.internal failed')), 'call_failed'],
    ['empty output', () => mocks.invoke.mockResolvedValue({ text: '   ', elapsed_ms: 20 }), 'empty_output'],
    ['answer instead of edit (too long)', () => mocks.invoke.mockResolvedValue({ text: 'Tauri is a framework for building tiny, fast binaries for all major desktop platforms using Rust and web frontends, and Claude is an AI assistant.', elapsed_ms: 20 }), 'call_failed'],
    ['assistant refusal', () => mocks.invoke.mockResolvedValue({ text: "I'm sorry, I cannot help with that request.", elapsed_ms: 20 }), 'call_failed'],
    ['unrelated concise answer', () => mocks.invoke.mockResolvedValue({ text: 'Paris.', elapsed_ms: 20 }), 'call_failed'],
  ])('falls back to PreparedPolish.text on %s without leaking details to logs', async (_label, setup, expectedReason) => {
    setup()
    const res = await runPolish(input, { style: 'smart', context: 'neutral', vocabulary: vocab })
    expect(mocks.invoke).toHaveBeenCalledTimes(1)
    expect(res).toMatchObject({ llmText: expectedLocalText, aiStatus: 'failed', aiReason: expectedReason, aiAttempted: true })
    const logged = JSON.stringify(mocks.log.mock.calls)
    expect(logged).not.toContain('secret-host.internal')
    expect(logged).not.toContain('build with Tauri')
  })

  it('enforces 2s hard limit and ignores a late reply that resolves afterwards', async () => {
    vi.useFakeTimers()
    let resolveLate!: (value: { text: string; elapsed_ms: number }) => void
    mocks.invoke.mockImplementation(() => new Promise((resolve) => { resolveLate = resolve }))

    const pending = runPolish(input, { style: 'smart', context: 'coding', vocabulary: vocab })

    await vi.advanceTimersByTimeAsync(1_999)
    let settled = false
    void pending.then(() => { settled = true })
    await vi.advanceTimersByTimeAsync(0)
    expect(settled).toBe(false)

    await vi.advanceTimersByTimeAsync(1)
    const result = await pending
    expect(result).toMatchObject({ llmText: expectedLocalText, aiStatus: 'failed', aiReason: 'call_timeout', aiAttempted: true })
    expect(mocks.invoke).toHaveBeenCalledTimes(1)

    const logCountAtTimeout = mocks.log.mock.calls.length
    // Late reply arrives 3 seconds later and must be completely ignored.
    resolveLate({ text: 'LATE REPLY THAT MUST NOT BE USED', elapsed_ms: 5_000 })
    await vi.advanceTimersByTimeAsync(3_000)
    expect(mocks.log.mock.calls.length).toBe(logCountAtTimeout)
  })

  it('ignores a late rejection after 2s timeout without unhandled rejection', async () => {
    vi.useFakeTimers()
    let rejectLate!: (err: Error) => void
    mocks.invoke.mockImplementation(() => new Promise((_, reject) => { rejectLate = reject }))

    const pending = runPolish(input, { style: 'smart', context: 'coding', vocabulary: vocab })
    await vi.advanceTimersByTimeAsync(POLISH_TIMEOUT_MS)
    const result = await pending
    expect(result).toMatchObject({ llmText: expectedLocalText, aiReason: 'call_timeout' })

    const logCountAtTimeout = mocks.log.mock.calls.length
    rejectLate(new Error('late socket reset'))
    await vi.advanceTimersByTimeAsync(100)
    expect(mocks.log.mock.calls.length).toBe(logCountAtTimeout)
  })

  it('discards the reply when the dictation run was canceled before the AI returned', async () => {
    let active = true
    let resolveCall!: (value: { text: string; elapsed_ms: number }) => void
    mocks.invoke.mockImplementation(() => new Promise((resolve) => { resolveCall = resolve }))

    const pending = runPolish(input, { style: 'smart', context: 'coding', vocabulary: vocab }, { isCurrent: () => active })
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledTimes(1))
    active = false
    resolveCall({ text: 'Build with Tauri and ask Claude.', elapsed_ms: 300 })

    expect(await pending).toBeNull()
  })
})
