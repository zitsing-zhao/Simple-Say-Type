import type { ReactNode } from 'react'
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

export { NativeSelect as SettingSelect } from '@/components/ui/native-select'
