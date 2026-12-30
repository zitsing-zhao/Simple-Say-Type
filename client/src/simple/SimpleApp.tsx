import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { flushSync } from 'react-dom'
import { Minus, X } from 'lucide-react'
import { buildMicOptions } from '@/features/settings/utils'
import { useT } from '@/i18n/useT'
import { listMicrophones, normalizeSelectedMicId } from '@/services/audio'
import * as bridge from '@/services/bridge'
import { listNativeInputs, nativeInputsAsMediaDevices } from '@/services/nativeCapture'
import { cleanup, initRecorder, refreshRecorderSettings } from '@/services/recorder'
import { getSetting, setSetting } from '@/services/store'
import { initAiEnabled } from '@/stores/aiEnabled'
import { applyTheme } from '@/themes'
import { DictationTab } from './DictationTab'
import { DictionaryTab } from './DictionaryTab'
import { useFirstRun } from './firstRun'
import { GeneralTab } from './GeneralTab'
import { QUOTA_WARNING } from '@/services/transcription/quotaFallback'
import { NATIVE_MIC_KEY, useLowMemoryMode } from './nativeMode'
import { PolishTab, type AiAccessWarning } from './PolishTab'
import { useSpeechModel } from './useSpeechModel'
import './simple.css'

type TabId = 'dictation' | 'polish' | 'dictionary' | 'general'

const TABS: ReadonlyArray<{
  id: TabId
  labelKey: 'simple.tab.dictation' | 'simple.tab.polish' | 'simple.tab.dictionary' | 'simple.tab.general'
}> = [
  { id: 'dictation', labelKey: 'simple.tab.dictation' },
  { id: 'polish', labelKey: 'simple.tab.polish' },
  { id: 'dictionary', labelKey: 'simple.tab.dictionary' },
  { id: 'general', labelKey: 'simple.tab.general' },
]

const drag = { WebkitAppRegion: 'drag' } as CSSProperties
const noDrag = { WebkitAppRegion: 'no-drag' } as CSSProperties

export default function SimpleApp({ native }: { native: boolean }) {
  const t = useT()
  const [activeTab, setActiveTab] = useState<TabId>('dictation')
  const [isDark, setIsDark] = useState(() => window.matchMedia('(prefers-color-scheme: dark)').matches)
  const [dictateKey, setDictateKey] = useState('')
  const [editKey, setEditKey] = useState('')
  const [mic, setMic] = useState('')
  const [mics, setMics] = useState<MediaDeviceInfo[]>([])
  const [autoStart, setAutoStart] = useState(false)
  const [settingsRead, setSettingsRead] = useState(false)
  const [aiWarning, setAiWarning] = useState<AiAccessWarning | null>(null)

  const { state: modelState, download: downloadModel } = useSpeechModel()
  const firstRun = useFirstRun(modelState.kind)
  const tabButtonRefs = useRef<Record<TabId, HTMLButtonElement | null>>({
    dictation: null,
    polish: null,
    dictionary: null,
    general: null,
  })

  // Must run exactly once for the window lifetime: cleanup() tears the recorder down.
  useEffect(() => {
    const dark = window.matchMedia('(prefers-color-scheme: dark)')
    const syncTheme = () => {
      setIsDark(dark.matches)
      applyTheme(dark.matches ? 'dark' : 'light')
    }
    syncTheme()
    dark.addEventListener('change', syncTheme)
    const onAiWarning = (event: Event) => setAiWarning((event as CustomEvent<AiAccessWarning>).detail)
    window.addEventListener(QUOTA_WARNING, onAiWarning)
    // The native recorder may have seen the problem while no window was open.
    const showAiWarning = (warning: AiAccessWarning | null) => { if (warning) setAiWarning(warning) }
    const unlisten = native
      ? bridge.listen<AiAccessWarning>(QUOTA_WARNING, (event) => showAiWarning(event.payload))
      : null
    if (native) {
      void bridge.invoke<AiAccessWarning | null>('recorder_quota_warning', { clear: false }).then(showAiWarning).catch(() => { })
    }
    void initAiEnabled()
    if (!native) void initRecorder()
    void Promise.all([
      getSetting('shortcutHandsFree', ''),
      getSetting('shortcutEdit', ''),
      getSetting(native ? NATIVE_MIC_KEY : 'selectedMic', ''),
    ]).then(([dictate, edit, selected]) => {
      setDictateKey(dictate)
      setEditKey(edit)
      setMic(normalizeSelectedMicId(selected))
    }).finally(() => setSettingsRead(true))
    void bridge.getAutoLaunch().then(setAutoStart).catch(() => { })
    // Never opens the microphone in native mode; the browser list has to, to learn the names.
    ;(native ? listNativeInputs().then(nativeInputsAsMediaDevices) : listMicrophones()).then(setMics).catch(() => { })
    return () => {
      dark.removeEventListener('change', syncTheme)
      window.removeEventListener(QUOTA_WARNING, onAiWarning)
      void unlisten?.then((stop) => stop())
      if (!native) cleanup()
    }
  }, [native])

  const changeKey = async (setting: 'shortcutHandsFree' | 'shortcutEdit', value: string) => {
    if (setting === 'shortcutEdit') setEditKey(value)
    else setDictateKey(value)
    await setSetting(setting, value)
    await bridge.notifyShortcutsChanged()
  }

  const changeMic = async (value: string) => {
    setMic(value)
    await setSetting(native ? NATIVE_MIC_KEY : 'selectedMic', value)
    if (!native) await refreshRecorderSettings()
  }

  const clearAiWarning = () => {
    setAiWarning(null)
    if (native) void bridge.invoke('recorder_quota_warning', { clear: true }).catch(() => { })
  }

  const toggleAutoStart = async () => {
    const next = !autoStart
    setAutoStart(next)
    try {
      await bridge.setAutoLaunch(next)
    } catch {
      setAutoStart(!next)
    }
  }

  const handleTabKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const index = TABS.findIndex((tab) => tab.id === activeTab)
    let nextIndex = -1
    if (event.key === 'ArrowRight') nextIndex = (index + 1) % TABS.length
    else if (event.key === 'ArrowLeft') nextIndex = (index - 1 + TABS.length) % TABS.length
    else if (event.key === 'Home') nextIndex = 0
    else if (event.key === 'End') nextIndex = TABS.length - 1
    if (nextIndex < 0) return
    event.preventDefault()
    const nextTab = TABS[nextIndex].id
    setActiveTab(nextTab)
    tabButtonRefs.current[nextTab]?.focus()
  }

  const micLabel = mics.find((device) => device.deviceId === mic)?.label ?? ''
  const lowMemory = useLowMemoryMode(mic, micLabel)
  const micOptions = buildMicOptions(mics, mic, {
    systemDefault: t('mic.systemDefault'),
    systemDefaultWith: (device) => t('mic.systemDefaultWith', { device }),
    unnamed: (id) => t('mic.unnamed', { id }),
    unavailable: t('mic.unavailable'),
  })

  const modelNeedsAttention = modelState.kind === 'missing' || modelState.kind === 'failed'

  return (
    <div className="simple-shell" data-theme={isDark ? 'dark' : 'light'}>
      <header className="simple-titlebar" style={drag} data-tauri-drag-region>
        <div className="simple-brand" data-tauri-drag-region>
          <span className="simple-brand-mark">
            {/* Same drawing as the app icon: client/scripts/make-icons.py */}
            <svg width="12" height="12" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.75"
              strokeLinecap="round" aria-hidden>
              <path d="M2 7v2M5 4v8M8 2v12M11 4v8M14 7v2" />
            </svg>
          </span>
          <span>Simple Say Type</span>
        </div>

        <div className="simple-window-controls" style={noDrag}>
          <button
            type="button"
            onClick={() => { void bridge.minimize() }}
            aria-label={t('window.minimize')}
          >
            <Minus className="h-4 w-4" aria-hidden />
          </button>
          <button
            type="button"
            onClick={() => { void bridge.close() }}
            aria-label={t('window.close')}
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      </header>

      <nav className="simple-navigation" aria-label="Settings sections">
        <div role="tablist" aria-label="Settings" onKeyDown={handleTabKeyDown}>
          {TABS.map(({ id, labelKey }) => {
            const selected = activeTab === id
            return (
              <button
                key={id}
                ref={(node) => { tabButtonRefs.current[id] = node }}
                id={`tab-${id}`}
                type="button"
                role="tab"
                aria-selected={selected}
                aria-controls={`panel-${id}`}
                tabIndex={selected ? 0 : -1}
                onClick={() => setActiveTab(id)}
                className="simple-tab"
              >
                <span className="whitespace-nowrap" data-label={t(labelKey)}>{t(labelKey)}</span>
                {id === 'dictation' && modelNeedsAttention && (
                  <span className="simple-tab-attention" aria-label="Speech model needs attention" />
                )}
                {id === 'polish' && aiWarning && (
                  <span className="simple-tab-attention" aria-label="AI provider needs attention" />
                )}
              </button>
            )
          })}
        </div>
      </nav>

      {/* Every tab stays built, so a switch never shows a default until the saved setting is read again. */}
      {settingsRead && TABS.map(({ id }) => (
        <main
          key={id}
          id={`panel-${id}`}
          role="tabpanel"
          aria-labelledby={`tab-${id}`}
          className="simple-panel"
          hidden={activeTab !== id}
        >
          {id === 'dictation' && (
            <DictationTab
              native={native}
              lowMemory={lowMemory}
              modelState={modelState}
              onDownloadModel={() => { firstRun.send({ type: 'download' }); void downloadModel() }}
              firstRun={firstRun}
              onAddKey={() => {
                flushSync(() => setActiveTab('polish'))
                document.getElementById('ai-api-key')?.focus()
              }}
              dictateKey={dictateKey}
              editKey={editKey}
              mic={mic}
              micOptions={micOptions}
              onChangeKey={(setting, value) => { void changeKey(setting, value) }}
              onChangeMic={(value) => { void changeMic(value) }}
            />
          )}
          {id === 'polish' && <PolishTab warning={aiWarning} onClearWarning={clearAiWarning}
            onKeySaved={() => firstRun.send({ type: 'keySaved' })} />}
          {id === 'dictionary' && <DictionaryTab />}
          {id === 'general' && (
            <GeneralTab
              lowMemory={lowMemory}
              autoStart={autoStart}
              onToggleAutoStart={() => { void toggleAutoStart() }}
            />
          )}
        </main>
      ))}
    </div>
  )
}
