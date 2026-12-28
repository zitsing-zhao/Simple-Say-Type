/**
 * The page after a failed history switch save: it shows what is stored and says so.
 * There is no DOM library here, so the three hooks are stubbed and the page is called as a function.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'

const hooks = vi.hoisted(() => ({ values: [] as unknown[], next: 0, effects: [] as Array<() => unknown> }))
vi.mock('react', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  useState: (initial: unknown) => {
    const i = hooks.next++
    if (!(i in hooks.values)) hooks.values[i] = initial
    return [hooks.values[i], (value: unknown) => { hooks.values[i] = value }]
  },
  useRef: (initial: unknown) => {
    const i = hooks.next++
    if (!(i in hooks.values)) hooks.values[i] = { current: initial }
    return hooks.values[i]
  },
  useEffect: (effect: () => unknown) => { hooks.effects.push(effect) },
}))

const store = vi.hoisted(() => ({
  values: {} as Record<string, unknown>,
  setSetting: vi.fn<(key: string, value: unknown) => Promise<void>>(),
}))
vi.mock('@/services/store', () => ({
  getSetting: async (key: string, fallback: unknown) => (key in store.values ? store.values[key] : fallback),
  setSetting: store.setSetting,
}))
vi.mock('@/services/recorder', () => ({
  changeHistorySwitch: async (_key: string, _on: boolean, persist: () => Promise<unknown>) => { await persist() },
}))
vi.mock('@/i18n/useT', () => ({ useT: () => (key: string) => key }))
vi.mock('@/components/ui/select', () => ({ Select: () => null }))
vi.mock('@/components/ui/switch', () => ({ Switch: () => null }))
vi.mock('../BackupSection', () => ({ default: () => null }))
vi.mock('../WebDavSection', () => ({ default: () => null }))
vi.mock('../SettingsLayout', () => ({ SettingsGroup: () => null, SettingsPage: () => null, SettingsRow: () => null }))
vi.mock('../ClearDataRow', () => ({ ClearDataRow: () => null }))

import DataBackupPage from '../DataBackupPage'

type Props = Record<string, unknown>

function elements(node: unknown, out: Props[] = []): Props[] {
  if (Array.isArray(node)) node.forEach((child) => elements(child, out))
  else if (node && typeof node === 'object' && 'props' in node) {
    const props = (node as { props: Props }).props
    out.push(props)
    elements(props.children, out)
    elements(props.control, out)
  }
  return out
}

function page() {
  hooks.next = 0
  hooks.effects = []
  const all = elements(DataBackupPage())
  return {
    history: all.find((p) => p.labelledBy === 'history-enabled-label') as { checked: boolean; onChange: () => void },
    audio: all.find((p) => p.labelledBy === 'audio-retention-label') as { value: string; onChange: (v: string) => void } | undefined,
    alert: all.find((p) => p.role === 'alert')?.children,
  }
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

async function opened(values: Record<string, unknown>) {
  store.values = values
  page()
  hooks.effects[0]()
  await settle()
  return page()
}

describe('DataBackupPage failed switch save', () => {
  beforeEach(() => {
    hooks.values = []
    store.setSetting.mockReset().mockRejectedValue(new Error('disk'))
    vi.stubGlobal('requestAnimationFrame', () => 0)
  })

  it('goes back to the stored "on" and warns when turning history off fails', async () => {
    const before = await opened({ historyEnabled: true })
    before.history.onChange()
    await settle()

    expect(page().history.checked).toBe(true)
    expect(page().alert).toBe('settings.history.offNotSaved')
  })

  it('stays off and warns when turning audio retention on fails', async () => {
    const before = await opened({ historyEnabled: true, audioRetentionEnabled: false })
    before.audio!.onChange('30')
    await settle()

    expect(page().audio!.value).toBe('off')
    expect(page().alert).toBe('settings.history.onNotSaved')
  })

  it('clears the warning once a save succeeds', async () => {
    const before = await opened({ historyEnabled: true })
    before.history.onChange()
    await settle()
    store.setSetting.mockResolvedValue(undefined)
    page().history.onChange()
    await settle()

    expect(page().history.checked).toBe(false)
    expect(page().alert).toBeUndefined()
  })
})
