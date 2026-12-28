import * as bridge from '../services/bridge'
import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react'
import { AlertCircle, Check, Copy, Sparkles, X } from 'lucide-react'
import { SuccessCheck } from '@/components/ui/success-check'
import { isLocale, setLocale, type TranslationKey } from '@/i18n'
import { useT } from '@/i18n/useT'
import { addRuntimeEvent } from '../services/debugLog'
import { formatRecordingTimer } from '../services/recorder/types'
import { IS_MAC } from '@/lib/platform'
import { prefersReducedMotion, usePillMorph } from './pillMorph'
import { CAPTION_FADE_OUT_MS, CaptionBubble } from './CaptionBubble'
import { useLingeringCaption } from './smoothCaption'

/**
 * `blank` renders nothing and is emitted right before native `hide()` so the
 * compositor never flashes stale text on the next presentation.
 */
type OverlayState =
  | 'blank'
  | 'waiting'
  | 'listening'
  | 'thinking'
  | 'inserted'
  | 'cancelled'
  | 'canceled'
  | 'fallback'
  | 'failure'
  | 'answer'
  | 'error'
  | 'toast'

interface AnswerSource {
  title: string
  url: string
}

type FailureRecovery = 'unknown' | 'history' | 'none'
type RecordingVisualPhase = 'preparing' | 'listening'
type ThinkingNote = 'late' | 'translate' | 'ask' | 'edit'

interface OverlayPayload {
  state?: OverlayState
  bars?: number[]
  elapsedSec?: number
  showDuration?: boolean
  barCount?: number
  fallbackText?: string
  fallbackReason?: string
  fallbackProcess?: string
  fallbackNudge?: boolean
  failureTitle?: string
  failureDetail?: string
  failureRecovery?: FailureRecovery
  cardToken?: number
  thinkingNote?: ThinkingNote
  answerQuestion?: string
  answerText?: string
  answerSources?: AnswerSource[]
  answerNote?: string
  thinkingAi?: boolean
  errorMessage?: string
  warning?: string
  warningTone?: 'warn' | 'error'
  toastText?: string
  toastTone?: 'info' | 'warn' | 'success'
  streaming?: boolean
  streamingText?: string
  modeLabel?: string
  locale?: string
  _overlayShowId?: number
  _overlayGeneration?: number
  _overlayProbe?: boolean
  _overlayConceal?: boolean
  baseWidth?: number
}

const DEFAULT_BAR_COUNT = 12
const IDLE_BARS = Array(DEFAULT_BAR_COUNT).fill(3)

const SELECTION_HINTS: Record<string, TranslationKey> = {
  selection_failed: 'overlay.selectionFailedHint',
  selection_unreadable: 'overlay.selectionUnreadableHint',
  selection_moved: 'overlay.selectionMovedHint',
  selection_has_objects: 'overlay.selectionHasObjectsHint',
  focus_changed: 'overlay.focusChangedHint',
  password_field: 'overlay.passwordFieldHint',
}

export default function Overlay() {
  const t = useT()
  const [state, setState] = useState<OverlayState>('blank')
  const [recordingVisualPhase, setRecordingVisualPhase] = useState<RecordingVisualPhase>('preparing')
  const [bars, setBars] = useState<number[]>(IDLE_BARS)
  const [elapsedSec, setElapsedSec] = useState(0)
  const [showDuration, setShowDuration] = useState(true)
  const [barCount, setBarCount] = useState(DEFAULT_BAR_COUNT)
  const [presentationId, setPresentationId] = useState(0)
  const [fallbackText, setFallbackText] = useState('')
  const [failureTitle, setFailureTitle] = useState('')
  const [failureDetail, setFailureDetail] = useState('')
  const [failureRecovery, setFailureRecovery] = useState<FailureRecovery>('unknown')
  const [cardToken, setCardToken] = useState(0)
  const [fallbackReason, setFallbackReason] = useState('')
  const [fallbackProcess, setFallbackProcess] = useState('')
  const [fallbackNudge, setFallbackNudge] = useState(false)
  const [thinkingNote, setThinkingNote] = useState<ThinkingNote | null>(null)
  const [answerQuestion, setAnswerQuestion] = useState('')
  const [answerText, setAnswerText] = useState('')
  const [answerSources, setAnswerSources] = useState<AnswerSource[]>([])
  const [answerNote, setAnswerNote] = useState('')
  const [thinkingAi, setThinkingAi] = useState(false)
  const [copyError, setCopyError] = useState(false)
  const [errorMessage, setErrorMessage] = useState('')
  const [toastText, setToastText] = useState('')
  const [toastTone, setToastTone] = useState<'info' | 'warn' | 'success'>('info')
  const [streamingText, setStreamingText] = useState('')
  const [streamingOn, setStreamingOn] = useState(false)
  const [copied, setCopied] = useState(false)
  const [thinkingDuration, setThinkingDuration] = useState(0)
  const [warning, setWarning] = useState('')
  const [warningTone, setWarningTone] = useState<'warn' | 'error'>('warn')
  const [modeLabel, setModeLabel] = useState('')
  const [concealed, setConcealed] = useState(false)
  const [baseWidth, setBaseWidth] = useState(0)

  const rootRef = useRef<HTMLDivElement | null>(null)
  const pillRef = useRef<HTMLDivElement | null>(null)
  const hideTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const cardRef = useRef<{
    presentationId: number
    state: OverlayState
    text: string
    token: number
  }>({
    presentationId: 0,
    state: 'blank',
    text: '',
    token: 0,
  })
  const preparingPaintFrameRef = useRef<number | null>(null)
  const pendingListeningVisualRef = useRef(false)
  const elapsedSecRef = useRef(0)

  const calculateThinkingDuration = (recordingSec: number): number => {
    if (recordingSec <= 5) return 2
    if (recordingSec <= 15) return 3
    if (recordingSec <= 30) return 4
    if (recordingSec <= 60) return 5
    if (recordingSec <= 120) return 7
    if (recordingSec <= 180) return 9
    if (recordingSec <= 240) return 11
    return 13
  }

  useEffect(() => {
    let disposed = false
    let removeOverlayListener: (() => void) | null = null

    const cancelPreparingPaint = () => {
      if (preparingPaintFrameRef.current !== null) {
        cancelAnimationFrame(preparingPaintFrameRef.current)
        preparingPaintFrameRef.current = null
      }
    }

    const beginPreparingVisual = () => {
      cancelPreparingPaint()
      pendingListeningVisualRef.current = false
      setRecordingVisualPhase('preparing')
      preparingPaintFrameRef.current = requestAnimationFrame(() => {
        preparingPaintFrameRef.current = requestAnimationFrame(() => {
          preparingPaintFrameRef.current = null
          if (disposed || !pendingListeningVisualRef.current) return
          pendingListeningVisualRef.current = false
          setRecordingVisualPhase('listening')
        })
      })
    }

    const handleOverlayState = (data: unknown) => {
      const payload = data as OverlayPayload
      if (typeof payload._overlayShowId === 'number') setPresentationId(payload._overlayShowId)
      setConcealed(payload._overlayConceal === true)
      if (typeof payload.baseWidth === 'number' && payload.baseWidth > 0) setBaseWidth(payload.baseWidth)
      if (isLocale(payload.locale)) setLocale(payload.locale)
      const nextElapsedSec = typeof payload.elapsedSec === 'number'
        ? payload.elapsedSec
        : elapsedSecRef.current

      if (payload.state) {
        if (payload.state === 'waiting') {
          beginPreparingVisual()
        } else if (payload.state === 'listening') {
          if (preparingPaintFrameRef.current !== null) {
            pendingListeningVisualRef.current = true
          } else {
            setRecordingVisualPhase('listening')
          }
        } else {
          cancelPreparingPaint()
          pendingListeningVisualRef.current = false
        }
        setState(payload.state)
        if (payload.state !== 'listening') {
          setBars((prev) => Array(prev.length).fill(3))
          setStreamingText('')
          setStreamingOn(false)
        }
        setCopied(false)
        setCopyError(false)
        if (payload.state !== 'fallback' && hideTimerRef.current) {
          clearTimeout(hideTimerRef.current)
          hideTimerRef.current = null
        }
        if (payload.state === 'thinking') {
          setThinkingDuration(calculateThinkingDuration(nextElapsedSec))
          setThinkingNote(payload.thinkingNote ?? null)
          setThinkingAi(payload.thinkingAi === true)
        } else {
          setThinkingNote(null)
          setThinkingAi(false)
        }
        if (payload.state !== 'failure') {
          setFailureRecovery('unknown')
        }
      }

      if (Array.isArray(payload.bars) && payload.bars.length > 0) setBars(payload.bars)
      if (typeof payload.elapsedSec === 'number') {
        elapsedSecRef.current = payload.elapsedSec
        setElapsedSec(payload.elapsedSec)
      }
      if (typeof payload.showDuration === 'boolean') setShowDuration(payload.showDuration)
      if (typeof payload.barCount === 'number' && payload.barCount > 0) setBarCount(payload.barCount)
      if (typeof payload.fallbackText === 'string') setFallbackText(payload.fallbackText)
      if (typeof payload.answerQuestion === 'string') setAnswerQuestion(payload.answerQuestion)
      if (typeof payload.answerText === 'string') setAnswerText(payload.answerText)
      if (Array.isArray(payload.answerSources)) {
        setAnswerSources(payload.answerSources.filter((source) => (
          source && typeof source.url === 'string' && /^https?:\/\//i.test(source.url)
        )))
      }
      if (typeof payload.answerNote === 'string') setAnswerNote(payload.answerNote)
      if (typeof payload.fallbackReason === 'string') setFallbackReason(payload.fallbackReason)
      if (typeof payload.fallbackProcess === 'string') setFallbackProcess(payload.fallbackProcess)
      if (typeof payload.fallbackNudge === 'boolean') setFallbackNudge(payload.fallbackNudge)
      if (typeof payload.cardToken === 'number') setCardToken(payload.cardToken)
      if (typeof payload.failureTitle === 'string') setFailureTitle(payload.failureTitle)
      if (typeof payload.failureDetail === 'string') setFailureDetail(payload.failureDetail)
      if (
        payload.failureRecovery === 'unknown'
        || payload.failureRecovery === 'history'
        || payload.failureRecovery === 'none'
      ) {
        setFailureRecovery(payload.failureRecovery)
      }
      if (typeof payload.errorMessage === 'string') setErrorMessage(payload.errorMessage)
      if (typeof payload.toastText === 'string') setToastText(payload.toastText)
      if (payload.toastTone === 'info' || payload.toastTone === 'warn' || payload.toastTone === 'success') {
        setToastTone(payload.toastTone)
      }
      if (typeof payload.warning === 'string') setWarning(payload.warning)
      if (payload.warningTone === 'warn' || payload.warningTone === 'error') setWarningTone(payload.warningTone)
      if (typeof payload.streamingText === 'string') setStreamingText(payload.streamingText)
      if (typeof payload.streaming === 'boolean') setStreamingOn(payload.streaming)
      if (typeof payload.modeLabel === 'string') setModeLabel(payload.modeLabel)
      if (payload.state === 'waiting') {
        setElapsedSec(0)
        setWarning('')
        setWarningTone('warn')
        setStreamingText('')
        setStreamingOn(false)
        setBars((prev) => Array(prev.length).fill(3))
      }

      if (!payload._overlayProbe) return
      const showId = payload._overlayShowId
      const generation = payload._overlayGeneration
      if (typeof showId !== 'number' || typeof generation !== 'number') return

      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          if (disposed) return
          const root = rootRef.current
          const content = root?.querySelector<HTMLElement>('[data-overlay-content]') ?? null
          const rootRect = root?.getBoundingClientRect()
          const contentRect = content?.getBoundingClientRect()
          const style = content ? window.getComputedStyle(content) : null
          const clippedTop = contentRect ? Math.max(0, -contentRect.top) : 0
          const healthy = Boolean(
            rootRect && contentRect
            && rootRect.width > 0 && rootRect.height > 0
            && contentRect.width > 0 && contentRect.height > 0
            && style?.display !== 'none'
            && style?.visibility !== 'hidden'
            && Number(style?.opacity ?? '1') > 0
          )
          void bridge.overlayRenderAck({
            showId,
            generation,
            healthy,
            overlayState: payload.state ?? 'unknown',
            documentVisibility: document.visibilityState,
            rootWidth: rootRect?.width ?? 0,
            rootHeight: rootRect?.height ?? 0,
            contentWidth: contentRect?.width ?? 0,
            contentHeight: contentRect?.height ?? 0,
            clippedTop,
            devicePixelRatio: window.devicePixelRatio,
            viewportWidth: window.innerWidth,
            viewportHeight: window.innerHeight,
            display: style?.display ?? 'missing',
            visibility: style?.visibility ?? 'missing',
            opacity: style?.opacity ?? 'missing',
          }).catch(() => { })
        })
      })
    }

    void bridge.listen<unknown>('overlay-state', (event) => handleOverlayState(event.payload))
      .then((unlisten) => {
        if (disposed) {
          unlisten()
          return
        }
        removeOverlayListener = unlisten
        void bridge.overlayReady(window.devicePixelRatio).catch(() => { })
      })

    return () => {
      disposed = true
      cancelPreparingPaint()
      pendingListeningVisualRef.current = false
      removeOverlayListener?.()
      if (hideTimerRef.current) {
        clearTimeout(hideTimerRef.current)
        hideTimerRef.current = null
      }
    }
  }, [])

  const copyHandlerRef = useRef<(source: 'button' | 'hotkey') => void>(() => { })
  copyHandlerRef.current = (source) => { void handleCopyFallback(source) }
  cardRef.current = { presentationId, state, text: fallbackText, token: cardToken }

  useEffect(() => {
    const removeCardHotkey = bridge.onCardHotkey(({ action, token }) => {
      if (action !== 'copy') return
      const card = cardRef.current
      if (card.state !== 'fallback' || !card.text || token !== card.token || token === 0) {
        addRuntimeEvent('info', 'overlay', 'Ignored a card hotkey that does not match the current card', {
          action,
          eventToken: token,
          cardToken: card.token,
          state: card.state,
        })
        return
      }
      copyHandlerRef.current('hotkey')
    })
    return removeCardHotkey
  }, [])

  const recordingPhase = state === 'waiting' || state === 'listening'
  const pillContentKey = recordingPhase ? 'recording' : state === 'thinking' ? 'thinking' : null
  const pillMorphKey = recordingPhase
    ? `recording:${warningTone}:${warning}:${formatRecordingTimer(elapsedSec).countdown ? 1 : 0}`
    : state === 'thinking'
      ? `thinking:${thinkingNote ?? ''}:${thinkingAi ? 'ai' : ''}`
      : state === 'toast'
        ? `toast:${toastTone}:${toastText}`
        : state === 'error'
          ? `error:${errorMessage}`
          : state
  const { animateContent: animatePillContent } = usePillMorph(
    pillRef,
    pillMorphKey,
    presentationId,
    pillContentKey ?? pillMorphKey,
  )
  const visuallyListening = state === 'listening' && recordingVisualPhase === 'listening'
  const captionLive = visuallyListening && (streamingOn || streamingText.trim().length > 0)
  const { mounted: showStreamingBubble, text: captionSource } = useLingeringCaption(
    captionLive,
    streamingText,
    state === 'thinking' || state === 'inserted' || state === 'toast' || state === 'error',
    CAPTION_FADE_OUT_MS,
  )
  // Quiet mode pill only for non-default voice actions (e.g. Edit selection); no mic name flashing.
  const showModeHint = Boolean(modeLabel.trim() && (visuallyListening || state === 'thinking'))

  const { text: timerText, countdown: inCountdown, remainingSec } = useMemo(
    () => formatRecordingTimer(elapsedSec),
    [elapsedSec],
  )
  const urgent = inCountdown && remainingSec <= 10
  const normalizedBars = barCount === bars.length
    ? bars
    : Array.from({ length: barCount }, (_, index) => bars[index] ?? 3)
  // Keep the level meter compact and quiet (up to 10 bars, trimmed cleanly when warnings/countdown appear).
  const maxMeterBars = Math.min(10, normalizedBars.length)
  const barBudget = warning && inCountdown
    ? Math.max(4, Math.floor(maxMeterBars / 2))
    : (warning || inCountdown
      ? Math.max(5, Math.floor((maxMeterBars * 2) / 3))
      : maxMeterBars)
  const visibleBars = useMemo(() => {
    if (normalizedBars.length <= barBudget) return normalizedBars
    const step = normalizedBars.length / barBudget
    return Array.from({ length: barBudget }, (_, i) => {
      const start = Math.floor(i * step)
      const end = Math.max(start + 1, Math.floor((i + 1) * step))
      let sum = 0
      for (let j = start; j < end; j++) sum += normalizedBars[j]
      return sum / (end - start)
    })
  }, [normalizedBars, barBudget])

  const timerColor = inCountdown
    ? (urgent ? '#fb923c' : '#fbbf24')
    : 'var(--overlay-text-muted)'

  const handleCopyFallback = async (source: 'button' | 'hotkey' = 'button') => {
    if (!fallbackText) return
    const cardAtStart = presentationId
    try {
      await bridge.copyText(fallbackText)
      if (cardAtStart !== cardRef.current.presentationId) {
        addRuntimeEvent('info', 'overlay', 'Ignored a copy result from a superseded card', {
          cardAtStart,
          currentCard: cardRef.current.presentationId,
        })
        return
      }
      setCopied(true)
      setCopyError(false)
      addRuntimeEvent('info', 'overlay', 'Result card copied', {
        textLen: fallbackText.length,
        source,
      })

      if (hideTimerRef.current) clearTimeout(hideTimerRef.current)
      hideTimerRef.current = setTimeout(() => {
        if (cardAtStart !== cardRef.current.presentationId) return
        dismissCard('copied')
        hideTimerRef.current = null
      }, 500)
    } catch (error) {
      addRuntimeEvent('error', 'overlay', 'Result card copy failed', {
        error: String(error),
        source,
      })
      if (cardAtStart !== cardRef.current.presentationId) return
      setCopied(false)
      setCopyError(true)
    }
  }

  const dismissCard = (reason: string) => {
    const token = cardRef.current.token
    addRuntimeEvent('info', 'overlay', 'Card dismissed', { reason, state: cardRef.current.state, token })
    void bridge.setEscapeActionMode('off')
    void bridge.setCardHotkeys([])
    void bridge.hideOverlay()
    void bridge.notifyCardDismissed(reason, token).catch(() => { })
  }

  const handleDismissCard = () => { dismissCard('user_closed') }

  const handleAllowDirectInsert = async () => {
    const process = fallbackProcess
    if (!process) return
    try {
      await bridge.addDirectInsertApp(process)
      addRuntimeEvent('info', 'overlay', 'Direct insert allowed for app', { process })
      dismissCard('allow_direct_insert')
    } catch (error) {
      addRuntimeEvent('error', 'overlay', 'Failed to allow direct insert', { process, error: String(error) })
    }
  }

  const handleCopyAnswer = async () => {
    if (!answerText) return
    const cardAtStart = presentationId
    try {
      await bridge.copyText(answerText)
      if (cardAtStart !== cardRef.current.presentationId) return
      setCopied(true)
      setCopyError(false)
      addRuntimeEvent('info', 'overlay', 'Answer card copied', { textLen: answerText.length })
    } catch (error) {
      addRuntimeEvent('error', 'overlay', 'Answer card copy failed', { error: String(error) })
      if (cardAtStart !== cardRef.current.presentationId) return
      setCopied(false)
      setCopyError(true)
    }
  }

  const handleOpenSource = (url: string) => {
    addRuntimeEvent('info', 'overlay', 'Answer source opened')
    void bridge.requestOpenLinkFromOverlay(url).catch(() => { })
  }

  const isCanceledToast = state === 'toast'
    && toastTone === 'info'
    && /^cancel/i.test(toastText.trim())

  const thinkingLabel = thinkingNote === 'late'
    ? t('overlay.awaitingLateResult')
    : thinkingNote === 'translate'
      ? t('overlay.translating')
      : thinkingNote === 'ask'
        ? t('overlay.asking')
        : thinkingNote === 'edit'
          ? t('overlay.thinkingEdit')
          : t(thinkingAi ? 'overlay.processingAi' : 'overlay.processing')

  const reduceMotion = prefersReducedMotion()

  return (
    <div
      ref={rootRef}
      className="pointer-events-none flex h-full items-end justify-center pb-4"
      style={concealed ? { opacity: 0 } : undefined}
    >
      {state === 'blank' ? null : state === 'fallback' ? (
        <div
          data-overlay-content
          className="pointer-events-auto flex w-full max-w-[520px] flex-col rounded-xl px-4 py-3.5"
          style={{
            background: 'var(--overlay-bg)',
            color: 'var(--overlay-text)',
            boxShadow: 'var(--overlay-shadow)',
            backdropFilter: 'blur(12px)',
          }}
        >
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0 space-y-0.5">
              <span className="block text-xs font-medium tracking-wide" style={{ color: 'var(--overlay-text)' }}>
                {t('overlay.recognizedText')}
              </span>
              <span className="block text-xs leading-4" style={{ color: copyError ? '#fca5a5' : 'var(--overlay-text-muted)', textWrap: 'pretty' }}>
                {copyError
                  ? t('overlay.copyFailedHint')
                  : fallbackReason === 'insertion_timeout'
                    ? t('overlay.insertionTimeoutHint')
                    : fallbackReason === 'insert_unconfirmed' || fallbackReason === 'paste_unconfirmed'
                      ? t('overlay.mayBeInsertedHint')
                      : fallbackReason === 'translate_no_ai'
                        ? t('overlay.translateNoAiHint')
                        : fallbackReason === 'translate_failed'
                          ? t('overlay.translateFailedHint')
                          : SELECTION_HINTS[fallbackReason]
                            ? t(SELECTION_HINTS[fallbackReason], { key: IS_MAC ? '⌘C' : 'Ctrl + C' })
                            : t(IS_MAC ? 'overlay.fallbackHintMac' : 'overlay.fallbackHint')}
              </span>
            </div>
            <div className="flex shrink-0 items-center gap-1.5">
              {fallbackReason === 'insert_unconfirmed' && fallbackProcess && (
                <button
                  type="button"
                  onClick={() => { void handleAllowDirectInsert() }}
                  title={t('overlay.alwaysInsertTitle', { app: fallbackProcess })}
                  className={`inline-flex h-8 items-center rounded-lg border px-2.5 text-xs transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60 ${fallbackNudge
                    ? 'border-sky-400/50 bg-sky-500/20 font-medium text-white hover:bg-sky-500/30'
                    : 'border-white/15 bg-white/5 text-white/85 hover:bg-white/15 hover:text-white'
                    }`}
                >
                  {t('overlay.alwaysInsert')}
                </button>
              )}
              <button
                type="button"
                onClick={() => { void handleCopyFallback('button') }}
                title={copied ? t('overlay.copied') : t(IS_MAC ? 'overlay.copyTextWithHotkeyMac' : 'overlay.copyTextWithHotkey')}
                aria-label={copied ? t('overlay.copied') : t('overlay.copyText')}
                aria-keyshortcuts={IS_MAC ? 'Meta+C' : 'Control+C'}
                className={`inline-flex h-8 items-center gap-1.5 rounded-lg border px-2.5 text-xs font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60 ${copied
                  ? 'border-emerald-400/40 bg-emerald-500/15 text-emerald-200'
                  : 'border-white/15 bg-white/10 text-white hover:bg-white/20'
                  }`}
              >
                {copied ? <SuccessCheck className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" aria-hidden />}
                <span>{copied ? t('overlay.copied') : t('overlay.copy')}</span>
              </button>
              <button
                type="button"
                onClick={handleDismissCard}
                title={t('window.close')}
                aria-label={t('overlay.dismissAria')}
                className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-white/75 transition-colors hover:bg-white/15 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60"
              >
                <X className="h-4 w-4" aria-hidden />
              </button>
            </div>
          </div>
          <div
            className="mt-3 flex-1 overflow-hidden rounded-lg border px-3 py-2.5"
            style={{
              background: 'var(--overlay-surface)',
              borderColor: 'rgba(255, 255, 255, 0.08)',
            }}
          >
            <p className="max-h-24 overflow-auto pr-1 text-sm leading-6 select-text">
              {fallbackText || t('overlay.noText')}
            </p>
          </div>
        </div>
      ) : state === 'answer' ? (
        <div
          data-overlay-content
          className="pointer-events-auto flex w-full max-w-[560px] flex-col rounded-xl px-4 py-4"
          style={{
            background: 'var(--overlay-bg)',
            color: 'var(--overlay-text)',
            boxShadow: 'var(--overlay-shadow)',
            backdropFilter: 'blur(12px)',
          }}
        >
          <div className="flex h-8 items-center justify-between gap-3">
            <span className="flex min-w-0 items-center gap-1.5 text-xs font-medium tracking-wider" style={{ color: 'var(--overlay-text-muted)' }}>
              <Sparkles aria-hidden className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
              {t('overlay.answerTitle')}
            </span>
            <div className="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onClick={() => { void handleCopyAnswer() }}
                title={copied ? t('overlay.copied') : t('overlay.copyAnswer')}
                aria-label={t('overlay.copyAnswer')}
                className={`inline-flex h-8 w-8 items-center justify-center rounded-lg border transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60 ${copied
                  ? 'border-emerald-400/40 bg-emerald-500/15 text-emerald-200'
                  : 'border-white/15 bg-white/10 text-white hover:bg-white/20'
                  }`}
              >
                {copied ? <SuccessCheck className="h-4 w-4" /> : <Copy className="h-4 w-4" aria-hidden />}
              </button>
              <button
                type="button"
                onClick={handleDismissCard}
                title={t('window.close')}
                aria-label={t('overlay.dismissAria')}
                className="inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-white/75 transition-colors hover:bg-white/15 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60"
              >
                <X className="h-4 w-4" aria-hidden />
              </button>
            </div>
          </div>
          <p className="mt-2 truncate text-xs leading-5 select-text" style={{ color: 'var(--overlay-text-muted)' }} title={answerQuestion}>
            {t('overlay.answerQuestion', { question: answerQuestion })}
          </p>
          <div
            className="mt-3 overflow-hidden rounded-lg border px-3 py-3"
            style={{
              background: 'var(--overlay-surface)',
              borderColor: 'rgba(255, 255, 255, 0.08)',
            }}
          >
            <p className="max-h-[270px] overflow-auto whitespace-pre-wrap break-words pr-1 text-sm leading-6 select-text">
              {answerText}
            </p>
          </div>
          {answerSources.length > 0 && (
            <div className="mt-3 max-h-[64px] overflow-auto pr-1 text-xs leading-5">
              <span style={{ color: 'var(--overlay-text-muted)' }}>{t('overlay.answerSources')}</span>
              {answerSources.map((source, index) => (
                <button
                  key={source.url}
                  type="button"
                  onClick={() => handleOpenSource(source.url)}
                  title={source.url}
                  className="block w-full truncate text-left underline-offset-2 hover:underline"
                  style={{ color: 'var(--overlay-text)' }}
                >
                  {`${index + 1}. ${source.title}`}
                </button>
              ))}
            </div>
          )}
          {(answerNote || copyError) && (
            <p className="mt-2 text-xs leading-4" style={{ color: copyError ? '#fca5a5' : 'var(--overlay-text-muted)' }}>
              {copyError ? t('overlay.copyFailedHint') : answerNote}
            </p>
          )}
        </div>
      ) : state === 'failure' ? (
        <div
          data-overlay-content
          className="pointer-events-auto relative grid w-full max-w-[480px] grid-cols-[auto_1fr] items-start gap-x-2.5 rounded-xl px-4 py-3.5"
          style={{
            background: 'var(--overlay-bg)',
            color: 'var(--overlay-text)',
            boxShadow: 'var(--overlay-shadow)',
            backdropFilter: 'blur(12px)',
          }}
        >
          <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-red-400" aria-hidden />
          <span className="min-w-0 pr-9 text-sm font-medium leading-5">
            {failureTitle || t('overlay.genericError')}
          </span>
          <button
            type="button"
            onClick={handleDismissCard}
            title={t('window.close')}
            aria-label={t('overlay.dismissAria')}
            className="absolute right-3 top-3 inline-flex h-8 w-8 items-center justify-center rounded-lg border border-white/15 bg-white/5 text-white/75 transition-colors hover:bg-white/15 hover:text-white focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-white/60"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
          {failureDetail && (
            <span
              className="col-start-2 mt-1 pr-9 text-xs leading-5 select-text"
              style={{ color: 'var(--overlay-text-muted)', textWrap: 'pretty' }}
            >
              {failureDetail}
            </span>
          )}
          {failureRecovery !== 'unknown' && (
            <span
              className="col-start-2 mt-2 text-xs leading-5"
              style={{ color: 'var(--overlay-text-muted)', textWrap: 'pretty' }}
            >
              {failureRecovery === 'history'
                ? t('overlay.failureRecoverFromHistory')
                : t('overlay.failureNoRecording')}
            </span>
          )}
        </div>
      ) : (
        <div
          data-overlay-content
          className="flex flex-col items-center gap-2"
        >
          {showModeHint && (
            <div
              className="pointer-events-none flex min-w-0 max-w-[calc(100vw-16px)] items-center gap-1.5 overflow-hidden whitespace-nowrap rounded-full px-2.5 py-1"
              style={{
                background: 'var(--overlay-bg)',
                color: 'var(--overlay-text)',
                boxShadow: 'var(--overlay-shadow)',
                backdropFilter: 'blur(12px)',
              }}
            >
              <Sparkles className="h-3 w-3 shrink-0" strokeWidth={2} style={{ color: 'var(--overlay-text-muted)' }} aria-hidden />
              <span className="shrink-0 text-2xs font-medium" style={{ color: 'var(--overlay-text)' }}>
                {modeLabel}
              </span>
            </div>
          )}

          {showStreamingBubble && <CaptionBubble live={captionLive} text={captionSource} />}

          <div
            ref={pillRef}
            className={`relative flex max-w-[calc(100vw-8px)] items-center overflow-hidden whitespace-nowrap rounded-full px-3.5 py-2${recordingPhase && recordingVisualPhase === 'preparing' ? ' overlay-pill-recording-waiting' : ''}${recordingPhase && recordingVisualPhase === 'listening' ? ' overlay-pill-recording-listening' : ''}`}
            style={{
              minHeight: '36px',
              boxShadow: recordingPhase && recordingVisualPhase === 'preparing' ? undefined : 'var(--overlay-shadow)',
              ...((recordingPhase || state === 'thinking') && baseWidth > 0 ? { maxWidth: `min(calc(100vw - 8px), ${baseWidth - 8}px)` } : {}),
            }}
          >
            <span
              key={presentationId}
              aria-hidden
              className="overlay-pill-surface overlay-pill-surface-enter absolute inset-0 rounded-full"
              style={{
                background: 'var(--overlay-bg)',
                boxShadow: 'inset 0 0 0 1px var(--overlay-border)',
                backdropFilter: 'blur(12px)',
              }}
            />

            {recordingPhase ? (
              <div
                className="overlay-recording-stage relative z-[1] min-w-0"
                style={{ color: 'var(--overlay-text)' }}
              >
                <div className="overlay-preparing-indicator" aria-hidden>
                  {[0, 1, 2].map((index) => (
                    <span
                      key={index}
                      className="overlay-preparing-dot rounded-full"
                      style={{ animationDelay: `${index * 110}ms` }}
                    />
                  ))}
                </div>
                <div
                  className="overlay-recording-content flex min-w-0 items-center gap-2"
                  aria-hidden={recordingVisualPhase !== 'listening'}
                >
                  {warning && warningTone === 'error' ? (
                    <div
                      key={warning}
                      className="overlay-attention flex items-center gap-1.5 whitespace-nowrap text-xs font-medium"
                      style={{ height: '20px', color: '#fca5a5' }}
                    >
                      <AlertCircle className="h-3.5 w-3.5 shrink-0 text-red-400" aria-hidden />
                      <span>{warning}</span>
                    </div>
                  ) : (
                    <>
                      <span
                        aria-hidden
                        className={`h-2 w-2 shrink-0 rounded-full${reduceMotion ? '' : ' overlay-breathe'}`}
                        style={{ backgroundColor: '#f87171' }}
                      />
                      <div className="flex min-w-0 items-center gap-[2.5px] overflow-hidden" style={{ height: '18px' }}>
                        {visibleBars.map((height, index) => {
                          const clamped = Math.min(15, Math.max(3, height * 0.85))
                          const level = (clamped - 3) / 12
                          return (
                            <span
                              key={index}
                              className="block w-[2px] rounded-full"
                              style={{
                                backgroundColor: 'var(--overlay-text)',
                                height: `${clamped}px`,
                                opacity: 0.34 + level * 0.62,
                                transition: reduceMotion ? undefined : 'height 65ms ease-out, opacity 65ms ease-out',
                              }}
                            />
                          )
                        })}
                      </div>
                      {showDuration && (
                        <span
                          className={`shrink-0 whitespace-nowrap text-right font-mono tabular-nums text-xs${inCountdown ? ' font-medium' : ''}${urgent ? ' overlay-breathe' : ''}`}
                          style={{ color: timerColor }}
                        >
                          {timerText}
                        </span>
                      )}
                      {warning && (
                        <span key={warning} className="overlay-attention shrink-0 whitespace-nowrap text-xs" style={{ color: '#fbbf24' }}>
                          {warning}
                        </span>
                      )}
                    </>
                  )}
                </div>
              </div>
            ) : (
              <div
                key={pillContentKey ?? pillMorphKey}
                className={`relative z-[1] flex min-w-0 items-center${animatePillContent ? ' overlay-pill-content-enter' : ''}`}
                style={{ color: 'var(--overlay-text)' }}
              >
                {state === 'thinking' && (
                  <div className="flex items-center gap-2">
                    <div
                      className="relative h-1 w-9 overflow-hidden rounded-full bg-white/15"
                      style={{ '--estimate': `${thinkingDuration}s` } as CSSProperties}
                    >
                      <div className="overlay-progress-estimate absolute inset-0">
                        <div
                          className="overlay-progress-creep absolute inset-0 rounded-full"
                          style={{ backgroundColor: 'rgba(243, 244, 246, 0.88)' }}
                        />
                      </div>
                      <div className="overlay-progress-sheen absolute inset-y-0 left-0 rounded-full" aria-hidden />
                    </div>
                    <span className="flex items-center gap-1.5 text-xs font-medium whitespace-nowrap" style={{ color: 'var(--overlay-text)' }}>
                      {thinkingAi && thinkingNote !== 'late' && (
                        <Sparkles aria-hidden className="overlay-ai-sparkle h-3.5 w-3.5 shrink-0" strokeWidth={2} style={{ color: 'var(--overlay-text-muted)' }} />
                      )}
                      {thinkingLabel}
                    </span>
                  </div>
                )}

                {state === 'inserted' && (
                  <div className="flex items-center gap-1.5">
                    <SuccessCheck className="h-3.5 w-3.5 shrink-0 text-emerald-400" />
                    <span className="whitespace-nowrap text-xs font-medium" style={{ color: 'var(--overlay-text)' }}>
                      {toastText || t('overlay.inserted')}
                    </span>
                  </div>
                )}

                {(state === 'cancelled' || state === 'canceled') && (
                  <div className="flex items-center gap-1.5">
                    <X className="h-3.5 w-3.5 shrink-0" style={{ color: 'var(--overlay-text-muted)' }} aria-hidden />
                    <span className="whitespace-nowrap text-xs font-medium" style={{ color: 'var(--overlay-text-muted)' }}>
                      {toastText || t('overlay.toastCanceled')}
                    </span>
                  </div>
                )}

                {state === 'error' && (
                  <div className="flex items-center gap-1.5">
                    <AlertCircle className="h-3.5 w-3.5 shrink-0 text-red-400" aria-hidden />
                    <span className="text-xs font-medium" style={{ color: '#fecaca' }}>
                      {errorMessage || t('overlay.genericError')}
                    </span>
                  </div>
                )}

                {state === 'toast' && (
                  <div className="flex items-center gap-1.5">
                    {toastTone === 'success' ? (
                      <>
                        <Check className="h-3.5 w-3.5 shrink-0 text-emerald-400" aria-hidden />
                        <span className="whitespace-nowrap text-xs font-medium" style={{ color: 'var(--overlay-text)' }}>
                          {toastText}
                        </span>
                      </>
                    ) : toastTone === 'warn' ? (
                      <>
                        <AlertCircle className="h-3.5 w-3.5 shrink-0 text-amber-400" aria-hidden />
                        <span className="whitespace-nowrap text-xs font-medium" style={{ color: '#fde68a' }}>
                          {toastText}
                        </span>
                      </>
                    ) : isCanceledToast ? (
                      <>
                        <X className="h-3.5 w-3.5 shrink-0" style={{ color: 'var(--overlay-text-muted)' }} aria-hidden />
                        <span className="whitespace-nowrap text-xs font-medium" style={{ color: 'var(--overlay-text-muted)' }}>
                          {toastText}
                        </span>
                      </>
                    ) : (
                      <span className="whitespace-nowrap text-xs font-medium" style={{ color: 'var(--overlay-text)' }}>
                        {toastText}
                      </span>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
