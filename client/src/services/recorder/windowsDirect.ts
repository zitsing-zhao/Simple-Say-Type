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

export function canCaptureDirect(settings: RecordingSettings): boolean {
  if (!isWindowsWebView() || !settings.streamingDisplay ||
      (settings.historyEnabled && settings.audioRetentionEnabled)) return false
  // WebView2 hashes explicit device IDs. Even unique friendly names aren't stable identities.
  if (settings.micId && settings.micId !== 'default') return false
  try {
    return localStorage.getItem('sayit.windowsDirectCapture') !== 'off'
  } catch {
    return false
  }
}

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
  try {
    const list = await listNativeInputs()
    const defaults = list.filter(device => device.isDefault)
    if (defaults.length !== 1 || !defaults[0].uid || defaults[0].isVirtual || !current()) return null
    const handle = await openNativeCapture(undefined, {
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
      throw new Error('Native microphone unavailable')
    }
    return {
      provider, handle, streamSessionId,
      get finishedSpeaking() { return finishedSpeaking },
      microphone: { deviceId: uid, groupId: uid, label: name, devices: nativeEndpoints(list) },
    }
  } catch (error) {
    if (!canFallback || failed || !current() || /NotAllowedError|SecurityError|access (is )?denied|permission denied/i.test(String(error))) {
      throw new Error('Native microphone unavailable')
    }
    addRuntimeEvent('warn', 'audio', 'Native setup unavailable before audio; using browser capture')
    return null
  }
}
