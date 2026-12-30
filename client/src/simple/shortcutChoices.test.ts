import { describe, expect, it } from 'vitest'
import { choicesExcept, SHORTCUT_CHOICES } from './shortcutChoices'

describe('shortcut choices', () => {
  it('never offers the key the other action uses', () => {
    for (const taken of SHORTCUT_CHOICES) {
      const left = choicesExcept(taken.value, '').map((choice) => choice.value)
      expect(left).toHaveLength(SHORTCUT_CHOICES.length - (taken.value.startsWith('AltRight') ? 2 : 1))
      expect(left).not.toContain(taken.value)
    }
  })

  it('offers Right Alt next to Right Alt + Space only in low-memory mode', () => {
    const values = (other: string, native = false) => choicesExcept(other, '', native).map((choice) => choice.value)
    expect(values('AltRight', true)).toContain('AltRight+Space')
    expect(values('AltRight+Space', true)).toContain('AltRight')
    expect(values('AltRight', true)).not.toContain('AltRight')
    expect(values('AltRight+Space')).not.toContain('AltRight')
    expect(values('AltRight')).not.toContain('AltRight+Space')
    expect(values('ControlRight')).toContain('AltRight+Space')
  })

  it('keeps showing a saved key that is not in the list', () => {
    expect(choicesExcept('F8', 'F13')[0]).toEqual({ value: 'F13', label: 'F13' })
  })
})
