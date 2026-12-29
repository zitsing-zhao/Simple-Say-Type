import { useCallback, useEffect, useState } from 'react'

import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { deleteApiKey, hasApiKey, saveApiKey, SPEECH_KEY_ID } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import { ApiKeyRow } from './ApiKeyRow'
import { CLOUD_SPEECH_KEY, cloudSpeechNote, readCloudSpeechProblem, type CloudSpeechProblem } from './cloudSpeech'
import { CardGroup, SectionLabel, SettingRow } from './SettingPrimitives'

/** Optional recognition by Qwen instead of the local model. Dictation in low-memory mode only. */
export function CloudSpeechSection({ native }: { native: boolean }) {
  const t = useT()
  const [enabled, setEnabled] = useState<boolean | null>(null)
  const [problem, setProblem] = useState<CloudSpeechProblem | null>(null)
  const [keySaved, setKeySaved] = useState(false)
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
    void hasApiKey(SPEECH_KEY_ID).then(setKeySaved, () => setKeySaved(false))
    refresh()
    window.addEventListener('focus', refresh)
    return () => window.removeEventListener('focus', refresh)
  }, [refresh])

  const toggle = async () => {
    setError('')
    try {
      await setSetting(CLOUD_SPEECH_KEY, !enabled)
      setEnabled(!enabled)
    } catch {
      setError('Couldn’t apply this setting. Try again.')
    }
  }

  const editKey = (value: string, replacing = replacingKey) => {
    setKeyInput(value)
    setReplacingKey(replacing)
    setKeyError('')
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

  return (
    <section aria-labelledby="cloud-speech-heading" className="simple-section">
      <SectionLabel><span id="cloud-speech-heading">Cloud speech</span></SectionLabel>
      <CardGroup divided>
        <SettingRow id="cloud-speech" title="Recognize dictation with Qwen"
          note={<span role="status">
            {error || (enabled === null ? '' : cloudSpeechNote({ native, enabled, keySaved, problem }))}
          </span>}>
          {enabled !== null && (
            <Switch checked={enabled} onChange={() => { void toggle() }} labelledBy="cloud-speech" />
          )}
        </SettingRow>
        <div className="simple-field">
          <p className="simple-row-note">
            When this is on, your voice and your vocabulary words go to Alibaba’s QwenCloud in Singapore while
            you dictate, and it may keep them for a time. It is a paid service. Unless the style is Raw, Qwen also
            removes fillers and repeats. Voice edits are still recognized on this PC.
          </p>
        </div>
        {(enabled || keySaved) && (
          <ApiKeyRow
            id="cloud-speech-key"
            label="QwenCloud API key (Singapore)"
            savedNote="Stored in Windows Credential Manager. Sent only to QwenCloud in Singapore."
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
        )}
      </CardGroup>
    </section>
  )
}
