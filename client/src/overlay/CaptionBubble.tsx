import { useRef } from 'react'
import { useT } from '@/i18n/useT'
import { prefersReducedMotion } from './pillMorph'
import { useCaptionFlow, useSmoothCaptionBox } from './smoothCaption'

/** Up to 3 lines of live text (text-sm leading-6 = 24px per line). */
const CAPTION_MAX_HEIGHT_PX = 72
/** Maximum bubble width and horizontal padding + border (px-3.5 = 28px + 2px border). */
export const CAPTION_MAX_WIDTH_PX = 440
const CAPTION_CHROME_PX = 30
/** Fade-out duration once listening ends. */
export const CAPTION_FADE_OUT_MS = 140
const CAPTION_TOP_FADE = 'linear-gradient(to bottom, rgba(0, 0, 0, 0.22), #000 24px)'

export function CaptionBubble({ live, text, maxWidth = CAPTION_MAX_WIDTH_PX }: {
  live: boolean
  text: string
  maxWidth?: number
}) {
  const t = useT()
  const boxRef = useRef<HTMLDivElement | null>(null)
  const measureRef = useRef<HTMLSpanElement | null>(null)
  const contentRef = useRef<HTMLDivElement | null>(null)
  const hasText = text.trim().length > 0
  const target = hasText ? text : t('overlay.listening')
  const shown = useCaptionFlow(
    boxRef,
    measureRef,
    true,
    target,
    !hasText,
    maxWidth - CAPTION_CHROME_PX,
    CAPTION_CHROME_PX,
  )
  const box = useSmoothCaptionBox(contentRef, CAPTION_MAX_HEIGHT_PX, true)
  const reduceMotion = prefersReducedMotion()

  return (
    <div
      ref={boxRef}
      className="overlay-caption-enter pointer-events-none relative flex flex-col rounded-xl px-3.5 py-2"
      style={{
        background: 'var(--overlay-bg)',
        color: 'var(--overlay-text)',
        boxShadow: 'var(--overlay-shadow)',
        backdropFilter: 'blur(12px)',
        maxWidth: `min(${maxWidth}px, calc(100vw - 24px))`,
        opacity: live ? 1 : 0,
        transition: reduceMotion ? undefined : `opacity ${CAPTION_FADE_OUT_MS}ms ease-out`,
      }}
    >
      <div
        className="relative overflow-hidden text-left text-sm leading-6"
        style={{
          color: hasText ? 'var(--overlay-text)' : 'var(--overlay-text-muted)',
          maxHeight: CAPTION_MAX_HEIGHT_PX,
          maskImage: box.offset < 0 ? CAPTION_TOP_FADE : undefined,
          height: box.boxHeight ?? undefined,
          transition: reduceMotion ? undefined : 'height 150ms ease-out',
        }}
      >
        <span
          ref={measureRef}
          aria-hidden
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            visibility: 'hidden',
            whiteSpace: 'nowrap',
          }}
        >
          {target}
        </span>
        <div
          ref={contentRef}
          style={{
            width: `calc(min(${maxWidth}px, 100vw - 24px) - ${CAPTION_CHROME_PX}px)`,
            transform: `translateY(${box.offset}px)`,
            transition: reduceMotion ? undefined : 'transform 150ms ease-out',
          }}
        >
          {shown}
          {hasText && (
            <span
              className="ml-0.5 inline-block h-[1em] w-[1.5px] rounded-full align-middle"
              style={{
                backgroundColor: 'rgba(243, 244, 246, 0.85)',
                animation: reduceMotion ? undefined : 'caret-blink 1.1s ease-in-out infinite',
              }}
            />
          )}
        </div>
      </div>
    </div>
  )
}
