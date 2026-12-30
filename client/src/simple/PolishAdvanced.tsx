import { useCallback, useEffect, useState, type ReactNode } from 'react'
import { invoke } from '@tauri-apps/api/core'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { useT } from '@/i18n/useT'
import type { AiProviderId } from '@/services/polish'
import { deleteApiKey, hasApiKey, saveApiKey } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import { QUOTA_CAP, QUOTA_ENABLED } from '@/services/transcription/quotaFallback'
import { saveProviderSecret } from './aiProviderModel'
import { ApiKeyRow } from './ApiKeyRow'
import { BACKUP_PRIMARY, BACKUP_PROVIDER, backupStatus, formatCents, parseLimit, storedLimit } from './backupModel'
import { Advanced, Good, Message, reveal, SettingRow } from './SettingPrimitives'

/** `children`, then an optional second AI provider for when Groq is busy. Off until turned on below its terms. */
export function PolishAdvanced({ provider, model, onKeySaved, onKeyRemoved, children }: {
  provider: AiProviderId
  model: string
  onKeySaved: () => void
  onKeyRemoved: () => void
  children: ReactNode
}) {
  const t = useT()
  const [open, setOpen] = useState(false)
  const [enabled, setEnabled] = useState(false)
  const [limitCents, setLimitCents] = useState(0)
  const [limitInput, setLimitInput] = useState('')
  const [limitError, setLimitError] = useState(false)
  const [usedCents, setUsedCents] = useState<number | null>(null)
  const [keySaved, setKeySaved] = useState<boolean | null>(null)
  const [replacingKey, setReplacingKey] = useState(false)
  const [keyInput, setKeyInput] = useState('')
  const [savingKey, setSavingKey] = useState(false)
  const [error, setError] = useState('')

  const refresh = useCallback(() => {
    void invoke<number>('backup_reserved_cents').then(setUsedCents, () => setUsedCents(null))
    void hasApiKey(BACKUP_PROVIDER.id).then((saved) => setKeySaved(Boolean(saved)), () => setKeySaved(false))
  }, [])

  useEffect(() => {
    let active = true
    void Promise.all([
      getSetting<unknown>(QUOTA_ENABLED, false),
      getSetting<unknown>(QUOTA_CAP, 0),
    ]).then(([on, cap]) => {
      if (!active) return
      const limit = storedLimit(cap)
      setEnabled(on === true)
      setLimitCents(limit)
      setLimitInput(limit ? formatCents(limit) : '')
    })
    window.addEventListener('focus', refresh)
    return () => {
      active = false
      window.removeEventListener('focus', refresh)
    }
  }, [refresh])

  // The main provider row can save or remove the same OpenRouter key.
  useEffect(refresh, [refresh, provider])

  const status = keySaved === null ? 'off' : backupStatus({ enabled, keySaved, limitCents, usedCents, provider, model })
  const parsedLimit = parseLimit(limitInput)
  const canTurnOn = keySaved && parsedLimit !== null

  const saveLimit = async () => {
    if (parsedLimit === null) {
      setLimitError(limitInput.trim() !== '' || limitCents > 0)
      return false
    }
    setLimitError(false)
    setLimitInput(formatCents(parsedLimit))
    if (parsedLimit !== limitCents) {
      await setSetting(QUOTA_CAP, parsedLimit)
      setLimitCents(parsedLimit)
    }
    return true
  }

  const turn = async (on: boolean) => {
    setError('')
    try {
      if (on && (!canTurnOn || !await saveLimit())) return
      await setSetting(QUOTA_ENABLED, on)
      setEnabled(on)
      setOpen(false)
      refresh()
    } catch {
      setError(t('simple.backup.saveFailed'))
    }
  }

  const saveKey = async () => {
    if (!keyInput.trim() || savingKey) return
    setSavingKey(true)
    setError('')
    try {
      if (await saveProviderSecret(BACKUP_PROVIDER.id, keyInput, saveApiKey)) {
        setKeyInput('')
        setKeySaved(true)
        setReplacingKey(false)
        onKeySaved()
      }
    } catch {
      setError(t('simple.polish.secretSaveFailed'))
    } finally {
      setSavingKey(false)
    }
  }

  const removeKey = async () => {
    // Off first, so a later key for the main provider never switches the backup back on by itself.
    await turn(false)
    try {
      await deleteApiKey(BACKUP_PROVIDER.id)
      setKeySaved(false)
      setReplacingKey(false)
      onKeyRemoved()
    } catch {
      setError(t('simple.polish.secretDeleteFailed'))
    }
  }

  const problem = {
    off: '',
    on: '',
    'needs-key': t('simple.backup.needsKey'),
    'needs-limit': t('simple.backup.needsLimit'),
    paused: t('simple.backup.paused', { model: BACKUP_PRIMARY.defaultModel }),
    'limit-reached': t('simple.backup.limitReached', { limit: formatCents(limitCents) }),
  }[status]

  return (
    <Advanced note={problem ? t('simple.backup.noteProblem') : status === 'on' ? t('simple.backup.noteOn') : undefined}>
      {children}
      <SettingRow id="backup-row" title={t('simple.backup.title')}>
        {status === 'on' && <Good>{t('simple.backup.on')}</Good>}
        <Button variant="outline" aria-expanded={open} onClick={() => setOpen(!open)}>
          {t(open ? 'simple.backup.close' : enabled ? 'simple.backup.manage' : 'simple.backup.setUp')}
        </Button>
      </SettingRow>
      {problem && <Message>{problem}</Message>}
      {error && !open && <Message>{error}</Message>}

      {open && (
        <div ref={reveal} className="simple-step">
          <ul className="simple-terms">
            <li>{t('simple.backup.termWhen')}</li>
            <li>{t('simple.backup.termPrivacy')}</li>
            <li>{t('simple.backup.termCost')}</li>
          </ul>

          <ApiKeyRow
            id="backup-api-key"
            label={t('simple.backup.keyLabel')}
            keyUrl={BACKUP_PROVIDER.keyUrl}
            keySaved={keySaved}
            replacingKey={replacingKey}
            keyInput={keyInput}
            savingKey={savingKey}
            secretError={error}
            onChange={(value) => { setKeyInput(value); setError('') }}
            onSave={() => { void saveKey() }}
            onReplace={() => { setReplacingKey(true); setKeyInput(''); setError('') }}
            onRemove={() => { void removeKey() }}
            onCancel={() => { setReplacingKey(false); setKeyInput(''); setError('') }}
          />

          <div className="simple-field">
            <label htmlFor="backup-limit">{t('simple.backup.limitLabel')}</label>
            <Input
              id="backup-limit"
              inputMode="decimal"
              value={limitInput}
              placeholder="1.00"
              aria-invalid={limitError}
              onChange={(e) => { setLimitInput(e.target.value); setLimitError(false) }}
              onBlur={() => { void saveLimit() }}
              onKeyDown={(e) => { if (e.key === 'Enter') void saveLimit() }}
            />
            {limitError && <Message>{t('simple.backup.limitInvalid')}</Message>}
          </div>

          {enabled && usedCents !== null && (
            <SettingRow id="backup-used" title={t('simple.backup.usedLabel')}>
              {t('simple.backup.used', { used: formatCents(usedCents), limit: formatCents(limitCents) })}
            </SettingRow>
          )}

          <div className="simple-actions">
            {enabled
              ? <Button variant="outline" onClick={() => { void turn(false) }}>{t('simple.backup.turnOff')}</Button>
              : (
                <Button disabled={!canTurnOn || replacingKey} onClick={() => { void turn(true) }}>
                  {t('simple.backup.enable')}
                </Button>
              )}
          </div>
        </div>
      )}
    </Advanced>
  )
}
