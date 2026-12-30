import { describe, expect, it } from 'vitest'
import { DEFAULTS } from '@/services/defaults'
import { CLOUD_SPEECH_KEY, SPEECH_MODEL_KEY, qwenMessage, speechModel } from './cloudSpeech'

describe('cloud speech', () => {
  const status = { mode: 'native', enabled: true, blocked: null } as const
  const on = { enabled: true, keySaved: true, status, problem: null }

  it('is off by default', () => {
    expect(DEFAULTS[CLOUD_SPEECH_KEY]).toBe(false)
  })

  it('keeps 3.1 unless 4 was selected', () => {
    expect(DEFAULTS[SPEECH_MODEL_KEY]).toBe('qwen-3.1')
    expect(speechModel(undefined)).toBe('qwen-3.1')
    expect(speechModel('unknown')).toBe('qwen-3.1')
    expect(speechModel('qwen-4')).toBe('qwen-4')
    expect(speechModel('qwen-3.1')).toBe('qwen-3.1')
  })

  it('says when it is on but not in use, with what fixes it', () => {
    expect(qwenMessage({ ...on, enabled: false, problem: 'key' })).toBeNull()
    expect(qwenMessage({ ...on, status: { ...status, mode: 'classic', enabled: false } })?.fix).toBe('mode')
    expect(qwenMessage({ ...on, status: { ...status, mode: 'classic' } })?.fix).toBe('restart')
    expect(qwenMessage({ ...on, status: { mode: 'classic', enabled: true, blocked: 'history' } })?.text).toContain('history is on')
    expect(qwenMessage({ ...on, keySaved: false })?.fix).toBe('key')
    expect(qwenMessage({ ...on, problem: 'key' })).toMatchObject({ text: expect.stringContaining('Singapore'), fix: 'key' })
    expect(qwenMessage({ ...on, problem: 'slow' })?.fix).toBeNull()
    expect(qwenMessage(on)).toBeNull()
  })
})
