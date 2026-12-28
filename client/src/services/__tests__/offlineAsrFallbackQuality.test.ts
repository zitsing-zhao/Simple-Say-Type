import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { TextContext } from '@/types/appContext'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  getSetting: vi.fn(),
  hasApiKey: vi.fn(),
  addRuntimeEvent: vi.fn(),
}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => mocks.invoke(...args),
}))
vi.mock('../secrets', () => ({
  hasApiKey: (...args: unknown[]) => mocks.hasApiKey(...args),
}))
vi.mock('../store', () => ({
  getSetting: (...args: unknown[]) => mocks.getSetting(...args),
  setSetting: vi.fn(),
}))
vi.mock('../debugLog', () => ({
  addRuntimeEvent: (...args: unknown[]) => mocks.addRuntimeEvent(...args),
  AI_LOG_SOURCE: 'ai',
  AI_EVENT_REQUEST: 'request',
  AI_EVENT_OUTCOME: 'outcome',
}))

import {
  convertChineseNumbers,
  normalizeChinesePunctuation,
  restoreHotwordSpacing,
} from '../textPostProcess'
import { checkPolishPlausibility, preparePolish, type VocabularyEntry } from '../polish'
import { __resetAiOutcomeLogDedupe, resolveAiPolicy } from '../transcription/aiPolicy'
import { polishWithClientAi } from '../transcription/clientAiPolish'

describe('Wave 1 offline SenseVoice ITN-on / ITN-off / two-pass post-processing & fallback quality', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    __resetAiOutcomeLogDedupe()
    mocks.hasApiKey.mockResolvedValue(true)
    mocks.getSetting.mockImplementation(async (key: string, fallback: unknown) => {
      if (key === 'cloudAi.provider') return 'groq'
      if (key === 'cloudAi.model') return 'qwen/qwen3.8-27b'
      if (key === 'cloudAi.quotaFallbackEnabled') return false
      return fallback
    })
  })

  describe('punctuation, numbers, dates, and currency limitations across ITN modes', () => {
    it('demonstrates why ITN-off alone loses digit-by-digit years/routes and punctuation even after convertChineseNumbers', () => {
      // In ITN-off only some amounts (一百元) normalize; 五元 and 十分钟 stay as spoken,
      // and digit-by-digit years (二零一一年), single-digit months (八月), and route numbers (四零三路)
      // lack place-value units and intentionally stay unformatted, with zero sentence punctuation.
      const itnOffDateCurrency = '该项目于二零一一年八月完工近期包括新版五元和一百元纸币麻烦把缓存改成十分钟'
      const postProcessed = convertChineseNumbers(normalizeChinesePunctuation(itnOffDateCurrency))

      expect(postProcessed).toContain('五元和100元') // single digits before 元 stay as spoken
      expect(postProcessed).toContain('十分钟')
      expect(postProcessed).toContain('二零一一年八月')
      expect(postProcessed).not.toMatch(/[，。]/)

      // Two-pass Latin repair keeps Pass 1 (ITN-on) dates, currency, and punctuation intact.
      const twoPassRepaired = '该项目于2011年8月完工，近期包括新版5元和100元纸币，麻烦把read的缓存时间改成10分钟。'
      expect(convertChineseNumbers(normalizeChinesePunctuation(twoPassRepaired))).toBe(twoPassRepaired)
    })

    it('preserves SenseVoice ITN-on English numbers/dates without corrupting commas or decimals during punctuation normalization', () => {
      expect(normalizeChinesePunctuation('Invoice $19.99 due on 2026-12-28, total 3,500 元.')).toBe(
        'Invoice $19.99 due on 2026-12-28, total 3,500 元.',
      )
      // Known SenseVoice ITN glitches ('1,50', 'be3 to2.') pass through unchanged unless fixed upstream.
      expect(normalizeChinesePunctuation('Between 1,50 and 200 copies, ratio said to be3 to2.')).toBe(
        'Between 1,50 and 200 copies, ratio said to be3 to2.',
      )
    })
  })

  describe('technical term casing and compound recovery after two-pass Latin repair', () => {
    const hotwords = ['TypeScript', 'WebSocket', 'WebAssembly', 'GitHub', 'PostgreSQL', 'GraphQL', 'JSON']

    it('recovers camelCase and compound spacing on repaired Latin words when hotwords are configured', () => {
      expect(
        restoreHotwordSpacing(
          '先运行typescript编译器，再检查github上的Web assembly模块和web socket重连。',
          hotwords,
        ),
      ).toBe('先运行TypeScript编译器，再检查GitHub上的WebAssembly模块和web socket重连。')

      // Leading capital matches split compound ('Web socket' -> 'WebSocket'), while lowercase 'web socket'
      // intentionally stays untouched so ordinary lowercase prose ('say it') is never merged by mistake.
      expect(
        restoreHotwordSpacing('Use the Web socket Endpoint and check the GitHub workflow.', hotwords),
      ).toBe('Use the WebSocket Endpoint and check the GitHub workflow.')
    })

    it('documents why acronym-corrupted Pass 2 outputs (Jo and / J s n / memory) cannot be rescued by hotword spacing alone', () => {
      expect(restoreHotwordSpacing('Send the Jo and payload.', hotwords)).toBe('Send the Jo and payload.')
      expect(restoreHotwordSpacing('把返回值改成J s n格式。', hotwords)).toBe('把返回值改成J s n格式。')
    })
  })

  describe('Dictate vs Voice Edit fallback protections on raw/repaired offline transcripts', () => {
    const vocab: VocabularyEntry[] = [
      { id: 'v1', term: 'Redis', aliases: ['readds', 'readies'], match: 'always' },
      { id: 'v2', term: 'Tauri', aliases: ['Tai', 'Tri'], match: 'always' },
    ]

    it('falls back to locally vocabulary-corrected offline transcript when AI polish is raw, times out, fails, or is rejected as implausible', async () => {
      const offlineRepaired = 'Tri calls the Rust Command and caches in readies.'
      const rawPrepared = preparePolish(offlineRepaired, {
        style: 'raw',
        context: 'coding',
        vocabulary: vocab,
      })
      expect(rawPrepared).toEqual({
        text: 'Tauri calls the Rust Command and caches in Redis.',
        request: null,
      })

      const policy = resolveAiPolicy({
        workMode: 'local',
        aiEnabled: true,
        aiMinDurationSec: 0,
        serverAiSource: 'managed',
        audioDurationSec: 5.2,
      })

      // 1) Cloud polish fails -> safe Dictate fallback keeps local always-vocab corrections + offline punctuation
      mocks.invoke.mockRejectedValueOnce(new Error('sayit_error:provider_timeout:upstream timed out'))
      const onFailure = await polishWithClientAi({
        asrText: offlineRepaired,
        startOptions: {
          runId: 11,
          polish: { style: 'smart', context: 'coding', vocabulary: vocab },
        },
        policy,
        outcomeContext: { operationId: 'wave1-dictate-fail', trigger: 'live' },
        logSource: 'local',
      })
      expect(onFailure).toMatchObject({
        llmText: 'Tauri calls the Rust Command and caches in Redis.',
        aiStatus: 'failed',
        aiAttempted: true,
      })

      // 2) Cloud polish hallucinates an assistant reply -> plausibility guard rejects and falls back safely
      const implausibleReply = 'Sure, here is the polished text: Tauri calls the Rust command.'
      expect(checkPolishPlausibility(rawPrepared.text, implausibleReply, vocab)).toEqual({
        ok: false,
        reason: 'assistant_reply',
      })
      mocks.invoke.mockResolvedValueOnce({ text: implausibleReply, elapsed_ms: 85 })
      const onRejected = await polishWithClientAi({
        asrText: offlineRepaired,
        startOptions: {
          runId: 12,
          polish: { style: 'smart', context: 'coding', vocabulary: vocab },
        },
        policy,
        outcomeContext: { operationId: 'wave1-dictate-guard', trigger: 'live' },
        logSource: 'local',
      })
      expect(onRejected).toMatchObject({
        llmText: 'Tauri calls the Rust Command and caches in Redis.',
        aiStatus: 'failed',
      })
    })

    it('keeps Voice Edit selection no-op fallback intact when AI polish fails or lacks credentials', async () => {
      const selectedContext: TextContext = {
        source: 'uia',
        textBefore: '',
        selectedText: 'const timeoutMs = 150;',
        textAfter: '',
        selectionTruncated: false,
      }
      const policy = resolveAiPolicy({
        workMode: 'local',
        aiEnabled: true,
        aiMinDurationSec: 0,
        serverAiSource: 'managed',
        selectionAiOverride: true,
        audioDurationSec: 3.4,
      })

      mocks.invoke.mockRejectedValueOnce(new Error('network reset'))
      const failedEdit = await polishWithClientAi({
        asrText: 'change 150 to 300',
        startOptions: { runId: 21, textContext: selectedContext },
        policy,
        outcomeContext: { operationId: 'wave1-voice-edit-fail', trigger: 'live' },
        logSource: 'local',
      })
      // Never overwrites selected code/text with the raw spoken command when Voice Edit fails
      expect(failedEdit).toMatchObject({
        llmText: 'const timeoutMs = 150;',
        contextApplied: false,
        aiStatus: 'failed',
      })
    })
  })
})
