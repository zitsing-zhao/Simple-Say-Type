import { AudioLines, ExternalLink, Moon, Sun } from 'lucide-react'
import { open as openExternal } from '@tauri-apps/plugin-shell'
import { Switch } from '@/components/ui/switch'
import { useT } from '@/i18n/useT'
import { CardGroup, SectionLabel, SettingRow } from './SettingPrimitives'

export const SOURCE_URL = 'https://github.com/zitsing-zhao/Simple-Say-Type'
export const UPSTREAM_URL = 'https://github.com/crosswk/SayIt'

interface GeneralTabProps {
  autoStart: boolean
  isDark: boolean
  onToggleAutoStart: () => void
}

export function GeneralTab({ autoStart, isDark, onToggleAutoStart }: GeneralTabProps) {
  const t = useT()

  return (
    <div className="space-y-4">
      <section aria-labelledby="section-system-heading">
        <SectionLabel>
          <span id="section-system-heading">{t('simple.general.sectionSystem')}</span>
        </SectionLabel>
        <CardGroup divided>
          <SettingRow id="autostart" title={t('simple.autoStart')} note={t('simple.general.autoStartNote')}>
            <Switch checked={autoStart} onChange={onToggleAutoStart} labelledBy="autostart" />
          </SettingRow>

          <SettingRow id="appearance" title={t('simple.general.appearance')} note={t('simple.general.appearanceNote')}>
            <span className="inline-flex items-center gap-1.5 rounded-full bg-panel px-2.5 py-1 text-xs font-medium text-foreground">
              {isDark
                ? <Moon className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />
                : <Sun className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />}
              {t(isDark ? 'simple.general.themeDark' : 'simple.general.themeLight')}
            </span>
          </SettingRow>
        </CardGroup>
      </section>

      <section aria-labelledby="section-about-heading">
        <SectionLabel>
          <span id="section-about-heading">{t('simple.general.sectionAbout')}</span>
        </SectionLabel>
        <CardGroup divided>
          <div className="p-3.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <span className="flex h-7 w-7 items-center justify-center rounded-lg bg-primary text-primary-foreground">
                  <AudioLines className="h-3.5 w-3.5" aria-hidden />
                </span>
                <span className="text-sm font-semibold text-foreground">Simple Say Type</span>
              </div>
              <span className="rounded-full bg-panel px-2 py-0.5 font-mono text-2xs text-muted-foreground">
                v{__APP_VERSION__}
              </span>
            </div>
            <p className="mt-2.5 text-xs leading-5 text-muted-foreground">
              {t('simple.general.aboutDesc')}
            </p>
          </div>

          <button
            type="button"
            onClick={() => { void openExternal(UPSTREAM_URL) }}
            className="flex w-full items-center justify-between px-3.5 py-2.5 text-left text-sm text-foreground transition-colors hover:bg-accent/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            <span>{t('simple.general.upstreamLink')}</span>
            <ExternalLink className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />
          </button>

          <button
            type="button"
            onClick={() => { void openExternal(SOURCE_URL) }}
            className="flex w-full items-center justify-between rounded-b-xl px-3.5 py-2.5 text-left text-sm text-foreground transition-colors hover:bg-accent/40 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring"
          >
            <span>{t('simple.general.sourceLink')}</span>
            <ExternalLink className="h-3.5 w-3.5 text-muted-foreground" aria-hidden />
          </button>
        </CardGroup>
      </section>
    </div>
  )
}
