import { describe, expect, it } from 'vitest'
import englishClip from '../../../../src-tauri/resources/test_en.wav?inline'
import chineseClip from '../../../../src-tauri/resources/test_zh.wav?inline'
import { TrailingQuiet } from '../trailingQuiet'

/** Vite inlines the clip as a data URL; this project has no Node types for reading files. */
function samples(dataUrl: string): Int16Array {
  const bytes = Uint8Array.from(atob(dataUrl.slice(dataUrl.indexOf(',') + 1)), (c) => c.charCodeAt(0))
  let at = 0
  while (String.fromCharCode(...bytes.subarray(at, at + 4)) !== 'data') at++
  const pcm = bytes.slice(at + 8)
  return new Int16Array(pcm.buffer, 0, pcm.length >> 1)
}

/** Times (ms) at which a stop would skip the tail, checked every 20 ms. */
function skipTimes(audio: Int16Array, gain = 1, noise = 0): number[] {
  const quiet = new TrailingQuiet()
  const out: number[] = []
  let seed = 1
  for (let at = 0; at + 320 <= audio.length; at += 320) {
    const frame = audio.slice(at, at + 320).map((s) => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
      return s * gain + (seed / 0x80000000 - 1) * noise
    })
    // Same block size as the audio worklet.
    for (let i = 0; i < 320; i += 128) quiet.push(frame.subarray(i, i + 128))
    if (quiet.finishedSpeaking) out.push(at / 16 + 20)
  }
  return out
}

describe('TrailingQuiet', () => {
  // Pauses in test_en.wav (ms), measured from its 20 ms levels. Everything else is speech.
  const pauses = [[2480, 3500], [5980, 6400], [8160, 8620], [10080, 10840]]

  it.each([1, 0.05])('on real speech only triggers inside pauses (gain %s)', (gain) => {
    const times = skipTimes(samples(englishClip), gain)
    expect(times.length).toBeGreaterThan(20)
    for (const t of times) expect(pauses.some(([from, to]) => t >= from + 200 && t <= to), `${t} ms`).toBe(true)
  })

  it('keeps the full tail when noise is close to the speech level', () => {
    expect(skipTimes(samples(chineseClip), 1, 200)).toEqual([])
  })

  it('never triggers without speech, and forgets the last recording', () => {
    const quiet = new TrailingQuiet()
    quiet.push(new Int16Array(16000))
    expect(quiet.finishedSpeaking).toBe(false)
    quiet.push(new Int16Array(3200).fill(5000))
    quiet.push(new Int16Array(3200))
    expect(quiet.finishedSpeaking).toBe(true)
    quiet.reset()
    expect(quiet.finishedSpeaking).toBe(false)
  })
})
