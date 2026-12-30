import { invoke } from '@tauri-apps/api/core'
import { modeMessage, type RuntimeStatus } from './nativeMode'

/** Read by the native recorder at every recording. Off until the user turns it on. */
export const CLOUD_SPEECH_KEY = 'cloudSpeech.enabled'
export const SPEECH_MODEL_KEY = 'cloudSpeech.model'
export const QWEN_MODELS = [
  { value: 'qwen-3.1', label: 'Qwen 3.1 Message' },
  { value: 'qwen-4', label: 'Qwen 4 Streaming' },
] as const

export function speechModel(value: unknown) {
  return QWEN_MODELS.find((option) => option.value === value)?.value ?? QWEN_MODELS[0].value
}

/** Why the last recording was recognized on this PC after all. */
export type CloudSpeechProblem = 'key' | 'account' | 'network' | 'service' | 'slow'
export const readCloudSpeechProblem = () => invoke<CloudSpeechProblem | null>('cloud_speech_problem')

const PROBLEMS: Record<CloudSpeechProblem, string> = {
  key: 'Qwen did not accept the key. It needs one for Singapore.',
  account: 'The QwenCloud account has no credit or quota left.',
  network: 'Qwen could not be reached.',
  service: 'Qwen reported an error.',
  slow: 'Qwen took too long to answer.',
}

/** Why Qwen is on but not in use, and the button that fixes it. null when all is well. */
export function qwenMessage({ enabled, keySaved, status, problem }: {
  enabled: boolean
  keySaved: boolean
  status: RuntimeStatus
  problem: CloudSpeechProblem | null
}): { text: string; fix: 'restart' | 'mode' | 'key' | null } | null {
  if (!enabled) return null
  if (status.mode !== 'native') {
    const message = modeMessage(status, 'Qwen')
    return message
      ? { text: message.text, fix: message.restart ? 'restart' : null }
      : { text: 'Qwen is not used, because it needs low-memory mode.', fix: 'mode' }
  }
  if (!keySaved) return { text: 'Qwen is not used, because it has no API key.', fix: 'key' }
  if (!problem) return null
  return {
    text: `Your last recording was recognized on this PC. ${PROBLEMS[problem] ?? PROBLEMS.service}`,
    fix: problem === 'key' ? 'key' : null,
  }
}
