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

export function statusNote(status: RuntimeStatus): string {
  if (status.enabled && status.blocked) {
    return `On, but not used because ${REASONS[status.blocked] ?? 'a setting needs the normal mode'}.`
  }
  if (status.enabled !== (status.mode === 'native')) {
    return 'Quit from the tray icon and start the app again to apply this.'
  }
  return 'Experimental. Uses much less memory while waiting in the tray.'
}

/** The Windows device with the same name as the browser's. '' if there is none, or more than one. */
export function matchMicrophone(label: string, devices: { uid: string; name: string }[]): string {
  const key = endpointKey(label)
  const hits = key ? devices.filter((device) => endpointKey(device.name) === key) : []
  return hits.length === 1 ? hits[0].uid : ''
}

export const readRuntimeStatus = () => invoke<RuntimeStatus>('runtime_status')

/** Returns false if the chosen microphone could not be carried over; the system default is used then. */
export async function setNativeMode(on: boolean, selectedMic: string, micLabel: string): Promise<boolean> {
  let carried = true
  if (on && await getSetting<string | null>(NATIVE_MIC_KEY, null) === null) {
    const uid = selectedMic ? matchMicrophone(micLabel, await listNativeInputs()) : ''
    carried = !selectedMic || uid !== ''
    await setSetting(NATIVE_MIC_KEY, uid)
  }
  await setSetting(ENABLED_KEY, on)
  return carried
}
