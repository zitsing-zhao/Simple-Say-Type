import { ChevronDown } from 'lucide-react'
import { useT } from '@/i18n/useT'
import type { SelectOption } from './select'

/** The system drop-down: its list opens outside the window, so a small window never clips it. */
export function NativeSelect({ value, options, onChange, labelledBy, describedBy }: {
  value: string
  options: readonly SelectOption[]
  onChange: (value: string) => void
  labelledBy: string
  describedBy?: string
}) {
  const t = useT()
  const selected = options.find((option) => option.value === value)
  return (
    <span className="simple-select">
      <select aria-labelledby={labelledBy} aria-describedby={describedBy} title={selected?.title}
        value={value} onChange={(event) => onChange(event.target.value)}>
        {!selected && <option value={value} disabled>{t('ui.selectPlaceholder')}</option>}
        {options.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
      </select>
      <ChevronDown size={14} aria-hidden />
    </span>
  )
}
