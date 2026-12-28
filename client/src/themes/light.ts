import type { ThemeDefinition } from './types'
import { t } from '@/i18n'

/**
 * Calm neutral light theme — porcelain canvas, pure white cards, hairline borders,
 * restrained ink accent, and WCAG AA (>= 4.5:1) contrast throughout.
 */
const light: ThemeDefinition = {
  id: 'light',
  get name() { return t('theme.light') },
  isDark: false,
  previewColors: {
    bg: '#f6f7f9',
    sidebar: '#ffffff',
    primary: '#1d212b',
    accent: '#eceef2',
  },
  vars: {
    '--background': '220 14% 97%',
    '--foreground': '222 22% 11%',
    '--card': '0 0% 100%',
    '--card-foreground': '222 22% 11%',
    '--primary': '222 20% 14%',
    '--primary-foreground': '0 0% 99%',
    '--secondary': '220 13% 93.5%',
    '--secondary-foreground': '222 20% 14%',
    '--muted': '220 13% 93.5%',
    '--muted-foreground': '220 9% 41%',
    '--accent': '220 13% 93.5%',
    '--accent-foreground': '222 22% 11%',
    '--destructive': '0 72% 51%',
    '--destructive-foreground': '0 0% 99%',
    '--destructive-strong': '0 72% 43%',
    '--border': '220 13% 88.5%',
    '--input': '220 13% 88.5%',
    '--ring': '220 65% 46%',
    '--radius': '0.5rem',

    '--sidebar-bg': '220 14% 97%',
    '--sidebar-border': '220 13% 88.5%',
    '--sidebar-item-active-bg': '0 0% 100%',
    '--sidebar-item-hover-bg': '220 13% 94%',
    '--sidebar-text': '220 9% 41%',
    '--sidebar-text-active': '222 22% 11%',
    '--titlebar-bg': '220 14% 97%',
    '--titlebar-text': '220 9% 41%',
    '--titlebar-close-hover-bg': '0 72% 51%',
    '--titlebar-close-hover-text': '0 0% 100%',

    '--input-bg': '0 0% 100%',
    '--input-border': '220 13% 87%',
    '--input-focus-border': '220 65% 46%',
    '--input-focus-ring': '220 65% 46%',
    '--input-placeholder': '220 8% 48%',

    '--faint-foreground': '220 8% 46%',
    '--divider': '220 13% 92%',
    '--panel': '220 13% 94.5%',

    '--success': '152 60% 38%',
    '--success-foreground': '0 0% 100%',
    '--success-strong': '152 64% 28%',
    '--warning': '36 86% 48%',
    '--warning-foreground': '0 0% 100%',
    '--warning-strong': '32 88% 32%',
    '--info': '212 72% 48%',
    '--info-foreground': '0 0% 100%',
    '--info-strong': '212 72% 38%',
  },
}

export default light
