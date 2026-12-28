import { invoke } from '@tauri-apps/api/core'
import { addRuntimeEvent, AI_EVENT_REQUEST, AI_LOG_SOURCE } from '../debugLog'
import {
  AI_PROVIDER_LIST,
  POLISH_TIMEOUT_MS,
  checkPolishPlausibility,
  joinAddedLines,
  preparePolish,
  tidyPolishOutput,
  type AiProviderId,
} from '../polish'
import { hasApiKey } from '../secrets'
import { getSetting } from '../store'
import type { ClientAiConfig } from './selectionAi'
import {
  resolveAndLogAiOutcome,
  type AiEvidence,
  type AiOutcomeContext,
  type AiPolicy,
} from './aiPolicy'
import type { AiExecutionSource, AiExecutionStatus, StartOptions } from './types'
import { CLIENT_AI_TIMEOUT_MS, computeAiPolishTimeoutMs } from './aiTimeout'
import { looksUntranslated, withStrictTranslation } from '../voiceActions/untranslated'
import { applyTextReplacementsBeforeAi } from '../textReplacement'
import { VOICE_EDIT_PROMPT } from './lightPrompts'
import { quotaCap, quotaPolish } from './quotaFallback'

interface AiResult {
  text: string
  elapsed_ms: number
}

export interface ClientAiPolishResult {
  llmText: string
  llmMs: number
  contextApplied?: boolean
  aiSource: AiExecutionSource
  aiStatus: AiExecutionStatus
  aiProvider?: string
  aiModel?: string
  /** 跳过 / 失败的稳定原因码，供日志与历史共用。成功时为 undefined。 */
  aiReason?: string
  /** 是否真的向 AI 发出过调用。用来交叉验证「跳过确实没调用」。 */
  aiAttempted: boolean
}

interface ClientAiPolishOptions {
  asrText: string
  startOptions?: Readonly<StartOptions>
  /**
   * 本次策略。**必须由调用方算好传进来**，不在这里重算：
   * 时长门槛、总开关、路由此前在五处各判一遍，结论已经漂移过。
   */
  policy: AiPolicy
  /** 落 ai.outcome 用；同一个 operationId 只会写出一条。 */
  outcomeContext: AiOutcomeContext
  logSource: string
  /** 异步读设置和原生请求结束后都要验代；false 表示结果已经属于旧录音。 */
  isCurrent?: () => boolean
}

const CREDENTIAL_PROVIDERS = new Set<string>(AI_PROVIDER_LIST.map((p) => p.id))
const ERROR_CODE_PREFIX = /^sayit_error:([a-z0-9_]+):/i

function isCredentialProvider(provider: string): provider is AiProviderId {
  return CREDENTIAL_PROVIDERS.has(provider)
}

/** Extract only a safe reason code from an error; never log raw messages that might echo URLs, keys, or text. */
function errorReasonCode(error: unknown, isTimeout: boolean): string {
  if (isTimeout) return 'call_timeout'
  const raw = error instanceof Error ? error.message : String(error)
  const matched = ERROR_CODE_PREFIX.exec(raw)
  return matched ? matched[1] : 'call_failed'
}

/** 当前启用的客户端 AI 档案（密钥保存在 Windows 凭据管理器，这里永不读取 cloudAi.apiKey）。 */
export async function loadClientAiConfig(): Promise<ClientAiConfig> {
  const [rawProvider, rawApiUrl, rawModel] = await Promise.all([
    getSetting('cloudAi.provider', 'groq') as Promise<string>,
    getSetting('cloudAi.apiUrl', '') as Promise<string>,
    getSetting('cloudAi.model', '') as Promise<string>,
  ])
  const provider = typeof rawProvider === 'string' && rawProvider.trim() ? rawProvider.trim() : 'groq'
  const info = AI_PROVIDER_LIST.find((item) => item.id === provider)
  const storedUrl = typeof rawApiUrl === 'string' ? rawApiUrl.trim() : ''
  const storedModel = typeof rawModel === 'string' ? rawModel.trim() : ''

  // Fixed-URL providers always target their official address (also pinned natively in secrets.rs).
  const apiUrl = info && !info.urlEditable ? info.defaultUrl : storedUrl
  const model = storedModel || info?.defaultModel || ''

  return { provider, apiUrl, apiKey: '', model }
}

/**
 * 同步配置判据（供仍使用内联凭据的旧调用方复用；四大供应商请以 Credential Manager 判据为准）。
 */
export function isClientAiConfigComplete(config: ClientAiConfig): boolean {
  return Boolean(
    config.apiUrl.trim()
    && config.model.trim()
    && (config.apiKey.trim() || config.provider === 'ollama'),
  )
}

/**
 * Resolve whether `config` can actually send a request.
 * For the four providers in AI_PROVIDER_LIST, API keys live in Windows Credential Manager and are
 * checked via hasApiKey(provider) plus address and model.
 */
export async function isClientAiReady(config: ClientAiConfig): Promise<boolean> {
  if (!config.apiUrl.trim() || !config.model.trim()) return false
  if (isCredentialProvider(config.provider)) {
    return hasApiKey(config.provider).catch(() => false)
  }
  return Boolean(config.apiKey.trim() || config.provider === 'ollama')
}

function safeFallbackText(
  asrText: string,
  startOptions?: Readonly<StartOptions>,
  preparedText?: string,
): string {
  // 选区编辑依赖 AI 理解口述命令。AI 没有真正完成时，回填原选区才是安全 no-op；
  // 普通口述回落到本地已完成 always 词表替换的文本（PreparedPolish.text）。
  if (startOptions?.textContext?.selectedText) return startOptions.textContext.selectedText
  return preparedText !== undefined ? preparedText : asrText
}

function toResult(
  policy: AiPolicy,
  evidence: AiEvidence,
  options: ClientAiPolishOptions,
  llmText?: string,
  preparedText?: string,
): ClientAiPolishResult {
  const outcome = resolveAndLogAiOutcome(options.outcomeContext, policy, evidence)
  const applied = outcome.status === 'applied'
  return {
    llmText: applied && llmText ? llmText : safeFallbackText(options.asrText, options.startOptions, preparedText),
    llmMs: outcome.llmMs,
    contextApplied: options.startOptions?.textContext ? applied : undefined,
    aiSource: outcome.source,
    aiStatus: outcome.status,
    aiProvider: outcome.provider,
    aiModel: outcome.model,
    aiReason: outcome.reason,
    aiAttempted: outcome.attempted,
  }
}

/**
 * 使用当前启用的客户端 AI 档案整理一段 ASR 文本。
 *
 * 服务器（自配来源）、云 API、本地三种识别来源共用这一处。返回 null 表示录音代次已经失效。
 * 普通口述（startOptions.polish）始终先做本地 always 词表替换，并在 raw / 未配置 / 超时 /
 * 失败 / 输出异常时回落到 PreparedPolish.text。
 */
export async function polishWithClientAi(
  options: ClientAiPolishOptions,
): Promise<ClientAiPolishResult | null> {
  const { asrText, startOptions, policy, logSource } = options
  const isCurrent = options.isCurrent ?? (() => true)

  if (!asrText.trim()) {
    return toResult(policy, { asrTextEmpty: true }, options)
  }

  const polishOptions = startOptions?.polish
  const prepared = polishOptions ? preparePolish(asrText, polishOptions) : null
  const preparedText = prepared?.text

  // 策略不允许调用，或 raw 风格不需要 AI：不发请求，仍返回本地 always 词表替换后的文本。
  if (!policy.allowCall) {
    return toResult(policy, {}, options, undefined, preparedText)
  }
  if (prepared && !prepared.request) {
    const skippedPolicy: AiPolicy = { ...policy, route: 'none', allowCall: false, reason: 'ai_off' }
    return toResult(skippedPolicy, {}, options, undefined, preparedText)
  }

  const started = Date.now()
  let config = startOptions?.selectionAiConfig ?? await loadClientAiConfig()
  if (!isCurrent()) return null

  const ready = await isClientAiReady(config)
  if (!isCurrent()) return null

  if (!ready) {
    return toResult(policy, {
      configComplete: false,
      provider: config.provider || undefined,
      model: config.model || undefined,
    }, options, undefined, preparedText)
  }

  // 普通口述已经由 preparePolish 完成本地 always 替换；其余旧链路沿用送 AI 前的文本替换。
  const aiInput = prepared?.request
    ? prepared.request.userContent
    : await applyTextReplacementsBeforeAi(asrText)
  if (!isCurrent()) return null

  const defaultTimeoutMs = polishOptions ? POLISH_TIMEOUT_MS : CLIENT_AI_TIMEOUT_MS
  const baseTimeoutMs = startOptions?.aiTimeoutMs && startOptions.aiTimeoutMs > 0
    ? startOptions.aiTimeoutMs
    : defaultTimeoutMs
  const inputChars = aiInput.length + (startOptions?.textContext?.selectedText?.length ?? 0)
  const timeoutFixed = Boolean(startOptions?.aiTimeoutFixed || polishOptions)
  const selection = startOptions?.textContext?.selectedText
  const eligible = !startOptions?.translateTarget && (prepared?.request ||
    (selection && startOptions?.systemPrompt === VOICE_EDIT_PROMPT))
  const cap = eligible ? await quotaCap(config.provider, config.model).catch(() => 0) : 0
  if (!isCurrent()) return null
  // With the backup on, both attempts share this one limit. Voice edits keep their usual, longer one.
  const timeoutMs = timeoutFixed
    ? baseTimeoutMs
    : computeAiPolishTimeoutMs(baseTimeoutMs, inputChars)

  const initialSystemPrompt = prepared?.request
    ? prepared.request.systemPrompt
    : (startOptions?.systemPrompt || null)

  addRuntimeEvent('info', AI_LOG_SOURCE, AI_EVENT_REQUEST, {
    logSource,
    route: policy.route,
    provider: config.provider,
    model: config.model,
    // 只记长度、风格与场景分类，绝不记原文、提示词、词表、密钥或地址
    asrChars: asrText.length,
    inputChars,
    promptChars: initialSystemPrompt?.length ?? 0,
    timeoutMs,
    replacedBeforeAi: aiInput !== asrText,
    ...(polishOptions && { style: polishOptions.style, context: polishOptions.context }),
  })

  const managedProvider = isCredentialProvider(config.provider)
  const wireApiKey = managedProvider ? '' : config.apiKey

  const callOnce = async (systemPrompt: string | null): Promise<AiResult> => {
    if (cap) {
      return quotaPolish({
        text: aiInput, prompt: systemPrompt, selected: polishOptions ? undefined : selection,
        cap, until: started + timeoutMs, current: isCurrent,
        onAttempt: (provider, model) => { config = { ...config, provider, model } },
      })
    }
    let timeoutId: ReturnType<typeof setTimeout> | undefined
    let settled = false
    const request = invoke<AiResult>('cloud_polish', {
      request: {
        text: aiInput,
        ai_config: {
          provider: config.provider,
          api_url: config.apiUrl,
          api_key: wireApiKey,
          model: config.model,
        },
        system_prompt: systemPrompt,
        text_context: polishOptions ? null : (startOptions?.textContext || null),
      },
    })
    // Swallow late rejections after timeout so a late reply never causes an unhandled rejection.
    void request.catch(() => { })

    try {
      return await Promise.race([
        request.then((res) => {
          settled = true
          return res
        }),
        new Promise<never>((_, reject) => {
          timeoutId = setTimeout(
            () => {
              if (!settled) reject(new Error(`Custom AI timed out after ${timeoutMs}ms`))
            },
            timeoutMs,
          )
        }),
      ])
    } finally {
      if (timeoutId !== undefined) clearTimeout(timeoutId)
    }
  }

  try {
    let result = await callOnce(initialSystemPrompt)
    if (!isCurrent()) return null
    let llmMs = result.elapsed_ms

    if (polishOptions) {
      const tidied = tidyPolishOutput(result.text || '', preparedText ?? aiInput)
      const cleaned = polishOptions.context === 'coding' ? joinAddedLines(tidied, preparedText ?? aiInput) : tidied
      if (!cleaned) {
        return toResult(policy, {
          llmMs,
          provider: config.provider,
          model: config.model,
          clientOutputEmpty: true,
        }, options, undefined, preparedText)
      }
      const verdict = checkPolishPlausibility(preparedText ?? aiInput, cleaned, polishOptions.vocabulary)
      if (!verdict.ok) {
        addRuntimeEvent('warn', logSource, 'Polish output rejected; using locally corrected text', {
          reason: verdict.reason,
          inputChars: (preparedText ?? aiInput).length,
          outputChars: cleaned.length,
          provider: config.provider,
          model: config.model,
        })
        return toResult(policy, {
          llmMs,
          provider: config.provider,
          model: config.model,
          clientFailure: 'error',
        }, options, undefined, preparedText)
      }
      return toResult(policy, {
        llmMs,
        provider: config.provider,
        model: config.model,
      }, options, cleaned, preparedText)
    }

    // 语音翻译：模型偶尔把原文清理一遍原样交回，或者用原文的语言作答。
    const target = startOptions?.translateTarget
    if (target && result.text) {
      const source = [asrText, startOptions?.textContext?.selectedText].filter(Boolean).join('\n')
      if (looksUntranslated(source, result.text, target)) {
        addRuntimeEvent('warn', logSource, 'Translation looked untranslated; retrying once with a stricter prompt', {
          target,
          outputChars: result.text.length,
          provider: config.provider,
          model: config.model,
        })
        try {
          const retry = await callOnce(withStrictTranslation(initialSystemPrompt ?? '', target))
          if (!isCurrent()) return null
          llmMs += retry.elapsed_ms
          const stillUntranslated = !retry.text || looksUntranslated(source, retry.text, target)
          addRuntimeEvent('info', logSource, 'Translation retry finished', { target, stillUntranslated })
          if (!stillUntranslated) result = retry
        } catch (retryError) {
          if (!isCurrent()) return null
          addRuntimeEvent('warn', logSource, 'Translation retry failed; keeping the first result', {
            reason: errorReasonCode(retryError, false),
            target,
          })
        }
      }
    }

    const evidence: AiEvidence = {
      llmMs,
      provider: config.provider,
      model: config.model,
      ...(result.text ? {} : { clientOutputEmpty: true }),
    }
    return toResult(policy, evidence, options, result.text, preparedText)
  } catch (error) {
    if (!isCurrent()) return null
    const message = error instanceof Error ? error.message : String(error)
    const isTimeout = message.includes('timed out')
    addRuntimeEvent('warn', logSource, 'Custom AI cleanup failed; using fallback text', {
      reason: errorReasonCode(error, isTimeout),
      provider: config.provider,
      model: config.model,
    })
    return toResult(policy, {
      clientFailure: isTimeout ? 'timeout' : 'error',
      provider: config.provider,
      model: config.model,
    }, options, undefined, preparedText)
  }
}
