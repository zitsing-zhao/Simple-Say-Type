import { useEffect, useState } from 'react'
import { ArrowUpRight } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { invoke } from '@/services/bridge'
import { isWindowsWebView } from '@/services/recorder/windowsDirect'
import { getSetting, setSetting } from '@/services/store'
import { modeMessage, useLowMemoryMode } from './nativeMode'
import {
  Advanced, CardGroup, Message, PageHeading, RestartButton, SectionLabel, SettingRow, SettingSelect,
} from './SettingPrimitives'

const LINKS = [
  ['simple.general.upstreamLink', 'https://github.com/crosswk/SayIt'],
  ['simple.general.sourceLink', 'https://github.com/zitsing-zhao/Simple-Say-Type'],
] as const

const idleKey = 'localAsr.unloadIdleMinutes'
const intervals = [0, 10, 30, 60]

function IdleUnloadRow() {
  const [minutes, setMinutes] = useState<number | null>(null)
  const [error, setError] = useState('')

  useEffect(() => {
    void getSetting<number>(idleKey).then(setMinutes).catch(() => setError('Couldn’t read this setting.'))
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
    <>
      <SettingRow id="idle-unload" title="Unload speech model after">
        {minutes !== null && (
          <SettingSelect value={String(minutes)} onChange={(value) => { void change(value) }} labelledBy="idle-unload"
            options={choices.map((n) => ({
              value: String(n), label: n === 0 ? 'Never' : n === 1 ? '1 minute' : `${n} minutes`,
            }))} />
        )}
      </SettingRow>
      {error && <Message>{error}</Message>}
    </>
  )
}

function AdvancedSettings({ mic, micLabel }: { mic: string; micLabel: string }) {
  const { status, turn, error, micNote } = useLowMemoryMode(mic, micLabel)
  const message = status && modeMessage(status)
  return (
    <Advanced note={message ? (message.restart ? 'Restart needed' : 'Low-memory mode not used') : undefined}>
      <SettingRow id="low-memory" title="Low-memory mode (experimental)">
        {status && <Switch checked={status.enabled} onChange={() => { void turn(!status.enabled) }} labelledBy="low-memory" />}
      </SettingRow>
      {error && <Message>{error}</Message>}
      {message && (
        <Message problem={!message.restart} action={message.restart && <RestartButton />}>
          {message.text}{micNote}
        </Message>
      )}
      <IdleUnloadRow />
    </Advanced>
  )
}

interface GeneralTabProps {
  /** Microphone saved for the normal mode and its name, carried over to the low-memory mode. */
  mic: string
  micLabel: string
  autoStart: boolean
  onToggleAutoStart: () => void
}

export function GeneralTab({ mic, micLabel, autoStart, onToggleAutoStart }: GeneralTabProps) {
  const t = useT()

  return (
    <>
      <PageHeading>{t('simple.tab.general')}</PageHeading>
      <section>
        <CardGroup>
          <SettingRow id="autostart" title={t('simple.autoStart')}>
            <Switch checked={autoStart} onChange={onToggleAutoStart} labelledBy="autostart" />
          </SettingRow>
        </CardGroup>
        {isWindowsWebView() && <AdvancedSettings mic={mic} micLabel={micLabel} />}
      </section>
      <section className="simple-section">
        <SectionLabel>{t('simple.general.sectionAbout')}</SectionLabel>
        <CardGroup divided>
          <SettingRow id="version" title={t('simple.general.version')}>
            <span className="simple-muted">{__APP_VERSION__}</span>
          </SettingRow>
          {LINKS.map(([label, url]) => (
            <button key={url} type="button" className="simple-row simple-row-link" onClick={() => { void openExternal(url) }}>
              {t(label)}
              <ArrowUpRight size={14} aria-hidden />
            </button>
          ))}
        </CardGroup>
      </section>
    </>
  )
}
