import { useEffect, useState } from 'react'
import { ArrowUpRight, Moon, Sun } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { invoke } from '@/services/bridge'
import { isWindowsWebView } from '@/services/recorder/windowsDirect'
import { getSetting, setSetting } from '@/services/store'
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

interface GeneralTabProps {
  autoStart: boolean
  isDark: boolean
  onToggleAutoStart: () => void
}

export function GeneralTab({ autoStart, isDark, onToggleAutoStart }: GeneralTabProps) {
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
