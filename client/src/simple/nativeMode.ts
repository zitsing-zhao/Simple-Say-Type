import { useEffect, useState } from 'react'
import { invoke } from '@/services/bridge'
import { listNativeInputs } from '@/services/nativeCapture'
import { endpointKey } from '@/services/micRouting'
import { getSetting, setSetting } from '@/services/store'

/** Windows endpoint ID, '' = system default. Separate from `selectedMic`, which holds a browser ID:
 *  switching back to the normal mode must find that choice untouched. */
export const NATIVE_MIC_KEY = 'runtime.nativeMic'
const ENABLED_KEY = 'runtime.nativeEnabled'

export interface RuntimeStatus {
  mode: 'classic' | 'native'
  enabled: boolean
  /** Why the saved settings need the normal mode, or null. */
  blocked: string | null
}

const REASONS: Record<string, string> = {
  work_mode: 'speech recognition isn’t set to run on this PC',
  history: 'history is on',
  audio_retention: 'keeping recordings is on',
  browser_mic: 'the microphone has to be chosen again',
  context_aware: 'context-aware writing is on',
  translate: 'the translate shortcut is set',
  ask: 'the ask shortcut is set',
  mute_system_audio: 'muting other sounds while recording is on',
}

/** What to say about low-memory mode, or about `feature` that needs it. null when it is as chosen. */
export function modeMessage(status: RuntimeStatus, feature = 'Low-memory mode'): { text: string; restart: boolean } | null {
  if (status.enabled && status.blocked) {
    return { text: `${feature} is not used, because ${REASONS[status.blocked] ?? 'a setting needs the normal mode'}.`, restart: false }
  }
  if (status.enabled !== (status.mode === 'native')) {
    return { text: `${feature} ${status.enabled ? 'starts' : 'stops'} after a restart.`, restart: true }
  }
  return null
}

/** The Windows device with the same name as the browser's. '' if there is none, or more than one. */
export function matchMicrophone(label: string, devices: { uid: string; name: string }[]): string {
  const key = endpointKey(label)
  const hits = key ? devices.filter((device) => endpointKey(device.name) === key) : []
  return hits.length === 1 ? hits[0].uid : ''
}

const readRuntimeStatus = () => invoke<RuntimeStatus>('runtime_status')

/** Returns false if the chosen microphone could not be carried over; the system default is used then. */
async function setNativeMode(on: boolean, selectedMic: string, micLabel: string): Promise<boolean> {
  let carried = true
  if (on && await getSetting<string | null>(NATIVE_MIC_KEY, null) === null) {
    const uid = selectedMic ? matchMicrophone(micLabel, await listNativeInputs()) : ''
    carried = !selectedMic || uid !== ''
    await setSetting(NATIVE_MIC_KEY, uid)
  }
  await setSetting(ENABLED_KEY, on)
  return carried
}

/** `mic` and `micLabel`: the microphone of the normal mode, carried over to the low-memory mode. */
export function useLowMemoryMode(mic: string, micLabel: string) {
  const [status, setStatus] = useState<RuntimeStatus | null>(null)
  const [micLost, setMicLost] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    void readRuntimeStatus().then(setStatus).catch(() => setError('Couldn’t read this setting.'))
  }, [])

  const turn = async (on: boolean) => {
    setError('')
    try {
      const carried = await setNativeMode(on, mic, micLabel)
      setMicLost(on && !carried)
      setStatus(await readRuntimeStatus())
      return true
    } catch {
      setError('Couldn’t apply this setting. Try again.')
      return false
    }
  }

  return { status, turn, error, micNote: micLost ? ' It will use the Automatic microphone.' : '' }
}

export type LowMemoryMode = ReturnType<typeof useLowMemoryMode>
