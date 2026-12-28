import { AlertCircle, Download, Loader2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { Select, type SelectOption } from '@/components/ui/select'
import { useT } from '@/i18n/useT'
import { choicesExcept, SHORTCUT_CHOICES } from './shortcutChoices'
import { CardGroup, SectionLabel, SettingRow } from './SettingPrimitives'
import type { SpeechModelState } from './useSpeechModel'

const keyLabel = (value: string) => SHORTCUT_CHOICES.find((choice) => choice.value === value)?.label ?? value

interface DictationTabProps {
  modelState: SpeechModelState
  onDownloadModel: () => void
  dictateKey: string
  editKey: string
  mic: string
  micOptions: SelectOption[]
  onChangeKey: (setting: 'shortcutHandsFree' | 'shortcutEdit', value: string) => void
  onChangeMic: (value: string) => void
}

export function DictationTab({
  modelState,
  onDownloadModel,
  dictateKey,
  editKey,
  mic,
  micOptions,
  onChangeKey,
  onChangeMic,
}: DictationTabProps) {
  const t = useT()

  return (
    <div className="space-y-4">
      {modelState.kind === 'ready' || modelState.kind === 'checking' ? (
        <CardGroup className="p-4">
          <div className="flex items-center gap-2 text-xs font-medium text-muted-foreground">
            {modelState.kind === 'checking' ? (
              <>
                <Loader2 className="h-3.5 w-3.5 animate-spin text-muted-foreground" aria-hidden />
                <span>{t('simple.modelChecking')}</span>
              </>
            ) : (
              <>
                <span className="h-2 w-2 rounded-full bg-success" aria-hidden />
                <span>{t('simple.modelReady')}</span>
              </>
            )}
          </div>

          <p className="mt-2.5 text-sm leading-6 text-foreground">
            {t('simple.triggerDictateBefore')}
            <Kbd size="text">{keyLabel(dictateKey || 'ControlRight')}</Kbd>
            {t('simple.triggerDictateMiddle')}
            <Kbd size="text">Esc</Kbd>
            {t('simple.triggerCancelAfter')}
          </p>

          {editKey && (
            <p className="mt-2 border-t border-divider pt-2.5 text-xs leading-5 text-muted-foreground">
              {t('simple.triggerEditPrefix')}
              <Kbd size="text">{keyLabel(editKey)}</Kbd>
              {t('simple.triggerEditSuffix')}
            </p>
          )}
        </CardGroup>
      ) : (
        <CardGroup className="p-4">
          <div className="flex items-start gap-3">
            <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-panel text-foreground">
              {modelState.kind === 'failed'
                ? <AlertCircle className="h-4 w-4 text-destructive-strong" aria-hidden />
                : <Download className="h-4 w-4" aria-hidden />}
            </div>
            <div className="min-w-0 flex-1">
              <p className="text-sm font-semibold leading-5 text-foreground">{t('simple.modelTitle')}</p>
              <p className="mt-1 text-xs leading-4 text-muted-foreground">{t('simple.modelNote')}</p>
              {modelState.kind === 'failed' && (
                <p className="mt-2 break-words text-xs leading-4 text-destructive-strong" role="alert">
                  {modelState.message}
                </p>
              )}
            </div>
          </div>

          {modelState.kind === 'downloading' ? (
            <div className="mt-3.5 space-y-1.5">
              <div className="flex items-center justify-between text-xs text-muted-foreground">
                <span>{t('simple.modelDownloading')}</span>
                <span className="font-mono tabular-nums">{modelState.percent}%</span>
              </div>
              <div
                className="h-1.5 w-full overflow-hidden rounded-full bg-muted"
                role="progressbar"
                aria-valuenow={modelState.percent}
                aria-valuemin={0}
                aria-valuemax={100}
                aria-label={t('simple.modelTitle')}
              >
                <div
                  className="h-full rounded-full bg-primary transition-[width] duration-200"
                  style={{ width: `${modelState.percent}%` }}
                />
              </div>
            </div>
          ) : (
            <div className="mt-3.5">
              <Button size="sm" onClick={onDownloadModel}>
                <Download className="h-3.5 w-3.5" aria-hidden />
                {t(modelState.kind === 'failed' ? 'simple.modelRetry' : 'simple.modelDownload')}
              </Button>
            </div>
          )}
        </CardGroup>
      )}

      <section aria-labelledby="section-input-heading">
        <SectionLabel>
          <span id="section-input-heading">{t('simple.sectionInput')}</span>
        </SectionLabel>
        <CardGroup divided>
          <SettingRow id="dictate-key" title={t('simple.dictateKey')} note={t('simple.dictateKeyNote')}>
            <Select
              value={dictateKey}
              onChange={(value) => onChangeKey('shortcutHandsFree', value)}
              options={choicesExcept(editKey, dictateKey)}
              labelledBy="dictate-key"
              menuAlign="end"
              className="w-36"
            />
          </SettingRow>

          <SettingRow id="edit-key" title={t('simple.editKey')} note={t('simple.editKeyNote')}>
            <Select
              value={editKey}
              onChange={(value) => onChangeKey('shortcutEdit', value)}
              options={[...choicesExcept(dictateKey, editKey), { value: '', label: t('simple.off') }]}
              labelledBy="edit-key"
              menuAlign="end"
              className="w-36"
            />
          </SettingRow>

          <SettingRow id="mic" title={t('mic.title')} note={t('simple.micNote')}>
            <Select
              value={mic}
              onChange={onChangeMic}
              options={micOptions}
              labelledBy="mic"
              menuAlign="end"
              className="w-44"
            />
          </SettingRow>
        </CardGroup>
      </section>
    </div>
  )
}
