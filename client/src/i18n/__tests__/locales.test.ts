import { describe, expect, it, afterEach } from 'vitest'
import en from '../locales/en.json'
import zhCN from '../locales/zh-CN.json'
import {
  getLocale,
  isLocale,
  normalizePreference,
  resolveLocale,
  setLocale,
  t,
  LOCALES,
} from '..'
import {
  appPromptRuleDisplayName,
  historyFailureReasonDisplay,
  localModelDisplayDescription,
  localModelDisplayLanguages,
  localModelDisplayName,
  promptPresetDisplayName,
  recordedAppDisplayName,
  recordedPromptPresetDisplayName,
} from '../displayNames'

describe('locale tables', () => {
  it('en and zh-CN have identical key sets', () => {
    const zhKeys = Object.keys(zhCN).sort()
    const enKeys = Object.keys(en).sort()
    expect(enKeys).toEqual(zhKeys)
  })

  it('have no empty messages', () => {
    for (const [locale, table] of [['zh-CN', zhCN], ['en', en]] as const) {
      for (const [key, value] of Object.entries(table)) {
        expect(value.trim(), `${locale} key ${key} is empty`).not.toBe('')
      }
    }
  })

  it('have matching interpolation placeholders', () => {
    const placeholders = (text: string) => (text.match(/\{(\w+)\}/g) ?? []).sort()
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      expect(placeholders(en[key]), `key=${key}`).toEqual(placeholders(zhCN[key]))
    }
  })
})

describe('English-only UI resolution', () => {
  afterEach(() => setLocale('en'))

  it('resolves every system language including zh-CN to English', () => {
    for (const tag of ['zh', 'zh-CN', 'zh-TW', 'zh-Hans', 'ZH-HK', 'en', 'en-US', 'ja-JP', 'ko-KR', 'de', '', null, undefined]) {
      expect(resolveLocale(tag), String(tag)).toBe('en')
    }
  })

  it('normalizes any saved preference including zh-CN and auto to English', () => {
    for (const value of ['zh-CN', 'auto', 'en', 'zh', 'EN', '', null, undefined, 42, {}]) {
      expect(normalizePreference(value), String(value)).toBe('en')
    }
  })

  it('always keeps active locale and t() in English even when setLocale("zh-CN") is called', () => {
    setLocale('zh-CN')
    expect(getLocale()).toBe('en')
    expect(t('nav.home')).toBe(en['nav.home'])
    expect(t('overlay.listening')).toBe(en['overlay.listening'])
    expect(t('overlay.toastCanceled')).toBe(en['overlay.toastCanceled'])
    expect(t('err.provider.badKey')).toBe(en['err.provider.badKey'])

    const cjk = /[\u3400-\u4dbf\u4e00-\u9fff]/
    for (const key of Object.keys(en) as (keyof typeof en)[]) {
      if (key.startsWith('simple.') || key.startsWith('overlay.') || key.startsWith('window.') || key.startsWith('mic.')) {
        expect(cjk.test(t(key)), `UI key ${key} must not contain CJK`).toBe(false)
      }
    }
  })

  it('interpolates placeholders and keeps missing placeholders intact', () => {
    const rendered = t('titleBar.presetTooltip', { name: 'Faithful' })
    expect(rendered).toBe(en['titleBar.presetTooltip'].replace('{name}', 'Faithful'))
    expect(rendered).not.toContain('{name}')
    expect(t('titleBar.presetTooltip')).toContain('{name}')
    expect(t('titleBar.presetTooltip')).not.toContain('undefined')
  })
})

describe('built-in display names stay English even when zh-CN is requested', () => {
  afterEach(() => setLocale('en'))

  it('returns English for built-in presets, app rules, models, and failure codes', () => {
    setLocale('zh-CN')
    expect(promptPresetDisplayName({ id: 'intent', name: 'legacy', builtin: true })).toBe(en['builtinPreset.intent'])
    expect(appPromptRuleDisplayName({ id: 'notepad', appId: 'notepad', name: 'legacy', builtin: true })).toBe(en['builtinApp.notepad'])
    expect(recordedPromptPresetDisplayName('intent', 'legacy')).toBe(en['builtinPreset.intent'])
    expect(recordedAppDisplayName('notepad', 'legacy')).toBe(en['builtinApp.notepad'])

    const model = {
      id: 'qwen3-asr-1.7b-gguf',
      name: 'raw name',
      description: 'raw description',
      languages_label: 'raw languages',
    }
    expect(localModelDisplayName(model)).toBe(en['localModel.qwen17Accurate.name'])
    expect(localModelDisplayDescription(model)).toBe(en['localModel.qwen17Accurate.description'])
    expect(localModelDisplayLanguages(model)).toBe(en['localModel.qwen17Accurate.languages'])

    expect(historyFailureReasonDisplay({ failReasonCode: 'provider_bad_key', failReason: 'raw' })).toBe(en['err.provider.badKey'])
  })

  it('preserves user-created names and unknown model/history text', () => {
    expect(promptPresetDisplayName({ id: 'custom', name: 'My preset', builtin: false })).toBe('My preset')
    expect(appPromptRuleDisplayName({ id: 'slack', appId: 'slack', name: 'My Slack', builtin: false })).toBe('My Slack')
    expect(recordedPromptPresetDisplayName('custom', 'My preset')).toBe('My preset')
    expect(recordedAppDisplayName('slack', 'My Slack')).toBe('My Slack')
    expect(localModelDisplayName({ id: 'custom-local', name: 'Custom model' })).toBe('Custom model')
    expect(historyFailureReasonDisplay({ failReason: 'Legacy error' })).toBe('Legacy error')
  })
})

describe('locale helpers', () => {
  it('isLocale recognizes supported locale tags', () => {
    expect(LOCALES.every(isLocale)).toBe(true)
    for (const value of ['zh', 'en-US', '', null, 1]) {
      expect(isLocale(value), String(value)).toBe(false)
    }
  })

  it('ignores invalid locale strings', () => {
    // @ts-expect-error runtime payload may pass arbitrary string
    setLocale('fr')
    expect(getLocale()).toBe('en')
  })
})
