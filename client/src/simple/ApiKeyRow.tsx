import { AlertCircle, Check, ExternalLink } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Button } from '@/components/ui/button'
import { PasswordInput } from '@/components/ui/password-input'
import { useT } from '@/i18n/useT'

interface ApiKeyRowProps {
  id: string
  label?: string
  keyUrl?: string
  keySaved: boolean
  replacingKey: boolean
  keyInput: string
  savingKey: boolean
  secretError: string
  savedNote?: string
  onChange: (value: string) => void
  onSave: () => void
  onReplace: () => void
  onRemove: () => void
  onCancel: () => void
}

export function ApiKeyRow({
  id, label, keyUrl, keySaved, replacingKey, keyInput, savingKey, secretError, savedNote,
  onChange, onSave, onReplace, onRemove, onCancel,
}: ApiKeyRowProps) {
  const t = useT()
  const keyLabel = label ?? t('simple.polish.keyLabel')
  return (
    <div className="simple-field">
      <div className="flex items-center justify-between gap-2">
        {keySaved && !replacingKey
          ? <span className="simple-field-label">{keyLabel}</span>
          : <label htmlFor={id} className="simple-field-label">{keyLabel}</label>}
        {keyUrl && (
          <button
            type="button"
            onClick={() => { void openExternal(keyUrl) }}
            className="inline-flex items-center gap-1 rounded text-xs text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <span>{t('simple.polish.getKey')}</span>
            <ExternalLink className="h-3 w-3" aria-hidden />
          </button>
        )}
      </div>

      {keySaved && !replacingKey ? (
        <div className="space-y-1.5">
          <div className="simple-saved-key">
            <span className="inline-flex items-center gap-1.5 text-xs font-medium text-success-strong">
              <Check className="h-3.5 w-3.5 shrink-0" aria-hidden />
              {t('simple.polish.keySavedLabel')}
            </span>
            <div className="flex items-center gap-1">
              <Button
                variant="ghost"
                size="xs"
                onClick={onReplace}
              >
                {t('simple.polish.keyReplace')}
              </Button>
              <Button
                variant="ghost"
                size="xs"
                onClick={onRemove}
                className="text-muted-foreground hover:text-destructive-strong"
              >
                {t('simple.polish.keyRemove')}
              </Button>
            </div>
          </div>
          <p className="text-2xs leading-4 text-muted-foreground">
            {savedNote ?? t('simple.polish.keySavedNote')}
          </p>
        </div>
      ) : (
        <div className="simple-key-input">
          <div className="min-w-0 flex-1">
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
          <Button
            size="sm"
            disabled={!keyInput.trim() || savingKey}
            onClick={onSave}
          >
            {t('simple.polish.save')}
          </Button>
          {replacingKey && (
            <Button
              variant="ghost"
              size="sm"
              onClick={onCancel}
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
  )
}
