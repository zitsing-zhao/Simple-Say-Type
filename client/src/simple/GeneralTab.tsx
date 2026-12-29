import { useEffect, useState } from 'react'
import { ArrowUpRight, Moon, Sun } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { invoke } from '@/services/bridge'
import { isWindowsWebView } from '@/services/recorder/windowsDirect'
import { getSetting, setSetting } from '@/services/store'
import { readRuntimeStatus, setNativeMode, statusNote, type RuntimeStatus } from './nativeMode'
import { CardGroup, PageHeading, SectionLabel, SettingRow, SettingSelect } from './SettingPrimitives'

export const SOURCE_URL = 'https://github.com/zitsing-zhao/Simple-Say-Type'
export const UPSTREAM_URL = 'https://github.com/crosswk/SayIt'

const idleKey = 'localAsr.unloadIdleMinutes'
const intervals = [0, 10, 30, 60]

function IdleUnloadRow() {
  const [minutes, setMinutes] = useState<number | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    void getSetting<number>(idleKey, 0).then(setMinutes).catch(() => setError('Couldn’t read this setting.'))
  }, [])

  const change = async (value: string) => {
    const idleMinutes = Number(value)
    if (!intervals.includes(idleMinutes)) return
    setError('')
    try {
      await setSetting(idleKey, idleMinutes)
      setMinutes(idleMinutes)
      await invoke('set_local_model_idle_unload', { idleMinutes })
    } catch {
      setError('Couldn’t apply this setting. Try again.')
    }
  }

  // Display a custom saved timeout without rewriting it when Settings opens.
  const choices = minutes !== null && !intervals.includes(minutes) ? [...intervals, minutes] : intervals
  return (
    <SettingRow id="idle-unload" title="Unload speech model"
      note={error || 'Free memory after this much idle time. The model reloads when you dictate.'}>
      {minutes !== null && (
        <SettingSelect value={String(minutes)} onChange={(value) => { void change(value) }}
          labelledBy="idle-unload" describedBy="idle-unload-note"
          options={choices.map((n) => ({
            value: String(n), label: n === 0 ? 'Keep loaded' : n === 1 ? '1 minute' : `${n} minutes`,
          }))} />
      )}
    </SettingRow>
  )
}

function LowMemoryRow({ mic, micLabel }: { mic: string; micLabel: string }) {
  const [status, setStatus] = useState<RuntimeStatus | null>(null)
  const [message, setMessage] = useState('')

  useEffect(() => {
    void readRuntimeStatus().then(setStatus).catch(() => setMessage('Couldn’t read this setting.'))
  }, [])

  const toggle = async () => {
    if (!status) return
    setMessage('')
    try {
      const carried = await setNativeMode(!status.enabled, mic, micLabel)
      setStatus(await readRuntimeStatus())
      if (!carried) {
        setMessage('Quit from the tray icon and start the app again. It will use the system default microphone; you can choose another under Dictation.')
      }
    } catch {
      setMessage('Couldn’t apply this setting. Try again.')
    }
  }

  return (
    <SettingRow id="low-memory" title="Low-memory mode"
      note={message || (status ? statusNote(status) : '')}>
      {status && <Switch checked={status.enabled} onChange={() => { void toggle() }} labelledBy="low-memory" />}
    </SettingRow>
  )
}

interface GeneralTabProps {
  /** Microphone saved for the normal mode and its name, carried over to the low-memory mode. */
  mic: string
  micLabel: string
  autoStart: boolean
  isDark: boolean
  onToggleAutoStart: () => void
}

export function GeneralTab({ mic, micLabel, autoStart, isDark, onToggleAutoStart }: GeneralTabProps) {
  const t = useT()
  const ThemeIcon = isDark ? Moon : Sun

  return (
    <>
      <PageHeading>{t('simple.tab.general')}</PageHeading>
      <section aria-labelledby="section-system-heading">
        <SectionLabel><span id="section-system-heading">{t('simple.general.sectionSystem')}</span></SectionLabel>
        <CardGroup divided>
          <SettingRow id="autostart" title={t('simple.autoStart')} note={t('simple.general.autoStartNote')}>
            <Switch checked={autoStart} onChange={onToggleAutoStart} labelledBy="autostart" />
          </SettingRow>
          {isWindowsWebView() && <IdleUnloadRow />}
          {isWindowsWebView() && <LowMemoryRow mic={mic} micLabel={micLabel} />}
          <SettingRow id="appearance" title={t('simple.general.appearance')} note={t('simple.general.appearanceNote')}>
            <span className="simple-theme-indicator">
              <ThemeIcon size={15} aria-hidden />
              {t(isDark ? 'simple.general.themeDark' : 'simple.general.themeLight')}
            </span>
          </SettingRow>
        </CardGroup>
      </section>
      <section className="simple-section" aria-labelledby="section-about-heading">
        <SectionLabel><span id="section-about-heading">{t('simple.general.sectionAbout')}</span></SectionLabel>
        <CardGroup divided>
          <div className="simple-about">
            <strong>Simple Say Type</strong>
            <p>{t('simple.general.aboutDesc')}</p>
          </div>
          <button type="button" className="simple-about-link" onClick={() => { void openExternal(UPSTREAM_URL) }}>
            {t('simple.general.upstreamLink')}
            <ArrowUpRight size={15} aria-hidden />
          </button>
          <button type="button" className="simple-about-link" onClick={() => { void openExternal(SOURCE_URL) }}>
            {t('simple.general.sourceLink')}
            <ArrowUpRight size={15} aria-hidden />
          </button>
        </CardGroup>
      </section>
    </>
  )
}
