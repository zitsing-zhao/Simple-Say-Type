import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent } from 'react'
import { AudioLines, BookText, Mic, Minus, SlidersHorizontal, Sparkles, X } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { useSlidingIndicator } from '@/components/ui/useSlidingIndicator'
import { buildMicOptions } from '@/features/settings/utils'
import { useT } from '@/i18n/useT'
import { cn } from '@/lib/utils'
import { listMicrophones, normalizeSelectedMicId } from '@/services/audio'
import * as bridge from '@/services/bridge'
import { cleanup, initRecorder, refreshRecorderSettings } from '@/services/recorder'
import { getSetting, setSetting } from '@/services/store'
import { initAiEnabled } from '@/stores/aiEnabled'
import { applyTheme } from '@/themes'
import { DictationTab } from './DictationTab'
import { DictionaryTab } from './DictionaryTab'
import { GeneralTab, SOURCE_URL, UPSTREAM_URL } from './GeneralTab'
import { PolishTab } from './PolishTab'
import { useSpeechModel } from './useSpeechModel'

type TabId = 'dictation' | 'polish' | 'dictionary' | 'general'

const TABS: ReadonlyArray<{
  id: TabId
  labelKey: 'simple.tab.dictation' | 'simple.tab.polish' | 'simple.tab.dictionary' | 'simple.tab.general'
  Icon: typeof Mic
}> = [
  { id: 'dictation', labelKey: 'simple.tab.dictation', Icon: Mic },
  { id: 'polish', labelKey: 'simple.tab.polish', Icon: Sparkles },
  { id: 'dictionary', labelKey: 'simple.tab.dictionary', Icon: BookText },
  { id: 'general', labelKey: 'simple.tab.general', Icon: SlidersHorizontal },
]

const drag = { WebkitAppRegion: 'drag' } as CSSProperties
const noDrag = { WebkitAppRegion: 'no-drag' } as CSSProperties

export default function SimpleApp() {
  const t = useT()
  const [activeTab, setActiveTab] = useState<TabId>('dictation')
  const [isDark, setIsDark] = useState(false)
  const [dictateKey, setDictateKey] = useState('')
  const [editKey, setEditKey] = useState('')
  const [mic, setMic] = useState('')
  const [mics, setMics] = useState<MediaDeviceInfo[]>([])
  const [autoStart, setAutoStart] = useState(false)

  const { state: modelState, download: downloadModel } = useSpeechModel()
  const tabListRef = useRef<HTMLDivElement>(null)
  const tabButtonRefs = useRef<Record<TabId, HTMLButtonElement | null>>({
    dictation: null,
    polish: null,
    dictionary: null,
    general: null,
  })
  const tabIndicatorRef = useSlidingIndicator(tabListRef, activeTab, {
    activeSelector: '[aria-selected="true"]',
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
    void initAiEnabled()
    void initRecorder()
    void Promise.all([
      getSetting('shortcutHandsFree', ''),
      getSetting('shortcutEdit', ''),
      getSetting('selectedMic', ''),
    ]).then(([dictate, edit, selected]) => {
      setDictateKey(dictate)
      setEditKey(edit)
      setMic(normalizeSelectedMicId(selected))
    })
    void bridge.getAutoLaunch().then(setAutoStart).catch(() => { })
    listMicrophones().then(setMics).catch(() => { })
    return () => {
      dark.removeEventListener('change', syncTheme)
      cleanup()
    }
  }, [])

  const changeKey = async (setting: 'shortcutHandsFree' | 'shortcutEdit', value: string) => {
    if (setting === 'shortcutEdit') setEditKey(value)
    else setDictateKey(value)
    await setSetting(setting, value)
    await bridge.notifyShortcutsChanged()
  }

  const changeMic = async (value: string) => {
    setMic(value)
    await setSetting('selectedMic', value)
    await refreshRecorderSettings()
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

  const micOptions = buildMicOptions(mics, mic, {
    systemDefault: t('mic.systemDefault'),
    systemDefaultWith: (device) => t('mic.systemDefaultWith', { device }),
    unnamed: (id) => t('mic.unnamed', { id }),
    unavailable: t('mic.unavailable'),
  })

  const modelNeedsAttention = modelState.kind === 'missing' || modelState.kind === 'failed'

  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      <header className="flex h-11 shrink-0 select-none items-center justify-between pl-4 pr-1.5" style={drag}>
        <div className="flex items-center gap-2">
          <span className="flex h-6 w-6 items-center justify-center rounded-md bg-primary text-primary-foreground">
            <AudioLines className="h-3.5 w-3.5" aria-hidden />
          </span>
          <h1 className="text-sm font-semibold tracking-tight text-foreground">Simple Say Type</h1>
        </div>

        <div className="flex items-center gap-0.5" style={noDrag}>
          <button
            type="button"
            onClick={() => { void bridge.minimize() }}
            aria-label={t('window.minimize')}
            className="flex h-8 w-8 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <Minus className="h-4 w-4" aria-hidden />
          </button>
          <button
            type="button"
            onClick={() => { void bridge.close() }}
            aria-label={t('window.close')}
            className="flex h-8 w-8 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-titlebar-close-hover hover:text-titlebar-close-hover-text focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      </header>

      <nav className="shrink-0 px-4 pb-2.5 pt-0.5" aria-label="Settings sections">
        <div
          ref={tabListRef}
          role="tablist"
          onKeyDown={handleTabKeyDown}
          className="relative flex items-center gap-0.5 rounded-xl border border-border bg-panel p-1"
        >
          <span
            ref={tabIndicatorRef}
            aria-hidden
            className="sliding-indicator rounded-lg bg-card shadow-sm dark:bg-muted"
          />
          {TABS.map(({ id, labelKey, Icon }) => {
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
                className={cn(
                  'relative z-[1] flex h-8 flex-auto items-center justify-center gap-1 rounded-lg px-2 text-xs transition-colors',
                  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-panel',
                  selected ? 'font-medium text-foreground' : 'text-muted-foreground hover:text-foreground',
                )}
              >
                <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden />
                <span className="whitespace-nowrap">{t(labelKey)}</span>
                {id === 'dictation' && modelNeedsAttention && (
                  <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-warning" aria-hidden />
                )}
              </button>
            )
          })}
        </div>
      </nav>

      <main
        id={`panel-${activeTab}`}
        role="tabpanel"
        aria-labelledby={`tab-${activeTab}`}
        className="custom-scrollbar flex-1 overflow-y-auto px-4 pb-4 pt-1"
      >
        {activeTab === 'dictation' && (
          <DictationTab
            modelState={modelState}
            onDownloadModel={() => { void downloadModel() }}
            dictateKey={dictateKey}
            editKey={editKey}
            mic={mic}
            micOptions={micOptions}
            onChangeKey={(setting, value) => { void changeKey(setting, value) }}
            onChangeMic={(value) => { void changeMic(value) }}
          />
        )}
        {activeTab === 'polish' && <PolishTab />}
        {activeTab === 'dictionary' && <DictionaryTab />}
        {activeTab === 'general' && (
          <GeneralTab
            autoStart={autoStart}
            isDark={isDark}
            onToggleAutoStart={() => { void toggleAutoStart() }}
          />
        )}
      </main>

      <footer className="flex h-9 shrink-0 items-center justify-between border-t border-divider px-4 text-2xs text-muted-foreground">
        <span className="font-mono">v{__APP_VERSION__}</span>
        <span className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => { void openExternal(UPSTREAM_URL) }}
            className="rounded transition-colors hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {t('simple.basedOn')}
          </button>
          <span aria-hidden>·</span>
          <button
            type="button"
            onClick={() => { void openExternal(SOURCE_URL) }}
            className="rounded transition-colors hover:text-foreground hover:underline focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {t('simple.source')}
          </button>
        </span>
      </footer>
    </div>
  )
}
