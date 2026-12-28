import { describe, expect, it } from 'vitest'
import { choicesExcept, SHORTCUT_CHOICES } from './shortcutChoices'

describe('shortcut choices', () => {
  it('never offers the key the other action uses', () => {
    for (const taken of SHORTCUT_CHOICES) {
      const left = choicesExcept(taken.value, '').map((choice) => choice.value)
      expect(left).toHaveLength(SHORTCUT_CHOICES.length - 1)
      expect(left).not.toContain(taken.value)
    }
  })

  it('keeps showing a saved key that is not in the list', () => {
    expect(choicesExcept('F8', 'F13')[0]).toEqual({ value: 'F13', label: 'F13' })
  })
})
