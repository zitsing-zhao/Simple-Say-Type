import { useCallback, useEffect, useRef, useState } from 'react'
import { AlertCircle, Check, ExternalLink, KeyRound, Loader2 } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { PasswordInput } from '@/components/ui/password-input'
import { Segmented } from '@/components/ui/segmented'
import { Select } from '@/components/ui/select'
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
import { CardGroup, SectionLabel } from './SettingPrimitives'

type TestState =
  | { kind: 'idle' }
  | { kind: 'testing' }
  | { kind: 'ok' }
  | { kind: 'error'; message: string }

function normalizeStyle(value: unknown): PolishStyle {
  if (value === 'raw' || value === 'light' || value === 'smart') return value
  return DEFAULT_POLISH_STYLE
}

export function PolishTab() {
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
    await flushDraft(draft)
    try {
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
    <div className="space-y-3">
      <section aria-labelledby="polish-style-heading">
        <SectionLabel>
          <span id="polish-style-heading">{t('simple.polish.sectionStyle')}</span>
        </SectionLabel>
        <CardGroup className="p-3">
          <Segmented<PolishStyle>
            labelledBy="polish-style-heading"
            value={style}
            onChange={(next) => { void handleStyleChange(next) }}
            variant="track"
            size="sm"
            animated={styleLoaded}
            className="grid w-full grid-cols-3"
            options={[
              { value: 'raw', label: t('simple.polish.styleRaw') },
              { value: 'light', label: t('simple.polish.styleLight') },
              { value: 'smart', label: t('simple.polish.styleSmart') },
            ]}
          />
          <p className="mt-2 text-xs leading-5 text-foreground">{styleDesc}</p>
          <p className="mt-1.5 border-t border-divider pt-1.5 text-xs leading-4 text-muted-foreground">
            {t('simple.polish.noKeyNote')}
          </p>
        </CardGroup>
      </section>

      <section aria-labelledby="ai-provider-heading">
        <SectionLabel>
          <span id="ai-provider-heading">{t('simple.polish.sectionProvider')}</span>
        </SectionLabel>
        <CardGroup divided>
          <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <p id="ai-provider-label" className="text-sm font-medium leading-5 text-foreground">
                {t('simple.polish.providerLabel')}
              </p>
              {!providerInfo.urlEditable && providerInfo.defaultUrl && (
                <p className="mt-0.5 truncate text-2xs leading-4 text-muted-foreground">
                  {formatEndpointHost(providerInfo.defaultUrl)}
                </p>
              )}
            </div>
            <Select
              value={draft.provider}
              onChange={(value) => { void handleProviderChange(value) }}
              options={providerOptions}
              labelledBy="ai-provider-label"
              menuAlign="end"
              className="w-40 shrink-0"
            />
          </div>

          {providerInfo.urlEditable && (
            <div className="space-y-1 px-3.5 py-2.5">
              <label htmlFor="ai-api-url" className="block text-xs font-medium text-foreground">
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

          <div className="space-y-1 px-3.5 py-2.5">
            <label htmlFor="ai-model" className="block text-xs font-medium text-foreground">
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

          <div className="space-y-1.5 px-3.5 py-2.5">
            <div className="flex items-center justify-between gap-2">
              <label htmlFor="ai-api-key" className="text-xs font-medium text-foreground">
                {t('simple.polish.keyLabel')}
              </label>
              {providerInfo.keyUrl && (
                <button
                  type="button"
                  onClick={() => { void openExternal(providerInfo.keyUrl) }}
                  className="inline-flex items-center gap-1 rounded text-xs text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <span>{t('simple.polish.getKey')}</span>
                  <ExternalLink className="h-3 w-3" aria-hidden />
                </button>
              )}
            </div>

            {keySaved && !replacingKey ? (
              <div className="space-y-1.5">
                <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-panel px-2.5 py-1.5">
                  <span className="inline-flex items-center gap-1.5 text-xs font-medium text-success-strong">
                    <Check className="h-3.5 w-3.5 shrink-0" aria-hidden />
                    {t('simple.polish.keySavedLabel')}
                  </span>
                  <div className="flex items-center gap-1">
                    <Button
                      variant="ghost"
                      size="xs"
                      onClick={() => {
                        setReplacingKey(true)
                        setKeyInput('')
                        setSecretError('')
                      }}
                    >
                      {t('simple.polish.keyReplace')}
                    </Button>
                    <Button
                      variant="ghost"
                      size="xs"
                      onClick={() => { void handleRemoveKey() }}
                      className="text-muted-foreground hover:text-destructive-strong"
                    >
                      {t('simple.polish.keyRemove')}
                    </Button>
                  </div>
                </div>
                <p className="text-2xs leading-4 text-muted-foreground">
                  {t('simple.polish.keySavedNote')}
                </p>
              </div>
            ) : (
              <div className="flex items-center gap-2">
                <div className="min-w-0 flex-1">
                  <PasswordInput
                    id="ai-api-key"
                    label={t('simple.polish.keyLabel')}
                    value={keyInput}
                    placeholder={t('simple.polish.keyPlaceholder')}
                    onChange={(value) => {
                      setKeyInput(value)
                      setSecretError('')
                    }}
                    onSubmit={() => { void handleSaveKey() }}
                  />
                </div>
                <Button
                  size="sm"
                  disabled={!keyInput.trim() || savingKey}
                  onClick={() => { void handleSaveKey() }}
                >
                  {t('simple.polish.save')}
                </Button>
                {replacingKey && (
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setReplacingKey(false)
                      setKeyInput('')
                      setSecretError('')
                    }}
                  >
                    {t('simple.polish.keyCancel')}
                  </Button>
                )}
              </div>
            )}

            {secretError && (
              <p className="flex items-start gap-1.5 text-xs leading-4 text-destructive-strong" role="alert">
                <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
                <span>{secretError}</span>
              </p>
            )}
          </div>

          <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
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
                  <KeyRound className="h-3.5 w-3.5 shrink-0" aria-hidden />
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
    </div>
  )
}
