type Stage = 'providerStart' | 'firstPcm' | 'firstCaption' | 'stop' | 'providerStop'
  | 'asrFinal' | 'providerFinal' | 'insertDispatched' | 'insertReturned' | 'insertVerified'

/** One opt-in trace in the main WebView. Only relative milliseconds leave this object. */
export class StageProfile {
  private readonly origin = performance.now()
  private readonly times: Partial<Record<Stage | 'keyToStart' | 'polish', number>> = {}

  static begin(keyTimestamp?: number) {
    if ((globalThis as { __SST_PROFILE__?: boolean }).__SST_PROFILE__ !== true) return
    const profile = new StageProfile()
    // Only PTT has a native event timestamp. Never retain the wall clock or event.
    if (typeof keyTimestamp === 'number') {
      const delay = Date.now() - keyTimestamp
      if (delay >= 0 && delay < 60_000) profile.times.keyToStart = Math.round(delay)
    }
    return profile
  }

  mark(stage: Stage) {
    this.times[stage] ??= Math.round(performance.now() - this.origin)
  }

  final(llmMs: number) {
    this.mark('providerFinal')
    if (Number.isFinite(llmMs) && llmMs > 0) this.times.polish = Math.round(llmMs)
  }

  finish() {
    try {
      console.info('[sst-profile-ms]', JSON.stringify(this.times))
    } catch { /* Diagnostics must never block recorder cleanup. */ }
  }
}
