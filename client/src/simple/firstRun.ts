import { useEffect, useState } from 'react'
import { AI_PROVIDER_LIST, type AiProviderId } from '@/services/polish'
import { hasApiKey } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import type { SpeechModelState } from './useSpeechModel'

/**
 * docs/DESIGN_GUIDELINE.md, section 5: download the speech model, try it, add a key for polish.
 * '' = not decided yet, 'try' = the box is waiting for the first dictation, 'key' = it worked and
 * polish has no key yet, 'works' = it worked and there is nothing left to set up, 'done' = over.
 */
export type FirstRunStep = '' | 'try' | 'key' | 'works' | 'done'

export type FirstRunEvent =
  | { type: 'download' }
  /** The speech model was already there. */
  | { type: 'ready' }
  | { type: 'dictated'; keySaved: boolean }
  | { type: 'keySaved' }
  | { type: 'close' }

export const FIRST_RUN_KEY = 'firstRun.step'

export function nextFirstRunStep(step: FirstRunStep, event: FirstRunEvent): FirstRunStep {
  switch (event.type) {
    // Only somebody who starts with the download is new.
    case 'download': return step === '' ? 'try' : step
    case 'ready': return step === '' ? 'done' : step
    case 'dictated': return step !== 'try' ? step : event.keySaved ? 'works' : 'key'
    case 'keySaved': return step === 'key' ? 'done' : step
    case 'close': return 'done'
  }
}

/** 'works' only closes the box in this window, so it is not kept. */
export const storedFirstRunStep = (step: FirstRunStep) => (step === 'works' ? 'done' : step)

export function parseFirstRunStep(raw: unknown): FirstRunStep {
  return raw === 'try' || raw === 'key' || raw === 'done' ? raw : ''
}

export interface FirstRun {
  step: FirstRunStep
  send: (event: FirstRunEvent) => void
  /** Text from a dictation arrived in the box. */
  dictated: () => void
}

export function useFirstRun(model: SpeechModelState['kind']): FirstRun {
  const [step, setStep] = useState<FirstRunStep | null>(null)

  useEffect(() => {
    void getSetting<unknown>(FIRST_RUN_KEY, '').then((raw) => setStep(parseFirstRunStep(raw)))
  }, [])

  const send = (event: FirstRunEvent) => {
    if (step === null) return
    const next = nextFirstRunStep(step, event)
    if (next === step) return
    setStep(next)
    void setSetting(FIRST_RUN_KEY, storedFirstRunStep(next))
  }

  useEffect(() => {
    if (step === '' && model === 'ready') send({ type: 'ready' })
  })

  const dictated = () => {
    if (step !== 'try') return
    void getSetting<AiProviderId>('cloudAi.provider', AI_PROVIDER_LIST[0].id)
      .then(hasApiKey)
      .catch(() => false)
      .then((keySaved) => send({ type: 'dictated', keySaved }))
  }

  return { step: step ?? '', send, dictated }
}
