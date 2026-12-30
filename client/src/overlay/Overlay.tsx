import * as bridge from '../services/bridge'
import { useEffect, useRef, useState } from 'react'
import { Copy, Sparkles, X } from 'lucide-react'
import { SuccessCheck } from '@/components/ui/success-check'
import { isLocale, setLocale, type TranslationKey } from '@/i18n'
import { useT } from '@/i18n/useT'
import { addRuntimeEvent } from '../services/debugLog'
import { formatRecordingTimer } from '../services/recorder/types'
import './overlay.css'

/**
 * `blank` renders nothing and is emitted right before native `hide()` so the
 * compositor never flashes stale text on the next presentation.
 */
type OverlayState =
  | 'blank'
  | 'waiting'
  | 'listening'
  | 'thinking'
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
}

const WAVE_BARS = 10
const IDLE_BARS: number[] = Array(WAVE_BARS).fill(3)
/** Nobody notices a shorter wait. After it the bar says what it waits for. */
const SLOW_MS = 400

const UNSURE = new Set(['insertion_timeout', 'insert_unconfirmed', 'paste_unconfirmed'])
const HINTS: Record<string, TranslationKey> = {
  translate_no_ai: 'overlay.translateNoAiHint',
  translate_failed: 'overlay.translateFailedHint',
  selection_failed: 'overlay.selectionFailedHint',
  selection_unreadable: 'overlay.selectionUnreadableHint',
  selection_moved: 'overlay.selectionMovedHint',
  selection_has_objects: 'overlay.selectionHasObjectsHint',
  focus_changed: 'overlay.focusChangedHint',
  password_field: 'overlay.passwordFieldHint',
}

/** What each state shows: docs/DESIGN_GUIDELINE.md, chapter 7. overlay_native/draw.rs must look the same. */
function Wave({ bars }: { bars: number[] }) {
  return (
    <span className="simple-overlay-wave" aria-hidden>
      {Array.from({ length: WAVE_BARS }, (_, i) => {
        const from = Math.floor(i * bars.length / WAVE_BARS)
        const part = bars.slice(from, Math.max(from + 1, Math.floor((i + 1) * bars.length / WAVE_BARS)))
        const level = part.reduce((sum, bar) => sum + bar, 0) / Math.max(1, part.length)
        return <i key={i} style={{ height: Math.min(16, Math.max(3, level * 0.89)) }} />
      })}
    </span>
  )
}

function Problem({ tone }: { tone: 'warn' | 'error' }) {
  return (
    <svg className="simple-overlay-problem" data-tone={tone} width="16" height="16" viewBox="0 0 16 16" aria-hidden>
      <circle cx="8" cy="8" r="6.5" />
      <path d="M8 4.8v3.7M8 11v.1" />
    </svg>
  )
}

function Working() {
  return (
    <svg className="simple-overlay-working" width="14" height="14" viewBox="0 0 16 16" aria-hidden>
      <circle cx="8" cy="8" r="6" />
      <path d="M8 2a6 6 0 0 1 6 6" />
    </svg>
  )
}

export default function Overlay() {
  const t = useT()
  const [state, setState] = useState<OverlayState>('blank')
  const [slow, setSlow] = useState(false)
  const [bars, setBars] = useState<number[]>(IDLE_BARS)
  const [elapsedSec, setElapsedSec] = useState(0)
  const [showDuration, setShowDuration] = useState(true)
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
  const [copied, setCopied] = useState(false)
  const [warning, setWarning] = useState('')
  const [warningTone, setWarningTone] = useState<'warn' | 'error'>('warn')
  const [modeLabel, setModeLabel] = useState('')
  const [concealed, setConcealed] = useState(false)

  const rootRef = useRef<HTMLDivElement | null>(null)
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

  useEffect(() => {
    if (state !== 'waiting') return
    const id = setTimeout(() => setSlow(true), SLOW_MS)
    return () => {
      clearTimeout(id)
      setSlow(false)
    }
  }, [state, presentationId])

  useEffect(() => {
    let disposed = false
    let removeOverlayListener: (() => void) | null = null

    const handleOverlayState = (data: unknown) => {
      const payload = data as OverlayPayload
      if (typeof payload._overlayShowId === 'number') setPresentationId(payload._overlayShowId)
      setConcealed(payload._overlayConceal === true)
      if (isLocale(payload.locale)) setLocale(payload.locale)

      if (payload.state) {
        setState(payload.state)
        if (payload.state !== 'listening') {
          setBars(IDLE_BARS)
          setStreamingText('')
        }
        setCopied(false)
        setCopyError(false)
        if (payload.state !== 'fallback' && hideTimerRef.current) {
          clearTimeout(hideTimerRef.current)
          hideTimerRef.current = null
        }
        if (payload.state === 'thinking') {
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
      if (typeof payload.elapsedSec === 'number') setElapsedSec(payload.elapsedSec)
      if (typeof payload.showDuration === 'boolean') setShowDuration(payload.showDuration)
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
      if (typeof payload.modeLabel === 'string') setModeLabel(payload.modeLabel)
      if (payload.state === 'waiting') {
        setElapsedSec(0)
        setWarning('')
        setWarningTone('warn')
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

  const recording = state === 'waiting' || state === 'listening'
  const starting = state === 'waiting' && slow
  const timer = formatRecordingTimer(elapsedSec)
  const caption = state === 'listening' ? streamingText.trim() : ''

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

  const thinkingLabel = thinkingNote === 'late'
    ? t('overlay.awaitingLateResult')
    : thinkingNote === 'translate'
      ? t('overlay.translating')
      : thinkingNote === 'ask'
        ? t('overlay.asking')
        : thinkingNote === 'edit'
          ? t('overlay.thinkingEdit')
          : t(thinkingAi ? 'overlay.processingAi' : 'overlay.processing')

  const unsure = UNSURE.has(fallbackReason)
  const hint = unsure ? 'overlay.unsureHint' : HINTS[fallbackReason] ?? 'overlay.fallbackHint'

  /** A problem, or words with nothing next to them. null while recording or working. */
  const message: { tone: 'info' | 'warn' | 'error'; text: string } | null = state === 'error'
    ? { tone: 'error', text: errorMessage || t('overlay.genericError') }
    : state === 'toast'
      ? { tone: toastTone === 'warn' ? 'warn' : 'info', text: toastText }
      : state === 'listening' && warning && warningTone === 'error'
        ? { tone: 'error', text: warning }
        : null

  return (
    <div
      ref={rootRef}
      className="simple-overlay pointer-events-none flex h-full items-end justify-center pb-4"
      style={concealed ? { opacity: 0 } : undefined}
    >
      {state === 'blank' ? null : state === 'fallback' ? (
        <div data-overlay-content className="simple-overlay-card pointer-events-auto w-full max-w-[520px]">
          <p className="simple-overlay-title">{t(unsure ? 'overlay.unsureTitle' : 'overlay.notInsertedTitle')}</p>
          <p className="simple-overlay-hint truncate" role="status" data-failed={copyError || undefined}>
            {t(copyError ? 'overlay.copyFailedHint' : hint)}
          </p>
          <div className="simple-overlay-text"><p>{fallbackText || t('overlay.noText')}</p></div>
          <div className="simple-overlay-actions">
            {fallbackReason === 'insert_unconfirmed' && fallbackProcess && (
              <button
                type="button"
                onClick={() => { void handleAllowDirectInsert() }}
                title={t('overlay.alwaysInsertTitle', { app: fallbackProcess })}
                className="simple-overlay-button mr-auto"
                data-tone={fallbackNudge ? 'accent' : undefined}
              >
                {t('overlay.alwaysInsert')}
              </button>
            )}
            <button type="button" onClick={handleDismissCard} className="simple-overlay-button">
              {t('window.close')}
            </button>
            <button
              type="button"
              onClick={() => { void handleCopyFallback('button') }}
              aria-keyshortcuts="Control+C Meta+C"
              className="simple-overlay-button simple-overlay-button-main"
            >
              {t(copied ? 'overlay.copied' : 'overlay.copy')}
            </button>
          </div>
        </div>
      ) : state === 'answer' ? (
        <div
          data-overlay-content
          className="simple-overlay-card pointer-events-auto flex w-full max-w-[560px] flex-col rounded-xl px-4 py-4"
          style={{
            background: 'var(--overlay-bg)',
            color: 'var(--overlay-text)',
            boxShadow: 'var(--overlay-shadow)',
            backdropFilter: 'blur(12px)',
          }}
        >
          <div className="flex h-8 items-center justify-between gap-3">
            <span className="simple-overlay-title flex min-w-0 items-center gap-1.5" style={{ color: 'var(--overlay-text-muted)' }}>
              <Sparkles aria-hidden className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
              {t('overlay.answerTitle')}
            </span>
            <div className="flex shrink-0 items-center gap-1.5">
              <button
                type="button"
                onClick={() => { void handleCopyAnswer() }}
                title={copied ? t('overlay.copied') : t('overlay.copyAnswer')}
                aria-label={t('overlay.copyAnswer')}
                className="simple-overlay-button w-8"
                data-tone={copied ? 'success' : undefined}
              >
                {copied ? <SuccessCheck className="h-4 w-4" /> : <Copy className="h-4 w-4" aria-hidden />}
              </button>
              <button
                type="button"
                onClick={handleDismissCard}
                title={t('window.close')}
                aria-label={t('overlay.dismissAria')}
                className="simple-overlay-button w-8"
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
              borderColor: 'var(--overlay-border)',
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
            <p className="mt-2 text-xs leading-4" style={{ color: copyError ? 'var(--overlay-error)' : 'var(--overlay-text-muted)' }}>
              {copyError ? t('overlay.copyFailedHint') : answerNote}
            </p>
          )}
        </div>
      ) : state === 'failure' ? (
        <div data-overlay-content className="simple-overlay-card pointer-events-auto relative flex w-full max-w-[480px] gap-2 pr-14">
          <Problem tone="error" />
          <div className="min-w-0">
            <p className="simple-overlay-title">{failureTitle || t('overlay.genericError')}</p>
            {failureDetail && <p className="simple-overlay-hint select-text">{failureDetail}</p>}
            {failureRecovery !== 'unknown' && (
              <p className="simple-overlay-hint">
                {t(failureRecovery === 'history' ? 'overlay.failureRecoverFromHistory' : 'overlay.failureNoRecording')}
              </p>
            )}
          </div>
          <button
            type="button"
            onClick={handleDismissCard}
            title={t('window.close')}
            aria-label={t('window.close')}
            className="simple-overlay-button absolute right-3 top-2.5 w-8"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
      ) : (
        <div data-overlay-content className="flex flex-col items-center gap-2">
          {caption && (
            <div className="simple-overlay-caption">
              <div><p>{caption}</p></div>
            </div>
          )}
          <div className="simple-overlay-bar" role={recording && !message ? undefined : 'status'}>
            {message ? (
              <>
                {message.tone !== 'info' && <Problem tone={message.tone} />}
                <span className="truncate">{message.text}</span>
              </>
            ) : recording ? (
              <>
                <span className="simple-overlay-dot" data-on={state === 'listening' || undefined} aria-hidden />
                {modeLabel.trim() && <span>{modeLabel}</span>}
                {starting ? <span>{t('overlay.starting')}</span> : <Wave bars={state === 'waiting' ? IDLE_BARS : bars} />}
                {state === 'listening' && warning
                  ? <span className="simple-overlay-attention truncate">{warning}</span>
                  : showDuration && !starting && (
                    <span className={timer.countdown ? 'simple-overlay-attention' : 'simple-overlay-time'}>{timer.text}</span>
                  )}
              </>
            ) : (
              <>
                <Working />
                <span>{thinkingLabel}</span>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
