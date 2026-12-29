import { describe, expect, it } from 'vitest'
import { matchMicrophone, statusNote } from './nativeMode'

describe('low-memory mode', () => {
  it('carries a microphone over only when exactly one Windows device has its name', () => {
    const devices = [{ uid: 'a', name: 'Headset (USB Audio)' }, { uid: 'b', name: 'Mic' }, { uid: 'c', name: 'Mic' }]
    expect(matchMicrophone('Headset (USB Audio) (047f:c053)', devices)).toBe('a')
    expect(matchMicrophone('Mic', devices)).toBe('')
    expect(matchMicrophone('', devices)).toBe('')
  })

  it('says when a restart is due and when another setting blocks it', () => {
    expect(statusNote({ mode: 'classic', enabled: true, blocked: null })).toContain('start the app again')
    expect(statusNote({ mode: 'native', enabled: false, blocked: null })).toContain('start the app again')
    expect(statusNote({ mode: 'classic', enabled: true, blocked: 'history' })).toContain('history is on')
    expect(statusNote({ mode: 'native', enabled: true, blocked: null })).toContain('Experimental')
  })
})
