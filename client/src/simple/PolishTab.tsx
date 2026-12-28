import { useCallback, useEffect, useRef, useState } from 'react'
import { AlertCircle, Check, Loader2 } from 'lucide-react'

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
  formatEndpointHost,
  persistProviderSettings,
  resolveProviderDraft,
  saveProviderSecret,
  switchProviderDraft,
  type ProviderDraft,
} from './aiProviderModel'
import { ApiKeyRow } from './ApiKeyRow'
import { BackupSection } from './BackupSection'
import { CardGroup, PageHeading, SectionLabel, SettingRow, SettingSelect } from './SettingPrimitives'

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

export function PolishTab({ warning, onClearWarning }: {
  warning: AiAccessWarning | null
  onClearWarning: () => void
}) {
  const t = useT()
  const [style, setStyle] = useState<PolishStyle>(DEFAULT_POLISH_STYLE)
  const [styleLoaded, setStyleLoaded] = useState(false)

  const [draft, setDraft] = useState<ProviderDraft>(() => switchProviderDraft(AI_PROVIDER_LIST[0].id))
  const [keySaved, setKeySaved] = useState(false)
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
      setStyleLoaded(true)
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
      setTestState(
        result.ok
          ? { kind: 'ok' }
          : { kind: 'error', message: describeProviderError(result.message).message },
      )
    } catch (error) {
      setTestState({ kind: 'error', message: describeProviderError(error).message })
    }
  }

  const styleDesc = style === 'raw'
    ? t('simple.polish.descRaw')
    : style === 'light'
      ? t('simple.polish.descLight')
      : t('simple.polish.descSmart')

  const providerOptions = AI_PROVIDER_LIST.map((item) => ({
    value: item.id,
    label: item.label,
  }))

  return (
    <>
      <PageHeading>{t('simple.tab.polish')}</PageHeading>
      {warning && (
        <div className="simple-warning" role="alert">
          <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
          <p>
            {t(warning.reason === 'credit' ? 'simple.polish.warnCredit' : 'simple.polish.warnKey', {
              provider: AI_PROVIDER_LIST.find((p) => p.id === warning.provider)?.label ?? warning.provider,
            })}
          </p>
          <Button variant="ghost" size="xs" onClick={onClearWarning}>{t('simple.polish.warnDismiss')}</Button>
        </div>
      )}
      <section aria-labelledby="polish-style-heading">
        <SectionLabel><span id="polish-style-heading">Output style</span></SectionLabel>
        <div className="simple-choices" role="radiogroup" aria-labelledby="polish-style-heading" aria-describedby="polish-style-note">
          {([
            { value: 'raw', label: t('simple.polish.styleRaw') },
            { value: 'light', label: t('simple.polish.styleLight') },
            { value: 'smart', label: 'Smart Natural' },
          ] as const).map(({ value, label }) => (
            <label key={value} className="simple-choice">
              <input type="radio" name="polish-style" checked={style === value} disabled={!styleLoaded}
                onChange={() => { void handleStyleChange(value) }} />
              <span>{label}</span>
            </label>
          ))}
        </div>
        <p id="polish-style-note" className="simple-style-note" aria-live="polite">
          {styleDesc}
        </p>
        {style !== 'raw' && !keySaved && <p className="simple-style-key-note">{t('simple.polish.noKeyNote')}</p>}
      </section>

      <section className="simple-section" aria-labelledby="ai-provider-heading">
        <SectionLabel><span id="ai-provider-heading">{t('simple.polish.sectionProvider')}</span></SectionLabel>
        <CardGroup divided>
          <SettingRow id="ai-provider-label" title={t('simple.polish.providerLabel')}
            note={!providerInfo.urlEditable && providerInfo.defaultUrl
              ? formatEndpointHost(providerInfo.defaultUrl) : undefined}>
            <SettingSelect value={draft.provider} options={providerOptions} labelledBy="ai-provider-label"
              onChange={(value) => { void handleProviderChange(value) }} />
          </SettingRow>

          {providerInfo.urlEditable && (
            <div className="simple-field">
              <label htmlFor="ai-api-url" className="simple-field-label">
                {t('simple.polish.addressLabel')}
              </label>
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

          <div className="simple-field">
            <label htmlFor="ai-model" className="simple-field-label">
              {t('simple.polish.modelLabel')}
            </label>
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
            onReplace={() => {
              setReplacingKey(true)
              setKeyInput('')
              setSecretError('')
            }}
            onRemove={() => { void handleRemoveKey() }}
            onCancel={() => {
              setReplacingKey(false)
              setKeyInput('')
              setSecretError('')
            }}
          />

          <div className="simple-test-row">
            <div className="min-w-0 flex-1 text-xs leading-4" aria-live="polite">
              {testState.kind === 'testing' && (
                <span className="inline-flex items-center gap-1.5 text-muted-foreground">
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                  {t('simple.polish.testing')}
                </span>
              )}
              {testState.kind === 'ok' && (
                <span className="inline-flex items-center gap-1.5 font-medium text-success-strong">
                  <Check className="h-3.5 w-3.5 shrink-0" aria-hidden />
                  {t('simple.polish.testOk')}
                </span>
              )}
              {testState.kind === 'error' && (
                <span className="inline-flex items-start gap-1.5 text-destructive-strong">
                  <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
                  <span className="break-words">{testState.message}</span>
                </span>
              )}
              {testState.kind === 'idle' && !keySaved && (
                <span className="inline-flex items-center gap-1.5 text-muted-foreground">
                  {t('simple.polish.testNeedKey')}
                </span>
              )}
            </div>

            <Button
              variant="outline"
              size="xs"
              disabled={testState.kind === 'testing' || !keySaved}
              onClick={() => { void handleTest() }}
            >
              {t('simple.polish.test')}
            </Button>
          </div>
        </CardGroup>
      </section>
      <BackupSection provider={draft.provider} model={draft.model}
        onKeySaved={() => { onClearWarning(); void checkSavedKey(draft.provider) }}
        onKeyRemoved={() => { void checkSavedKey(draft.provider) }} />
    </>
  )
}
