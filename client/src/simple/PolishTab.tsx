import { useCallback, useEffect, useRef, useState } from 'react'
import { Loader2 } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useT } from '@/i18n/useT'
import { describeProviderError } from '@/lib/errorMessages'
import * as bridge from '@/services/bridge'
import {
  AI_PROVIDER_LIST,
  DEFAULT_POLISH_STYLE,
  POLISH_STYLE_KEY,
  type AiProviderId,
  type PolishStyle,
} from '@/services/polish'
import { refreshRecorderSettings } from '@/services/recorder'
import { deleteApiKey, hasApiKey, saveApiKey } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import {
  buildConnectionTestRequest,
  findProviderInfo,
  persistProviderSettings,
  resolveProviderDraft,
  saveProviderSecret,
  switchProviderDraft,
  type ProviderDraft,
} from './aiProviderModel'
import { ApiKeyRow } from './ApiKeyRow'
import { PolishAdvanced } from './PolishAdvanced'
import { CardGroup, Good, Message, PageHeading, SectionLabel, SettingRow, SettingSelect } from './SettingPrimitives'

type TestState =
  | { kind: 'idle' }
  | { kind: 'testing' }
  | { kind: 'ok' }
  | { kind: 'error'; message: string }

function normalizeStyle(value: unknown): PolishStyle {
  if (value === 'raw' || value === 'light' || value === 'smart') return value
  return DEFAULT_POLISH_STYLE
}

/** A provider that turned down a request: a rejected key, or an account without credit. */
export interface AiAccessWarning {
  provider: string
  reason: 'key' | 'credit'
}

export function PolishTab({ warning, onClearWarning, onKeySaved }: {
  warning: AiAccessWarning | null
  onClearWarning: () => void
  onKeySaved: () => void
}) {
  const t = useT()
  /** null until read: a default would light up as if it were the user's choice. */
  const [style, setStyle] = useState<PolishStyle | null>(null)

  const [draft, setDraft] = useState<ProviderDraft>(() => switchProviderDraft(AI_PROVIDER_LIST[0].id))
  const [keySaved, setKeySaved] = useState<boolean | null>(null)
  const [replacingKey, setReplacingKey] = useState(false)
  const [keyInput, setKeyInput] = useState('')
  const [savingKey, setSavingKey] = useState(false)
  const [secretError, setSecretError] = useState('')
  const [testState, setTestState] = useState<TestState>({ kind: 'idle' })

  const providerCheckSeq = useRef(0)

  const checkSavedKey = useCallback(async (provider: AiProviderId) => {
    const seq = ++providerCheckSeq.current
    try {
      const exists = await hasApiKey(provider)
      if (seq !== providerCheckSeq.current) return
      setKeySaved(Boolean(exists))
      setSecretError('')
    } catch {
      if (seq !== providerCheckSeq.current) return
      setKeySaved(false)
    }
  }, [])

  useEffect(() => {
    let active = true
    void Promise.all([
      getSetting<unknown>(POLISH_STYLE_KEY, DEFAULT_POLISH_STYLE),
      getSetting<string>('cloudAi.provider', AI_PROVIDER_LIST[0].id),
      getSetting<string>('cloudAi.apiUrl', ''),
      getSetting<string>('cloudAi.model', ''),
    ]).then(([storedStyle, storedProvider, storedUrl, storedModel]) => {
      if (!active) return
      setStyle(normalizeStyle(storedStyle))
      const resolved = resolveProviderDraft({
        provider: storedProvider,
        apiUrl: storedUrl,
        model: storedModel,
      })
      setDraft(resolved)
      void checkSavedKey(resolved.provider)
    })
    return () => { active = false }
  }, [checkSavedKey])

  const providerInfo = findProviderInfo(draft.provider)

  const handleStyleChange = async (next: PolishStyle) => {
    setStyle(next)
    await setSetting(POLISH_STYLE_KEY, next)
    await refreshRecorderSettings()
  }

  const handleProviderChange = async (nextId: string) => {
    const next = switchProviderDraft(nextId as AiProviderId)
    setDraft(next)
    setReplacingKey(false)
    setKeyInput('')
    setSecretError('')
    setTestState({ kind: 'idle' })
    await persistProviderSettings(next, setSetting)
    await refreshRecorderSettings()
    await checkSavedKey(next.provider)
  }

  const flushDraft = async (nextDraft: ProviderDraft = draft) => {
    await persistProviderSettings(nextDraft, setSetting)
    await refreshRecorderSettings()
  }

  const handleSaveKey = async () => {
    if (!keyInput.trim() || savingKey) return
    setSavingKey(true)
    setSecretError('')
    setTestState({ kind: 'idle' })
    try {
      const saved = await saveProviderSecret(draft.provider, keyInput, saveApiKey)
      if (saved) {
        // Clear the secret input immediately after storing it in Credential Manager.
        setKeyInput('')
        setKeySaved(true)
        setReplacingKey(false)
        onClearWarning()
        onKeySaved()
        await flushDraft(draft)
      }
    } catch {
      setSecretError(t('simple.polish.secretSaveFailed'))
    } finally {
      setSavingKey(false)
    }
  }

  const handleRemoveKey = async () => {
    setSecretError('')
    setTestState({ kind: 'idle' })
    try {
      await deleteApiKey(draft.provider)
      setKeySaved(false)
      setReplacingKey(false)
      setKeyInput('')
    } catch {
      setSecretError(t('simple.polish.secretDeleteFailed'))
    }
  }

  const handleTest = async () => {
    if (testState.kind === 'testing') return
    if (!keySaved) {
      setTestState({ kind: 'error', message: t('simple.polish.testNeedKey') })
      return
    }
    if (providerInfo.urlEditable && !draft.apiUrl.trim()) {
      setTestState({ kind: 'error', message: t('simple.polish.testNeedUrl') })
      return
    }
    if (!draft.model.trim()) {
      setTestState({ kind: 'error', message: t('simple.polish.testNeedModel') })
      return
    }

    setTestState({ kind: 'testing' })
    try {
      await flushDraft(draft)
      const result = await bridge.invoke<{ ok: boolean; message: string }>(
        'test_ai_connection',
        buildConnectionTestRequest(draft),
      )
      if (!result.ok) {
        setTestState({ kind: 'error', message: describeProviderError(result.message).message })
        return
      }
      setTestState({ kind: 'ok' })
      if (warning?.provider === draft.provider) onClearWarning()
    } catch (error) {
      setTestState({ kind: 'error', message: describeProviderError(error).message })
    }
  }

  const styleText = style && {
    raw: t('simple.polish.descRaw'),
    light: t('simple.polish.descLight'),
    smart: t('simple.polish.descSmart'),
  }[style]

  const startReplacing = (replacing: boolean) => {
    setReplacingKey(replacing)
    setKeyInput('')
    setSecretError('')
  }

  const modelField = (
    <div className="simple-field">
      <label htmlFor="ai-model">{t('simple.polish.modelLabel')}</label>
      <Input
        id="ai-model"
        value={draft.model}
        placeholder={t('simple.polish.modelPlaceholder')}
        onChange={(e) => {
          setDraft((prev) => ({ ...prev, model: e.target.value }))
          setTestState({ kind: 'idle' })
        }}
        onBlur={() => { void flushDraft() }}
        onKeyDown={(e) => { if (e.key === 'Enter') void flushDraft() }}
      />
    </div>
  )

  return (
    <>
      <PageHeading>{t('simple.tab.polish')}</PageHeading>
      {warning && (
        <CardGroup>
          <Message action={warning.reason === 'key' && warning.provider === draft.provider
            ? <Button variant="outline" onClick={() => startReplacing(true)}>{t('simple.polish.warnReplace')}</Button>
            : <Button variant="ghost" onClick={onClearWarning}>{t('simple.polish.warnDismiss')}</Button>}>
            {t(warning.reason === 'credit' ? 'simple.polish.warnCredit' : 'simple.polish.warnKey', {
              provider: AI_PROVIDER_LIST.find((p) => p.id === warning.provider)?.label ?? warning.provider,
            })}
          </Message>
        </CardGroup>
      )}
      <section>
        <SectionLabel><span id="polish-style-heading">{t('simple.polish.sectionStyle')}</span></SectionLabel>
        <div className="simple-choices" role="radiogroup" aria-labelledby="polish-style-heading" aria-describedby="polish-style-text">
          {([
            ['raw', t('simple.polish.styleRaw')],
            ['light', t('simple.polish.styleLight')],
            ['smart', t('simple.polish.styleSmart')],
          ] as const).map(([value, label]) => (
            <label key={value} className="simple-choice">
              <input type="radio" name="polish-style" checked={style === value} disabled={style === null}
                onChange={() => { void handleStyleChange(value) }} />
              <span>{label}</span>
            </label>
          ))}
        </div>
        <CardGroup className="simple-style-text">
          <p id="polish-style-text" aria-live="polite">{styleText}</p>
          {style && style !== 'raw' && keySaved === false && <p>{t('simple.polish.noKeyNote')}</p>}
        </CardGroup>
      </section>

      <section className="simple-section">
        <SectionLabel>{t('simple.polish.sectionProvider')}</SectionLabel>
        <CardGroup divided>
          <SettingRow id="ai-provider-label" title={t('simple.polish.providerLabel')}>
            <SettingSelect value={draft.provider} labelledBy="ai-provider-label"
              options={AI_PROVIDER_LIST.map(({ id, label }) => ({ value: id, label }))}
              onChange={(value) => { void handleProviderChange(value) }} />
          </SettingRow>

          {providerInfo.urlEditable && (
            <div className="simple-field">
              <label htmlFor="ai-api-url">{t('simple.polish.addressLabel')}</label>
              <Input
                id="ai-api-url"
                type="url"
                value={draft.apiUrl}
                placeholder={t('simple.polish.addressPlaceholder')}
                onChange={(e) => {
                  setDraft((prev) => ({ ...prev, apiUrl: e.target.value }))
                  setTestState({ kind: 'idle' })
                }}
                onBlur={() => { void flushDraft() }}
                onKeyDown={(e) => { if (e.key === 'Enter') void flushDraft() }}
              />
            </div>
          )}
          {/* A custom provider has no default model, so there it is not a rare option. */}
          {providerInfo.urlEditable && modelField}

          <ApiKeyRow
            id="ai-api-key"
            keyUrl={providerInfo.keyUrl}
            keySaved={keySaved}
            replacingKey={replacingKey}
            keyInput={keyInput}
            savingKey={savingKey}
            secretError={secretError}
            onChange={(value) => {
              setKeyInput(value)
              setSecretError('')
            }}
            onSave={() => { void handleSaveKey() }}
            onReplace={() => startReplacing(true)}
            onRemove={() => { void handleRemoveKey() }}
            onCancel={() => startReplacing(false)}
          />

          <SettingRow id="ai-connection" title={t('simple.polish.connectionLabel')}>
            {testState.kind === 'ok' && <Good>{t('simple.polish.testOk')}</Good>}
            <Button variant="outline" disabled={testState.kind === 'testing' || !keySaved} onClick={() => { void handleTest() }}>
              {testState.kind === 'testing' && <Loader2 className="simple-spinner" size={14} aria-hidden />}
              {t('simple.polish.test')}
            </Button>
          </SettingRow>
          {testState.kind === 'error' && <Message>{testState.message}</Message>}
        </CardGroup>
        <PolishAdvanced provider={draft.provider} model={draft.model}
          onKeySaved={() => { onClearWarning(); void checkSavedKey(draft.provider) }}
          onKeyRemoved={() => { void checkSavedKey(draft.provider) }}>
          {!providerInfo.urlEditable && modelField}
        </PolishAdvanced>
      </section>
    </>
  )
}
