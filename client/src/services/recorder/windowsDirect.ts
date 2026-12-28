import type { ActiveMicrophoneInfo } from '../audio'
import type { TranscriptionProvider } from '../transcription'
import { addRuntimeEvent } from '../debugLog'
import {
  listNativeInputs, nativeEndpoints, openNativeCapture,
  type NativeCaptureHandle, type NativeLevel,
} from '../nativeCapture'
import type { RecordingSettings } from './RecordingSettings'

export function isWindowsWebView(): boolean {
  return typeof navigator !== 'undefined' && /Windows NT/i.test(navigator.userAgent)
}

/** The one persisted preference. Only 'on' enables; 'off' (the console rollback) and nothing disable. */
const PREFERENCE = 'sayit.windowsDirectCapture'

export function isDirectCaptureOn(): boolean {
  try {
    return localStorage.getItem(PREFERENCE) === 'on'
  } catch {
    return false
  }
}

/** Takes effect with the next recording. Returns what is actually stored. */
export function setDirectCaptureOn(on: boolean): boolean {
  try {
    localStorage.setItem(PREFERENCE, on ? 'on' : 'off')
  } catch { /* storage unavailable: the read below says so */ }
  return isDirectCaptureOn()
}

export function canCaptureDirect(settings: RecordingSettings): boolean {
  if (!isWindowsWebView() || !settings.streamingDisplay ||
      (settings.historyEnabled && settings.audioRetentionEnabled)) return false
  // WebView2 hashes explicit device IDs. Even unique friendly names aren't stable identities.
  if (settings.micId && settings.micId !== 'default') return false
  return isDirectCaptureOn()
}

export const CAPTURE_INTERRUPTED = 'Native capture interrupted'

export interface DirectCapture {
  provider: TranscriptionProvider
  handle: NativeCaptureHandle
  microphone: ActiveMicrophoneInfo
  streamSessionId: number
  readonly finishedSpeaking: boolean
}

/** null permits browser setup only before any native audio or terminal event. */
export async function tryDirectCapture(
  provider: TranscriptionProvider,
  streamSessionId: number,
  current: () => boolean,
  onLevel: (level: NativeLevel) => void,
  onLost: (reason: string) => void,
): Promise<DirectCapture | null> {
  let canFallback = true
  let failed = false
  let finishedSpeaking = false
  const fail = (reason: string) => {
    if (failed) return
    failed = true
    if (current()) onLost(reason)
  }
  let verified = ''
  try {
    const list = await listNativeInputs()
    const defaults = list.filter(device => device.isDefault)
    if (defaults.length !== 1 || !defaults[0].uid || defaults[0].isVirtual || !current()) return null
    verified = defaults[0].uid
    // By ID: "the default" could name another microphone by the time Rust opens it.
    const handle = await openNativeCapture(defaults[0].uid, {
      streamSessionId,
      onLevel(level) {
        canFallback = false
        if (failed || !current()) return
        finishedSpeaking = level.finishedSpeaking
        onLevel(level)
      },
    }, () => fail('capture_error'), fail)
    canFallback = false
    const { uid, name, isDefault } = handle.info
    if (failed || !current() || !isDefault || uid !== defaults[0].uid) {
      await handle.stop().catch(() => null)
      throw new Error('Native microphone unavailable') // reworded below if the audio was cut
    }
    return {
      provider, handle, streamSessionId,
      get finishedSpeaking() { return finishedSpeaking },
      microphone: { deviceId: uid, groupId: uid, label: name, devices: nativeEndpoints(list) },
    }
  } catch (error) {
    if (!canFallback || failed || !current() || /NotAllowedError|SecurityError|access (is )?denied|permission denied/i.test(String(error))) {
      throw new Error(failed ? CAPTURE_INTERRUPTED : 'Native microphone unavailable')
    }
    // The browser opens "the default": only while that is still the microphone just verified.
    if (verified) {
      const now = (await listNativeInputs().catch(() => [])).filter(device => device.isDefault)
      if (now.length !== 1 || now[0].uid !== verified || !current()) {
        throw new Error('Native microphone unavailable')
      }
    }
    addRuntimeEvent('warn', 'audio', 'Native setup unavailable before audio; using browser capture')
    return null
  }
}
