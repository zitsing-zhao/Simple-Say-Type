import { describe, expect, it } from 'vitest'
import { DEFAULTS } from '@/services/defaults'
import { CLOUD_SPEECH_KEY, cloudSpeechNote } from './cloudSpeech'

describe('cloud speech', () => {
  const on = { native: true, enabled: true, keySaved: true, problem: null }

  it('is off by default', () => {
    expect(DEFAULTS[CLOUD_SPEECH_KEY]).toBe(false)
  })

  it('says when it is on but not in use', () => {
    expect(cloudSpeechNote({ ...on, enabled: false, problem: 'key' })).toContain('Off')
    expect(cloudSpeechNote({ ...on, native: false })).toContain('Low-memory mode')
    expect(cloudSpeechNote({ ...on, keySaved: false })).toContain('add a key')
    expect(cloudSpeechNote({ ...on, problem: 'key' })).toContain('Singapore')
    expect(cloudSpeechNote(on)).toContain('On.')
  })
})
