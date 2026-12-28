import { ArrowUpRight, Moon, Sun } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { CardGroup, PageHeading, SectionLabel, SettingRow } from './SettingPrimitives'

export const SOURCE_URL = 'https://github.com/zitsing-zhao/Simple-Say-Type'
export const UPSTREAM_URL = 'https://github.com/crosswk/SayIt'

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
