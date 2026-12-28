import { useCallback, useEffect, useState } from 'react'
import * as bridge from '@/services/bridge'
import { refreshRecorderSettings } from '@/services/recorder'
import { getSetting } from '@/services/store'

export const SPEECH_MODEL_ID = 'sensevoice-small-gguf'

export type SpeechModelState =
  | { kind: 'checking' | 'missing' | 'ready' }
  | { kind: 'downloading'; percent: number }
  | { kind: 'failed'; message: string }

export function useSpeechModel() {
  const [state, setState] = useState<SpeechModelState>({ kind: 'checking' })

  const check = useCallback(async () => {
    const models = await bridge.invoke<Array<{ id: string; complete: boolean }>>('list_downloaded_models')
    const ready = models.some((model) => model.id === SPEECH_MODEL_ID && model.complete)
    setState((prev) => (ready ? { kind: 'ready' } : prev.kind === 'checking' ? { kind: 'missing' } : prev))
    return ready
  }, [])

  useEffect(() => {
    check().catch((error) => setState({ kind: 'failed', message: String(error) }))
    const unlisten = bridge.listen<{ model_id: string; percent: number; status: string }>(
      'model-download-progress',
      ({ payload }) => {
        if (payload.model_id !== SPEECH_MODEL_ID || payload.status === 'completed' || payload.status === 'failed') return
        setState({ kind: 'downloading', percent: Math.round(payload.percent) })
      },
    )
    return () => { void unlisten.then((stop) => stop()) }
  }, [check])

  const download = useCallback(async () => {
    setState({ kind: 'downloading', percent: 0 })
    try {
      const source = await getSetting('localAsr.downloadSource', 'HuggingFace')
      await bridge.invoke('download_model', { modelId: SPEECH_MODEL_ID, source })
      setState({ kind: 'checking' })
      if (!(await check())) return
      // Preload now so the first dictation does not pay the cold-start cost.
      await bridge.invoke('preload_local_model', { modelId: SPEECH_MODEL_ID, accelerator: 'cpu', gpuDevice: '' })
      await refreshRecorderSettings()
    } catch (error) {
      setState({ kind: 'failed', message: String(error) })
    }
  }, [check])

  return { state, download }
}
