import { useState, type ReactNode } from 'react'
import { AlertCircle, ArrowDownToLine, Loader2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { Switch } from '@/components/ui/switch'
import { isDirectCaptureOn, isWindowsWebView, setDirectCaptureOn } from '@/services/recorder/windowsDirect'
import type { SelectOption } from '@/components/ui/select'
import { useT } from '@/i18n/useT'
import type { FirstRun } from './firstRun'
import { FirstRunCard } from './FirstRunCard'
import type { LowMemoryMode } from './nativeMode'
import { RecognizeSpeech } from './RecognizeSpeech'
import { choicesExcept, SHORTCUT_CHOICES } from './shortcutChoices'
import { Advanced, CardGroup, PageHeading, ReadyIcon, SectionLabel, SettingRow, SettingSelect } from './SettingPrimitives'
import type { SpeechModelState } from './useSpeechModel'

const keyLabel = (value: string) => {
  const key = value || 'ControlRight'
  return SHORTCUT_CHOICES.find((choice) => choice.value === key)?.label ?? key
}

/** One question: can I dictate now? */
function Status({ model, dictateKey, onDownload }: {
  model: SpeechModelState
  dictateKey: string
  onDownload: () => void
}) {
  const t = useT()
  const show = (icon: ReactNode, title: string, body?: ReactNode) => (
    <section className="simple-status" data-state={model.kind}>
      {icon}
      <div>
        <h2 role="status">{title}</h2>
        {body}
      </div>
    </section>
  )
  switch (model.kind) {
    case 'ready':
      return show(
        <ReadyIcon />,
        t('simple.modelReady'),
        <p>
          Tap or hold <Kbd size="text">{keyLabel(dictateKey)}</Kbd> and speak. <Kbd size="text">Esc</Kbd> cancels.
        </p>,
      )
    case 'checking':
      return show(<Loader2 className="simple-spinner" size={20} aria-hidden />, t('simple.modelChecking'))
    case 'downloading':
      return show(
        <ArrowDownToLine size={20} aria-hidden />,
        t('simple.modelDownloading', { percent: model.percent }),
        <progress max={100} value={model.percent} aria-label={t('simple.modelDownloading', { percent: model.percent })} />,
      )
    case 'missing':
      return show(
        <ArrowDownToLine size={20} aria-hidden />,
        t('simple.modelTitle'),
        <>
          <p>{t('simple.modelNote')}</p>
          <Button onClick={onDownload}>{t('simple.modelDownload')}</Button>
        </>,
      )
    case 'failed':
      return show(
        <AlertCircle size={20} aria-hidden />,
        t('simple.modelFailed'),
        <>
          <p>{model.message.replace(/^Error: /, '')}</p>
          <Button onClick={onDownload}>{t('simple.modelRetry')}</Button>
        </>,
      )
  }
}

interface DictationTabProps {
  native: boolean
  lowMemory: LowMemoryMode
  modelState: SpeechModelState
  onDownloadModel: () => void
  firstRun: FirstRun
  onAddKey: () => void
  dictateKey: string
  editKey: string
  mic: string
  micOptions: SelectOption[]
  onChangeKey: (setting: 'shortcutHandsFree' | 'shortcutEdit', value: string) => void
  onChangeMic: (value: string) => void
}

export function DictationTab({
  native, lowMemory, modelState, onDownloadModel, firstRun, onAddKey, dictateKey, editKey, mic, micOptions, onChangeKey, onChangeMic,
}: DictationTabProps) {
  const t = useT()
  const [nativeCapture, setNativeCapture] = useState(isDirectCaptureOn)
  const starting = modelState.kind === 'ready' && ['try', 'key', 'works'].includes(firstRun.step)

  return (
    <>
      <PageHeading>{t('simple.tab.dictation')}</PageHeading>
      {starting
        ? <FirstRunCard firstRun={firstRun} dictateKey={keyLabel(dictateKey)} onAddKey={onAddKey} />
        : <Status model={modelState} dictateKey={dictateKey} onDownload={onDownloadModel} />}
      <section className="simple-section">
        <SectionLabel>{t('simple.sectionShortcuts')}</SectionLabel>
        <CardGroup divided>
          <SettingRow id="dictate-key" title={t('simple.dictateKey')}>
            <SettingSelect value={dictateKey} options={choicesExcept(editKey, dictateKey, native)}
              onChange={(value) => onChangeKey('shortcutHandsFree', value)} labelledBy="dictate-key" />
          </SettingRow>
          <SettingRow id="edit-key" title={t('simple.editKey')}>
            <SettingSelect value={editKey}
              options={[...choicesExcept(dictateKey, editKey, native), { value: '', label: t('simple.off') }]}
              onChange={(value) => onChangeKey('shortcutEdit', value)} labelledBy="edit-key" />
          </SettingRow>
        </CardGroup>
      </section>
      <section className="simple-section">
        <SectionLabel>{t('simple.sectionSpeech')}</SectionLabel>
        <CardGroup divided>
          <SettingRow id="mic" title={t('mic.title')}>
            <SettingSelect value={mic} onChange={onChangeMic} options={micOptions} labelledBy="mic" />
          </SettingRow>
          {isWindowsWebView() && <RecognizeSpeech native={native} mode={lowMemory} />}
        </CardGroup>
        {/* Low-memory mode always captures natively. The first run needs the room. */}
        {isWindowsWebView() && !native && !starting && (
          <Advanced>
            <SettingRow id="native-capture" title={t('simple.nativeCapture')}>
              <Switch checked={nativeCapture} labelledBy="native-capture"
                onChange={() => setNativeCapture(setDirectCaptureOn(!nativeCapture))} />
            </SettingRow>
          </Advanced>
        )}
      </section>
    </>
  )
}
