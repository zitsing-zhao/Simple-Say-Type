import type { SelectOption } from '@/components/ui/select'

/**
 * Keys offered for the two actions. Every one of them reports key-up, so hold-to-talk works;
 * ordinary combos such as Ctrl+Shift+D are left out because Windows only reports their key-down.
 * The two combos here are recognized by the app's own keyboard hook.
 * Right Alt is offered but not a default: it is SayIt's default key.
 */
export const SHORTCUT_CHOICES: ReadonlyArray<SelectOption> = [
  { value: 'ControlRight', label: 'Right Ctrl' },
  { value: 'ControlLeft+MetaLeft', label: 'Ctrl + Win' },
  { value: 'AltRight+Space', label: 'Right Alt + Space' },
  { value: 'AltRight', label: 'Right Alt' },
  { value: 'F7', label: 'F7' },
  { value: 'F8', label: 'F8' },
  { value: 'F9', label: 'F9' },
  { value: 'F10', label: 'F10' },
  { value: 'Pause', label: 'Pause' },
  { value: 'XButton1', label: 'Mouse back' },
  { value: 'XButton2', label: 'Mouse forward' },
]

/** Right Alt acts at once. Only the native recorder can still turn it into Right Alt + Space. */
const clash = (a: string, b: string) => a === b || [a, b].sort().join() === 'AltRight,AltRight+Space'

/** Options for one action: a key that gets in the way of the other action is not offered. */
export function choicesExcept(otherKey: string, current: string, native = false): SelectOption[] {
  const list = SHORTCUT_CHOICES.filter(({ value }) => (native ? value !== otherKey : !clash(value, otherKey)))
  return list.some((choice) => choice.value === current) || !current
    ? [...list]
    : [SHORTCUT_CHOICES.find((choice) => choice.value === current) ?? { value: current, label: current }, ...list]
}
