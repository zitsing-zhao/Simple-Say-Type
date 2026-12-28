import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

export function SectionLabel({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <h2 className={cn('mb-1.5 px-1 text-2xs font-medium uppercase tracking-wider text-muted-foreground', className)}>
      {children}
    </h2>
  )
}

export function CardGroup({ children, divided = false, className }: {
  children: ReactNode
  divided?: boolean
  className?: string
}) {
  return (
    <div className={cn('rounded-xl border border-border bg-card', divided && 'divide-y divide-divider', className)}>
      {children}
    </div>
  )
}

export function SettingRow({ id, title, note, children, className }: {
  id: string
  title: string
  note?: ReactNode
  children: ReactNode
  className?: string
}) {
  return (
    <div className={cn('flex items-center justify-between gap-3 px-3.5 py-3', className)}>
      <div className="min-w-0">
        <p id={id} className="text-sm font-medium leading-5 text-foreground">{title}</p>
        {note && <p className="mt-0.5 text-xs leading-4 text-muted-foreground">{note}</p>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  )
}
