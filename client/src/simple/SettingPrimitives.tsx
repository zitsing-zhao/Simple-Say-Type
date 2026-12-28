import type { ReactNode } from 'react'
import { ChevronDown } from 'lucide-react'
import type { SelectOption } from '@/components/ui/select'
import { useT } from '@/i18n/useT'
import { cn } from '@/lib/utils'

export function PageHeading({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <div className="simple-page-heading">
      <h1>{children}</h1>
      {aside}
    </div>
  )
}

export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
  return <h2 className={cn('simple-section-label', className)}>{children}</h2>
}

export function CardGroup({ children, divided = false, className }: {
  children: ReactNode
  divided?: boolean
  className?: string
}) {
  return <div className={cn('simple-group', divided && 'simple-group-divided', className)}>{children}</div>
}

export function SettingRow({ id, title, note, children, className }: {
  id: string
  title: string
  note?: ReactNode
  children: ReactNode
  className?: string
}) {
  return (
    <div className={cn('simple-row', className)}>
      <div className="min-w-0">
        <p id={id} className="simple-row-title">{title}</p>
        {note && <p id={`${id}-note`} className="simple-row-note">{note}</p>}
      </div>
      <div className="simple-row-control">{children}</div>
    </div>
  )
}

export function SettingSelect({ value, options, onChange, labelledBy, describedBy }: {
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
