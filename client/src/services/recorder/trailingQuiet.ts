const WINDOW_SAMPLES = 320 // 20 ms at 16 kHz
const QUIET_SAMPLES = 3200 // 200 ms
const QUIET_RATIO = 0.1
/** Per window. Halves the remembered speech level in about 7 s, so one loud noise does not count forever. */
const PEAK_DECAY = 0.998

/**
 * Tells whether the speaker had already finished when the stop key was pressed.
 *
 * Quiet is relative to the loudest recent speech, so it works for quiet microphones. When background
 * noise is close to speech, or nobody spoke, the answer is "no" and the caller keeps listening for
 * the full tail: the safe direction.
 */
export class TrailingQuiet {
  private peak = 0
  private quiet = 0
  private sum = 0
  private count = 0

  reset() {
    this.peak = this.quiet = this.sum = this.count = 0
  }

  push(frame: Int16Array) {
    for (let i = 0; i < frame.length; i++) {
      this.sum += frame[i] * frame[i]
      if (++this.count < WINDOW_SAMPLES) continue
      const rms = Math.sqrt(this.sum / WINDOW_SAMPLES)
      this.sum = this.count = 0
      this.peak = Math.max(this.peak * PEAK_DECAY, rms)
      this.quiet = rms < this.peak * QUIET_RATIO ? this.quiet + WINDOW_SAMPLES : 0
    }
  }

  get finishedSpeaking(): boolean {
    return this.quiet >= QUIET_SAMPLES
  }
}
