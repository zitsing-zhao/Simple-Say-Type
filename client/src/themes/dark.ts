import type { ThemeDefinition } from './types'
import { t } from '@/i18n'

/**
 * Calm neutral dark theme — deep obsidian canvas, quietly lifted charcoal cards,
 * hairline borders, crisp monochrome primary, and WCAG AA (>= 4.5:1) contrast throughout.
 */
const dark: ThemeDefinition = {
  id: 'dark',
  get name() { return t('theme.dark') },
  isDark: true,
  previewColors: {
    bg: '#15171c',
    sidebar: '#15171c',
    primary: '#e7eaef',
    accent: '#262a33',
  },
  vars: {
    '--background': '222 14% 9.5%',
    '--foreground': '220 16% 93%',
    '--card': '222 13% 13%',
    '--card-foreground': '220 16% 93%',
    '--primary': '220 16% 92%',
    '--primary-foreground': '222 22% 11%',
    '--secondary': '222 12% 17.5%',
    '--secondary-foreground': '220 14% 90%',
    '--muted': '222 12% 17%',
    '--muted-foreground': '220 9% 65%',
    '--accent': '222 12% 19%',
    '--accent-foreground': '220 16% 93%',
    '--destructive': '0 65% 56%',
    '--destructive-foreground': '0 0% 98%',
    '--destructive-strong': '0 78% 70%',
    '--border': '222 11% 21%',
    '--input': '222 11% 22%',
    '--ring': '215 78% 64%',
    '--radius': '0.5rem',

    '--sidebar-bg': '222 14% 9.5%',
    '--sidebar-border': '222 11% 18%',
    '--sidebar-item-active-bg': '222 12% 17%',
    '--sidebar-item-hover-bg': '222 12% 15%',
    '--sidebar-text': '220 9% 65%',
    '--sidebar-text-active': '220 16% 93%',
    '--titlebar-bg': '222 14% 9.5%',
    '--titlebar-text': '220 9% 65%',
    '--titlebar-close-hover-bg': '0 65% 52%',
    '--titlebar-close-hover-text': '0 0% 100%',

    '--input-bg': '222 14% 10.5%',
    '--input-border': '222 11% 23%',
    '--input-focus-border': '215 78% 64%',
    '--input-focus-ring': '215 78% 64%',
    '--input-placeholder': '220 8% 55%',

    '--faint-foreground': '220 8% 55%',
    '--divider': '222 11% 18.5%',
    '--panel': '222 13% 15.5%',

    '--success': '152 54% 48%',
    '--success-foreground': '222 22% 11%',
    '--success-strong': '152 60% 58%',
    '--warning': '38 82% 56%',
    '--warning-foreground': '222 22% 11%',
    '--warning-strong': '38 88% 64%',
    '--info': '212 72% 58%',
    '--info-foreground': '222 22% 11%',
    '--info-strong': '212 78% 68%',
  },
}

export default dark
