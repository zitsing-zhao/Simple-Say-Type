import { describe, expect, it } from 'vitest'
import { matchMicrophone, modeMessage } from './nativeMode'

describe('low-memory mode', () => {
  it('carries a microphone over only when exactly one Windows device has its name', () => {
    const devices = [{ uid: 'a', name: 'Headset (USB Audio)' }, { uid: 'b', name: 'Mic' }, { uid: 'c', name: 'Mic' }]
    expect(matchMicrophone('Headset (USB Audio) (047f:c053)', devices)).toBe('a')
    expect(matchMicrophone('Mic', devices)).toBe('')
    expect(matchMicrophone('', devices)).toBe('')
  })

  it('says when a restart is due and when another setting blocks it, and nothing otherwise', () => {
    expect(modeMessage({ mode: 'classic', enabled: true, blocked: null })).toMatchObject({ text: expect.stringContaining('starts'), restart: true })
    expect(modeMessage({ mode: 'native', enabled: false, blocked: null })).toMatchObject({ text: expect.stringContaining('stops'), restart: true })
    expect(modeMessage({ mode: 'classic', enabled: true, blocked: 'history' })).toMatchObject({ text: expect.stringContaining('history is on'), restart: false })
    expect(modeMessage({ mode: 'native', enabled: true, blocked: null })).toBeNull()
    expect(modeMessage({ mode: 'classic', enabled: false, blocked: 'history' })).toBeNull()
  })
})
