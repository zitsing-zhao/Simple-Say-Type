import { describe, expect, it } from 'vitest'

import reference from '../../../docs/design/reference.html?raw'
import native from '../../src-tauri/src/overlay_native/draw.rs?raw'
import overlay from '../overlay/overlay.css?raw'
import settings from './simple.css?raw'

// The approved values are in docs/design/reference.html. The app has them three more times,
// because Tailwind needs HSL and the native bar is written in Rust.

/** The declarations of the first rule whose selector contains `selector`. */
const rule = (css: string, selector: string) => css.slice(css.indexOf(selector)).split('}', 1)[0]
const hexColors = (css: string) => [...css.matchAll(/(--[\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1], m[2]] as const)
const channels = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16))

function hslChannels(css: string, name: string) {
  const [h, s, l] = new RegExp(`${name}: ([\\d.]+) ([\\d.]+)% ([\\d.]+)%;`).exec(css)!.slice(1).map(Number)
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100)
  return [0, 8, 4].map((n) => {
    const k = (n + h / 30) % 12
    return Math.round(255 * (l / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))))
  })
}

describe('design values', () => {
  it.each([
    ['light', ':root, [data-theme=light] {', '.simple-shell {'],
    ['dark', '[data-theme=dark] {', '.simple-shell[data-theme="dark"] {'],
  ])('Settings uses the approved %s colors', (_theme, from, to) => {
    const colors = hexColors(rule(reference, from))
    expect(colors).toHaveLength(14)
    for (const [name, hex] of colors) {
      const used = hslChannels(rule(settings, to), name)
      channels(hex).forEach((value, i) => expect(Math.abs(used[i] - value), `${name} ${used} for ${hex}`).toBeLessThanOrEqual(1))
    }
  })

  it('both versions of the floating bar use the approved colors', () => {
    const approved = Object.fromEntries(hexColors(reference).filter(([name]) => name.startsWith('--overlay-')))
    delete approved['--overlay-on-accent'] // for the Copy button of the coming result card
    expect(Object.fromEntries(hexColors(overlay))).toEqual(approved)
    const rust = [...native.matchAll(/^const (\w+): u32 = 0x([0-9a-f]{6});/gm)]
    expect(Object.fromEntries(rust.map(([, name, hex]) => [`--overlay-${name.toLowerCase().replace('_', '-')}`, `#${hex}`]))).toEqual(approved)
  })

  it('uses one typeface and only the approved sizes and weights', () => {
    const font = /--font: (.+);/.exec(reference)![1]
    expect(settings).toContain(font)
    expect(overlay).toContain(font)
    expect(native).not.toMatch(/Segoe|Cascadia/)
    for (const css of [settings, overlay]) {
      expect(css).not.toMatch(/monospace|Segoe/)
      for (const [, size] of css.matchAll(/font-size: ([\d.]+)px/g)) expect(['12', '14', '20']).toContain(size)
      for (const [, weight] of css.matchAll(/font-weight: (\w+)/g)) expect(['400', '700']).toContain(weight)
    }
  })
})
