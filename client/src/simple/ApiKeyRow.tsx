import { useEffect, useState } from 'react'
import { ExternalLink } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Button } from '@/components/ui/button'
import { PasswordInput } from '@/components/ui/password-input'
import { useT } from '@/i18n/useT'
import { Good, Message, SettingRow } from './SettingPrimitives'

interface ApiKeyRowProps {
  id: string
  label?: string
  keyUrl?: string
  /** null: not known yet */
  keySaved: boolean | null
  replacingKey: boolean
  keyInput: string
  savingKey: boolean
  secretError: string
  onChange: (value: string) => void
  onSave: () => void
  onReplace: () => void
  onRemove: () => void
  onCancel: () => void
}

export function ApiKeyRow({
  id, label, keyUrl, keySaved, replacingKey, keyInput, savingKey, secretError,
  onChange, onSave, onReplace, onRemove, onCancel,
}: ApiKeyRowProps) {
  const t = useT()
  const [asking, setAsking] = useState(false)
  useEffect(() => { if (!replacingKey) setAsking(false) }, [replacingKey])
  const keyLabel = label ?? t('simple.polish.keyLabel')
  const error = secretError && <Message>{secretError}</Message>
  if (keySaved !== false && !replacingKey) {
    return (
      <>
        <SettingRow id={id} title={keyLabel}>
          {keySaved && (
            <>
              <Good>{t('simple.polish.keySavedLabel')}</Good>
              <Button variant="outline" onClick={onReplace}>{t('simple.polish.keyReplace')}</Button>
            </>
          )}
        </SettingRow>
        {error}
      </>
    )
  }
  // A key cannot be shown or brought back, so this is one of the few things that ask first.
  if (replacingKey && asking) {
    return (
      <div className="simple-field" role="group" aria-labelledby={`${id}-ask`}
        onKeyDown={(event) => { if (event.key === 'Escape') setAsking(false) }}>
        <p id={`${id}-ask`}>{t('simple.polish.keyRemoveAsk', { key: keyLabel })}</p>
        <div className="simple-actions">
          <Button variant="outline" className="simple-danger simple-apart" onClick={onRemove}>{t('simple.polish.keyRemove')}</Button>
          <Button autoFocus variant="ghost" onClick={() => setAsking(false)}>{t('simple.polish.keyCancel')}</Button>
        </div>
        {error}
      </div>
    )
  }
  return (
    <div className="simple-field">
      <div className="simple-field-head">
        <label htmlFor={id}>{keyLabel}</label>
        {keyUrl && (
          <button type="button" className="simple-link" onClick={() => { void openExternal(keyUrl) }}>
            {t('simple.polish.getKey')}
            <ExternalLink size={14} aria-hidden />
          </button>
        )}
      </div>
      <p>{t('simple.polish.keyNote')}</p>
      <div className="simple-key-input">
        <div>
          <PasswordInput
            id={id}
            autoFocus={replacingKey}
            label={keyLabel}
            value={keyInput}
            placeholder={t('simple.polish.keyPlaceholder')}
            onChange={onChange}
            onSubmit={onSave}
          />
        </div>
        <Button disabled={!keyInput.trim() || savingKey} onClick={onSave}>{t('simple.polish.save')}</Button>
      </div>
      {replacingKey && (
        <div className="simple-actions">
          <Button variant="outline" className="simple-danger simple-apart" onClick={() => setAsking(true)}>{t('simple.polish.keyRemove')}</Button>
          <Button variant="ghost" onClick={onCancel}>{t('simple.polish.keyCancel')}</Button>
        </div>
      )}
      {error}
    </div>
  )
}
