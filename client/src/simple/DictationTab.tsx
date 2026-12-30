import { useState } from 'react'
import { AlertCircle, ArrowDownToLine, Loader2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { Switch } from '@/components/ui/switch'
import { isDirectCaptureOn, isWindowsWebView, setDirectCaptureOn } from '@/services/recorder/windowsDirect'
import type { SelectOption } from '@/components/ui/select'
import { useT } from '@/i18n/useT'
import { CloudSpeechSection } from './CloudSpeechSection'
import { choicesExcept, SHORTCUT_CHOICES } from './shortcutChoices'
import { CardGroup, PageHeading, SectionLabel, SettingRow, SettingSelect } from './SettingPrimitives'
import type { SpeechModelState } from './useSpeechModel'

const keyLabel = (value: string) => SHORTCUT_CHOICES.find((choice) => choice.value === value)?.label ?? value

interface DictationTabProps {
  native: boolean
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
  native, modelState, onDownloadModel, dictateKey, editKey, mic, micOptions, onChangeKey, onChangeMic,
}: DictationTabProps) {
  const t = useT()
  const [nativeCapture, setNativeCapture] = useState(isDirectCaptureOn)
  const ready = modelState.kind === 'ready'
  const checking = modelState.kind === 'checking'
  const downloading = modelState.kind === 'downloading'
  const failed = modelState.kind === 'failed'
  const status = ready ? 'Ready' : checking ? 'Checking…' : downloading ? 'Downloading…' : failed ? 'Setup failed' : 'Setup required'

  return (
    <>
      <PageHeading>{t('simple.tab.dictation')}</PageHeading>
      <section className="simple-speech" aria-labelledby="speech-heading" data-state={modelState.kind}>
        <div className="simple-speech-header">
          <h2 id="speech-heading">Local speech</h2>
          <div className="simple-speech-status" role="status">
            {checking ? <Loader2 className="simple-spinner" size={13} aria-hidden /> : <span aria-hidden />}
            {status}
          </div>
        </div>
        {ready || checking ? (
          <div className="simple-speech-body">
            <p className="simple-speech-lead">
              Tap <Kbd size="text">{keyLabel(dictateKey || 'ControlRight')}</Kbd> to start and stop, or hold to talk.
            </p>
            <p className="simple-speech-note">
              <Kbd size="text">Esc</Kbd> cancels.
              {editKey && <> Use <Kbd size="text">{keyLabel(editKey)}</Kbd> to revise selected text.</>}
            </p>
            <p className="simple-speech-offline">Multilingual recognition on this PC.</p>
          </div>
        ) : (
          <div className="simple-speech-body">
            <p className="simple-speech-lead">{t('simple.modelTitle')}</p>
            <p className="simple-speech-offline">241 MB once for offline, multilingual recognition.</p>
            {failed && (
              <p className="mt-2 flex items-start gap-1.5 text-xs text-destructive-strong" role="alert">
                <AlertCircle size={14} className="mt-0.5 shrink-0" aria-hidden />
                <span className="[overflow-wrap:anywhere]">{modelState.message}</span>
              </p>
            )}
            {downloading ? (
              <div className="simple-speech-progress">
                <progress max={100} value={modelState.percent} aria-label={t('simple.modelDownloading')} />
                <span>{modelState.percent}%</span>
              </div>
            ) : (
              <Button className="simple-primary mt-2.5" size="sm" onClick={onDownloadModel}>
                <ArrowDownToLine size={14} aria-hidden />
                {t(failed ? 'simple.modelRetry' : 'simple.modelDownload')}
              </Button>
            )}
          </div>
        )}
      </section>
      <section aria-labelledby="section-input-heading" className="simple-section">
        <SectionLabel><span id="section-input-heading">Shortcuts &amp; audio</span></SectionLabel>
        <CardGroup divided>
          <SettingRow id="dictate-key" title={t('simple.dictateKey')} note={t('simple.dictateKeyNote')}>
            <SettingSelect value={dictateKey} options={choicesExcept(editKey, dictateKey, native)}
              onChange={(value) => onChangeKey('shortcutHandsFree', value)}
              labelledBy="dictate-key" describedBy="dictate-key-note" />
          </SettingRow>
          <SettingRow id="edit-key" title={t('simple.editKey')} note={t('simple.editKeyNote')}>
            <SettingSelect value={editKey}
              options={[...choicesExcept(dictateKey, editKey, native), { value: '', label: t('simple.off') }]}
              onChange={(value) => onChangeKey('shortcutEdit', value)}
              labelledBy="edit-key" describedBy="edit-key-note" />
          </SettingRow>
          <SettingRow id="mic" title={t('mic.title')} note={t('simple.micNote')}>
            <SettingSelect value={mic} onChange={onChangeMic} options={micOptions} labelledBy="mic" describedBy="mic-note" />
          </SettingRow>
          {isWindowsWebView() && (
            <SettingRow id="native-capture" title={t('simple.nativeCapture')} note={t('simple.nativeCaptureNote')}>
              <Switch checked={nativeCapture} labelledBy="native-capture"
                onChange={() => setNativeCapture(setDirectCaptureOn(!nativeCapture))} />
            </SettingRow>
          )}
        </CardGroup>
      </section>
      {isWindowsWebView() && <CloudSpeechSection native={native} />}
    </>
  )
}
