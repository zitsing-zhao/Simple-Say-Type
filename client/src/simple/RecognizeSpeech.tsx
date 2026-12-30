import { useCallback, useEffect, useState } from 'react'

import { Button } from '@/components/ui/button'
import { useT } from '@/i18n/useT'
import { deleteApiKey, hasApiKey, saveApiKey, SPEECH_KEY_ID } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import { ApiKeyRow } from './ApiKeyRow'
import {
  CLOUD_SPEECH_KEY, QWEN_MODELS, SPEECH_MODEL_KEY, qwenMessage, readCloudSpeechProblem, speechModel,
  type CloudSpeechProblem,
} from './cloudSpeech'
import type { LowMemoryMode } from './nativeMode'
import { Message, RestartButton, reveal, SettingRow, SettingSelect } from './SettingPrimitives'

const OPTIONS = [{ value: 'pc', label: 'On this PC' }, { value: 'qwen', label: 'Qwen' }]

/** Where speech is recognized. Qwen sends the voice away and costs money, so it takes a second step. */
export function RecognizeSpeech({ native, mode }: { native: boolean; mode: LowMemoryMode }) {
  const t = useT()
  const [enabled, setEnabled] = useState<boolean | null>(null)
  const [model, setModel] = useState<ReturnType<typeof speechModel> | null>(null)
  const [problem, setProblem] = useState<CloudSpeechProblem | null>(null)
  const [settingUp, setSettingUp] = useState(false)
  const [keySaved, setKeySaved] = useState<boolean | null>(null)
  const [replacingKey, setReplacingKey] = useState(false)
  const [keyInput, setKeyInput] = useState('')
  const [savingKey, setSavingKey] = useState(false)
  const [keyError, setKeyError] = useState('')
  const [error, setError] = useState('')

  const refresh = useCallback(() => {
    void readCloudSpeechProblem().then(setProblem, () => setProblem(null))
  }, [])

  useEffect(() => {
    void getSetting<unknown>(CLOUD_SPEECH_KEY, false).then((on) => setEnabled(on === true))
      .catch(() => setError('Couldn’t read this setting.'))
    void getSetting<unknown>(SPEECH_MODEL_KEY).then((saved) => setModel(speechModel(saved)))
      .catch(() => setError('Couldn’t read the Qwen model.'))
    void hasApiKey(SPEECH_KEY_ID).then(setKeySaved, () => setKeySaved(false))
    refresh()
    window.addEventListener('focus', refresh)
    return () => window.removeEventListener('focus', refresh)
  }, [refresh])

  const editKey = (value: string, replacing = replacingKey) => {
    setKeyInput(value)
    setReplacingKey(replacing)
    setKeyError('')
  }

  const turnModeOn = async () => {
    setError('')
    const done = await mode.turn(true)
    if (!done) setError('Couldn’t apply this setting. Try again.')
    return done
  }

  const turn = async (on: boolean) => {
    setError('')
    if (on && !native && !await turnModeOn()) return
    try {
      await setSetting(CLOUD_SPEECH_KEY, on)
      setEnabled(on)
      setSettingUp(false)
      editKey('', false)
    } catch {
      setError('Couldn’t apply this setting. Try again.')
    }
  }

  const changeModel = async (value: string) => {
    const next = speechModel(value)
    setError('')
    try {
      await setSetting(SPEECH_MODEL_KEY, next)
      setModel(next)
    } catch {
      setError('Couldn’t save the Qwen model. Try again.')
    }
  }

  const saveKey = async () => {
    const key = keyInput.trim()
    if (!key || savingKey) return
    setSavingKey(true)
    try {
      await saveApiKey(SPEECH_KEY_ID, key)
      setKeySaved(true)
      setProblem(null)
      editKey('', false)
    } catch {
      setKeyError(t('simple.polish.secretSaveFailed'))
    } finally {
      setSavingKey(false)
    }
  }

  const removeKey = async () => {
    try {
      await deleteApiKey(SPEECH_KEY_ID)
      setKeySaved(false)
      editKey('', false)
    } catch {
      setKeyError(t('simple.polish.secretDeleteFailed'))
    }
  }

  const known = enabled !== null && keySaved !== null
  const inUse = known && enabled && keySaved && native
  const message = known && mode.status && !settingUp
    ? qwenMessage({ enabled, keySaved, status: mode.status, problem })
    : null

  const fix = {
    restart: <RestartButton />,
    mode: <Button variant="outline" onClick={() => { void turnModeOn() }}>Turn on</Button>,
    key: (
      <Button variant="outline" onClick={() => { if (keySaved) editKey('', true); else setSettingUp(true) }}>
        {keySaved ? 'Replace key' : 'Add key'}
      </Button>
    ),
  }

  const keyRow = (
    <ApiKeyRow
      id="qwen-key"
      label="QwenCloud API key"
      keySaved={keySaved}
      replacingKey={replacingKey}
      keyInput={keyInput}
      savingKey={savingKey}
      secretError={keyError}
      onChange={(value) => editKey(value)}
      onSave={() => { void saveKey() }}
      onReplace={() => editKey('', true)}
      onRemove={() => { void removeKey() }}
      onCancel={() => editKey('', false)}
    />
  )

  return (
    <>
      <SettingRow id="recognize-speech" title="Recognize speech">
        {known && (
          <SettingSelect value={inUse ? 'qwen' : 'pc'} options={OPTIONS} labelledBy="recognize-speech"
            onChange={(value) => { if (value === 'qwen') setSettingUp(true); else void turn(false) }} />
        )}
      </SettingRow>
      {(enabled || settingUp) && model && (
        <SettingRow id="qwen-model" title="Speech model">
          <SettingSelect value={model} options={QWEN_MODELS} labelledBy="qwen-model"
            onChange={(value) => { void changeModel(value) }} />
        </SettingRow>
      )}
      {error && <Message>{error}</Message>}
      {message && (
        <Message problem={message.fix !== 'restart'} action={message.fix && fix[message.fix]}>
          {message.text}{message.fix === 'restart' && mode.micNote}
        </Message>
      )}
      {settingUp ? (
        <div ref={reveal} className="simple-step">
          <p>
            Your voice and your vocabulary go to Alibaba’s QwenCloud in Singapore while you dictate or edit selected
            text. It may keep them for a time. It is a paid service.
          </p>
          <p>
            Qwen 4 costs more than 3.1. In Light and Smart, Qwen removes fillers and repeats from dictation.
            If it fails or is slow, your speech is
            recognized on this PC.
          </p>
          {!native && <p>Qwen needs low-memory mode (experimental). It is turned on too, and the app has to restart.</p>}
          {keyRow}
          <div className="simple-actions">
            <Button variant="ghost" onClick={() => { void turn(false) }}>Cancel</Button>
            <Button disabled={!keySaved || replacingKey} onClick={() => { void turn(true) }}>Use Qwen</Button>
          </div>
        </div>
      ) : inUse && (replacingKey || message?.fix !== 'key') && keyRow}
    </>
  )
}
