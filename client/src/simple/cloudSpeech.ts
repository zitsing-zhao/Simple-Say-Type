import { invoke } from '@tauri-apps/api/core'

/** Read by the native recorder at every recording. Off until the user turns it on. */
export const CLOUD_SPEECH_KEY = 'cloudSpeech.enabled'

/** Why the last recording was recognised on this PC after all. */
export type CloudSpeechProblem = 'key' | 'account' | 'network' | 'service' | 'slow'
export const readCloudSpeechProblem = () => invoke<CloudSpeechProblem | null>('cloud_speech_problem')

const PROBLEMS: Record<CloudSpeechProblem, string> = {
  key: 'Qwen did not accept the key. It must be a QwenCloud key for Singapore.',
  account: 'the QwenCloud account has no credit or quota left.',
  network: 'Qwen could not be reached.',
  service: 'Qwen reported an error.',
  slow: 'Qwen took too long to answer.',
}

export function cloudSpeechNote({ native, enabled, keySaved, problem }: {
  native: boolean
  enabled: boolean
  keySaved: boolean
  problem: CloudSpeechProblem | null
}): string {
  if (!enabled) return 'Off. Speech is recognized on this PC.'
  if (!native) return 'On, but not used: it needs Low-memory mode, under General.'
  if (!keySaved) return 'On, but not used until you add a key.'
  if (problem) return `Your last recording was recognized on this PC: ${PROBLEMS[problem] ?? PROBLEMS.service}`
  return 'On. If Qwen fails or is slow, speech is recognized on this PC.'
}
