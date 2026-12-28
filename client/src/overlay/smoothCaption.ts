import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { prefersReducedMotion } from './pillMorph'

/**
 * Smooth live-caption reveal synced with box width.
 *
 * Partial recognition results arrive every 200-400 ms in bursts of several characters.
 * A single critically-damped leading edge `x` drives both the revealed substring and the
 * bubble width so text glides in continuously without stalling or falling behind speech.
 */

/** Critically damped spring rate (1/s). At 18, typical 200-400 ms partial bursts settle smoothly before the next update. */
const FOLLOW_RATE = 18
/** Minimum advance speed (px/s) so the last 1-2 characters never linger at the tail of damping. */
const MIN_SPEED = 160
/** Caret width allowance (gap + hairline caret). */
const CARET_PX = 4

/** Advance the leading edge by one frame using the closed-form critically damped solution (never overshoots). */
export function followStep(
  x: number,
  velocity: number,
  target: number,
  dtMs: number,
): { x: number; velocity: number } {
  if (x >= target) return { x: target, velocity: 0 }
  const dt = Math.max(0, dtMs) / 1000
  const offset = x - target
  const drift = (velocity + FOLLOW_RATE * offset) * dt
  const decay = Math.exp(-FOLLOW_RATE * dt)
  const next = Math.max(target + (offset + drift) * decay, x + MIN_SPEED * dt)
  if (next >= target) return { x: target, velocity: 0 }
  return { x: next, velocity: (velocity - FOLLOW_RATE * drift) * decay }
}

/** Count how many complete characters fit before leading edge `x`. */
export function countRevealed(total: number, x: number, edgeOf: (n: number) => number): number {
  let lo = 0
  let hi = total
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1
    if (edgeOf(mid) <= x + 0.5) lo = mid
    else hi = mid - 1
  }
  return lo
}

/**
 * Animates live caption text and bubble width together.
 * Writes width directly to `boxRef` per frame to avoid extra React renders; do not set inline `width` in JSX.
 */
export function useCaptionFlow(
  boxRef: RefObject<HTMLElement | null>,
  measureRef: RefObject<HTMLElement | null>,
  mounted: boolean,
  target: string,
  placeholder: boolean,
  maxWidth: number,
  chrome: number,
): string {
  const [shown, setShown] = useState('')
  const motionRef = useRef({ x: 0, velocity: 0, widest: 0 })
  const frameRef = useRef<number | null>(null)

  useLayoutEffect(() => {
    const motion = motionRef.current
    const stop = () => {
      if (frameRef.current !== null) cancelAnimationFrame(frameRef.current)
      frameRef.current = null
    }
    const node = measureRef.current?.firstChild
    if (!mounted || !node) {
      motion.x = 0
      motion.velocity = 0
      motion.widest = 0
      setShown('')
      return
    }

    // Iterate code points so surrogate-pair emoji are never split.
    const ends = [0]
    for (const ch of target) ends.push(ends[ends.length - 1] + ch.length)
    const total = ends.length - 1
    const range = document.createRange()
    range.setStart(node, 0)
    const edgeOf = (n: number) => {
      if (n <= 0) return 0
      range.setEnd(node, ends[n])
      return range.getBoundingClientRect().width
    }
    const end = edgeOf(total)

    const paint = () => {
      const caret = placeholder ? 0 : CARET_PX
      const width = Math.min(maxWidth, Math.max(motion.widest, motion.x + caret))
      motion.widest = width
      if (boxRef.current) boxRef.current.style.width = `${width + chrome}px`
      const nextText = target.slice(0, ends[countRevealed(total, motion.x, edgeOf)])
      setShown((prev) => (prev === nextText ? prev : nextText))
    }

    if (placeholder || prefersReducedMotion()) {
      motion.x = end
      motion.velocity = 0
      paint()
      if (placeholder) motion.x = 0
      return
    }

    motion.x = Math.min(motion.x, end)
    paint()
    if (motion.x >= end) {
      motion.velocity = 0
      return
    }
    let last: number | null = null
    const step = (ts: number) => {
      const next = followStep(motion.x, motion.velocity, end, last === null ? 16 : ts - last)
      last = ts
      motion.x = next.x
      motion.velocity = next.velocity
      paint()
      frameRef.current = next.x < end ? requestAnimationFrame(step) : null
    }
    frameRef.current = requestAnimationFrame(step)
    return stop
  }, [boxRef, measureRef, mounted, target, placeholder, maxWidth, chrome])

  return shown
}

/**
 * Keeps the caption bubble mounted briefly after listening stops so opacity fade-out completes cleanly.
 */
export function useLingeringCaption(
  live: boolean,
  text: string,
  canLinger: boolean,
  fadeMs: number,
): { mounted: boolean; text: string } {
  const [held, setHeld] = useState(false)
  const lastTextRef = useRef('')

  useEffect(() => {
    if (live) {
      lastTextRef.current = text
      setHeld(true)
    }
  }, [live, text])

  useEffect(() => {
    if (live) return
    if (!canLinger) {
      setHeld(false)
      return
    }
    const id = setTimeout(() => setHeld(false), fadeMs)
    return () => clearTimeout(id)
  }, [live, canLinger, fadeMs])

  if (live) return { mounted: true, text }
  if (held && canLinger) return { mounted: true, text: lastTextRef.current }
  return { mounted: false, text: '' }
}

/**
 * Smoothly transitions caption box height up to `maxHeight` (3 lines), then scrolls up cleanly.
 */
export function useSmoothCaptionBox(
  contentRef: RefObject<HTMLElement | null>,
  maxHeight: number,
  mounted: boolean,
): { boxHeight: number | null; offset: number } {
  const [contentHeight, setContentHeight] = useState<number | null>(null)

  useLayoutEffect(() => {
    const el = contentRef.current
    if (!mounted || !el) {
      setContentHeight(null)
      return
    }
    const measure = () => setContentHeight(el.scrollHeight)
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [contentRef, mounted])

  if (contentHeight === null) return { boxHeight: null, offset: 0 }
  const boxHeight = Math.min(contentHeight, maxHeight)
  return { boxHeight, offset: Math.min(0, boxHeight - contentHeight) }
}
