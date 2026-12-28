import { useCallback, useEffect, useState } from 'react'
import { AlertCircle } from 'lucide-react'
import { invoke } from '@tauri-apps/api/core'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import type { AiProviderId } from '@/services/polish'
import { deleteApiKey, hasApiKey, saveApiKey } from '@/services/secrets'
import { getSetting, setSetting } from '@/services/store'
import { QUOTA_CAP, QUOTA_ENABLED } from '@/services/transcription/quotaFallback'
import { saveProviderSecret } from './aiProviderModel'
import { ApiKeyRow } from './ApiKeyRow'
import { BACKUP_PRIMARY, BACKUP_PROVIDER, backupStatus, formatCents, parseLimit, storedLimit } from './backupModel'
import { CardGroup, SectionLabel, SettingRow } from './SettingPrimitives'

/** Optional second AI provider for when Groq is busy. Off until the user turns it on below the terms. */
export function BackupSection({ provider, model, onKeySaved, onKeyRemoved }: {
  provider: AiProviderId
  model: string
  onKeySaved: () => void
  onKeyRemoved: () => void
}) {
  const t = useT()
  const [loaded, setLoaded] = useState(false)
  const [open, setOpen] = useState(false)
  const [enabled, setEnabled] = useState(false)
  const [limitCents, setLimitCents] = useState(0)
  const [limitInput, setLimitInput] = useState('')
  const [limitError, setLimitError] = useState(false)
  const [usedCents, setUsedCents] = useState<number | null>(null)
  const [keySaved, setKeySaved] = useState(false)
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
      setLoaded(true)
    })
    window.addEventListener('focus', refresh)
    return () => {
      active = false
      window.removeEventListener('focus', refresh)
    }
  }, [refresh])

  // The main provider row can save or remove the same OpenRouter key.
  useEffect(refresh, [refresh, provider])

  const status = backupStatus({ enabled, keySaved, limitCents, usedCents, provider, model })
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

  const statusText = {
    off: t('simple.backup.statusOff'),
    'needs-key': t('simple.backup.statusNeedsKey'),
    'needs-limit': t('simple.backup.statusNeedsLimit'),
    paused: t('simple.backup.statusPaused', { model: BACKUP_PRIMARY.defaultModel }),
    'limit-reached': t('simple.backup.statusLimit', { limit: formatCents(limitCents) }),
    on: usedCents === null
      ? t('simple.backup.statusOnNoUsage', { limit: formatCents(limitCents) })
      : t('simple.backup.statusOn', { used: formatCents(usedCents), limit: formatCents(limitCents) }),
  }[status]

  return (
    <section className="simple-section" aria-labelledby="backup-heading">
      <SectionLabel><span id="backup-heading">{t('simple.backup.section')}</span></SectionLabel>
      <CardGroup divided>
        <SettingRow id="backup-row" className="simple-row-compact" title={t('simple.backup.title')}
          note={<span role="status">{loaded ? statusText : ''}</span>}>
          <Button variant="outline" size="xs" aria-expanded={open} aria-controls="backup-details"
            aria-describedby="backup-row-note" onClick={() => setOpen(!open)}>
            {t(open ? 'simple.backup.hide' : enabled ? 'simple.backup.manage' : 'simple.backup.setUp')}
          </Button>
        </SettingRow>

        {open && (
          <div id="backup-details" className="simple-group-divided">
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
              savedNote={t('simple.backup.keyNote')}
              onChange={(value) => { setKeyInput(value); setError('') }}
              onSave={() => { void saveKey() }}
              onReplace={() => { setReplacingKey(true); setKeyInput(''); setError('') }}
              onRemove={() => { void removeKey() }}
              onCancel={() => { setReplacingKey(false); setKeyInput(''); setError('') }}
            />

            <div className="simple-field">
              <label htmlFor="backup-limit" className="simple-field-label">{t('simple.backup.limitLabel')}</label>
              <Input
                id="backup-limit"
                inputMode="decimal"
                value={limitInput}
                placeholder="1.00"
                aria-invalid={limitError}
                aria-describedby="backup-limit-note"
                onChange={(e) => { setLimitInput(e.target.value); setLimitError(false) }}
                onBlur={() => { void saveLimit() }}
                onKeyDown={(e) => { if (e.key === 'Enter') void saveLimit() }}
              />
              {limitError && (
                <p className="flex items-start gap-1.5 text-xs leading-4 text-destructive-strong" role="alert">
                  <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden />
                  <span>{t('simple.backup.limitInvalid')}</span>
                </p>
              )}
              <p id="backup-limit-note" className="simple-row-note">{t('simple.backup.limitNote')}</p>
            </div>

            <SettingRow id="backup-enabled" className="simple-row-compact" title={t('simple.backup.enable')}
              note={!enabled && !canTurnOn ? t('simple.backup.enableNeeds') : t('simple.backup.enableNote')}>
              <Switch checked={enabled} disabled={!loaded || (!enabled && !canTurnOn)} labelledBy="backup-enabled"
                onChange={() => { void turn(!enabled) }} />
            </SettingRow>
          </div>
        )}
      </CardGroup>
    </section>
  )
}
