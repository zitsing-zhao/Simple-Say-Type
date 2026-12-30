import { useEffect, useRef, useState, type ReactNode } from 'react'
import { AlertCircle, Check, ChevronDown, ChevronUp } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'
import { invoke } from '@/services/bridge'

/** For screen readers. On screen the tab is the title. */
export function PageHeading({ children }: { children: ReactNode }) {
  return <h1 className="sr-only">{children}</h1>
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

/** Title and control on one line, never with an explanation: docs/DESIGN_GUIDELINE.md, section 5. */
export function SettingRow({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <div className="simple-row">
      <p id={id}>{title}</p>
      <div className="simple-row-control">{children}</div>
    </div>
  )
}

/** A good result, beside the control it belongs to. */
export function Good({ children }: { children: ReactNode }) {
  return <span className="simple-good" role="status"><Check size={14} aria-hidden />{children}</span>
}

export function ReadyIcon() {
  return (
    <svg width="20" height="20" viewBox="0 0 16 16" fill="none" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <circle cx="8" cy="8" r="7" fill="currentColor" />
      <path d="M5 8.2l2.1 2.1L11 6.2" stroke="hsl(var(--panel))" />
    </svg>
  )
}

/** What is wrong, or what has to happen next, with the button that does it. */
export function Message({ children, action, problem = true }: {
  children: ReactNode
  action?: ReactNode
  problem?: boolean
}) {
  return (
    <div className="simple-message" role={problem ? 'alert' : 'status'}>
      {problem && <AlertCircle size={16} aria-hidden />}
      <p>{children}</p>
      {action}
    </div>
  )
}

export function RestartButton() {
  return <Button variant="outline" onClick={() => { void invoke('restart_app') }}>Restart now</Button>
}

/** No scroll bar says that there is more below, so whatever opens has to come into view. */
export function reveal(element: HTMLElement | null) {
  element?.scrollIntoView({ block: 'nearest' })
}

/** Rarely needed options. `note` is for one that costs money or is not working. */
export function Advanced({ note, children }: { note?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false)
  const group = useRef<HTMLDivElement>(null)
  useEffect(() => { if (open) reveal(group.current) }, [open])
  const Chevron = open ? ChevronUp : ChevronDown
  return (
    <div ref={group} className="simple-group simple-group-divided">
      <button type="button" className="simple-advanced" aria-expanded={open} onClick={() => setOpen(!open)}>
        <span>Advanced</span>
        {!open && note && <span className="simple-muted">{note}</span>}
        <Chevron size={14} aria-hidden />
      </button>
      {open && children}
    </div>
  )
}

export { NativeSelect as SettingSelect } from '@/components/ui/native-select'
