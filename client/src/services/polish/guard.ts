import type { VocabularyEntry } from './contract'

export type PolishRejectReason =
  | 'empty'
  | 'too_long'
  | 'too_short'
  | 'assistant_reply'
  | 'code_fence'
  | 'unrelated_answer'

export type PolishPlausibility = { ok: true } | { ok: false; reason: PolishRejectReason }

// Assistant preambles / refusals that a dictation editor should never emit unless the speaker said them.
// i18n-allow-start: conservative guard matching assistant meta-replies in English and Chinese
const ASSISTANT_REPLY_PATTERNS: readonly RegExp[] = [
  /^(?:as an ai\b|i(?:'m| am) an ai\b|i(?:'m| am) a language model\b)/i,
  /^(?:i(?:'m| am) sorry,?\s+i\s+(?:cannot|can't|am unable)|i apologize,?\s+but\s+i\s+(?:cannot|can't)|i\s+(?:cannot|can't)\s+(?:fulfill|comply|assist|help with|answer|perform|execute)\b)/i,
  /^(?:(?:sure|certainly|of course)[,!.]?\s+)?here(?:'s| is)\s+(?:the|your)\s+(?:polished|cleaned|revised|edited|updated|corrected|final|python|javascript|code|script|answer|response|summary|version|text)\b/i,
  /^(?:sure|certainly|of course)[!.]\s+i(?:'d| would)\s+be\s+happy\s+to\b/i,
  /^(?:polished|cleaned|revised|edited|corrected)\s+(?:text|version)\s*:/i,
  /^(?:作为\s*ai|作为一个\s*ai|作为人工智能|作为语言模型)/i,
  /^(?:抱歉|对不起|很抱歉)[，,]?\s*我(?:无法|不能|没办法)/,
  /^(?:好的[，,]?\s*)?(?:以下是|下面是)(?:整理|修改|润色|校对|修正)(?:后|完成)?的(?:文本|内容|结果)?[:：]?/,
  /^(?:整理|修改|润色|校对)后的(?:文本|内容|结果)\s*[:：]/,
]
// i18n-allow-end

const XML_ENTITIES: ReadonlyArray<readonly [string, string]> = [
  ['&lt;', '<'],
  ['&gt;', '>'],
  ['&quot;', '"'],
  ['&apos;', "'"],
  ['&#39;', "'"],
  ['&amp;', '&'],
]

/** Strip stray <asr_text> tags and unescape XML entities introduced by the transport wrapper. */
export function tidyPolishOutput(output: string, input: string): string {
  let text = output.trim()
  if (!text) return ''

  if (!/<\/?asr_text\b/i.test(input)) {
    text = text.replace(/^<asr_text>\s*([\s\S]*?)\s*<\/asr_text>$/i, '$1').trim()
  }
  for (const [entity, char] of XML_ENTITIES) {
    if (!input.includes(entity)) {
      text = text.split(entity).join(char)
    }
  }
  return text.trim()
}

/**
 * Terminals are in the coding category, and a pasted line break there can run a command.
 * Joins lines the model added; text that already had line breaks is left as it is.
 */
export function joinAddedLines(output: string, input: string): string {
  if (/[\r\n]/.test(input)) return output
  // i18n-allow-start: no space between Chinese characters or after full-width punctuation
  return output
    .replace(/([\u3000-\u303f\u3400-\u9fff\uff00-\uffef])[ \t]*(?:\r?\n[ \t]*)+(?=[\u3000-\u303f\u3400-\u9fff\uff00-\uffef])/g, '$1')
    .replace(/[ \t]*(?:\r?\n[ \t]*)+/g, ' ')
  // i18n-allow-end
}

function compactLength(text: string): number {
  return [...text.trim()].length
}

function extractTokens(text: string): { words: Set<string>; cjk: Set<string>; digits: Set<string> } {
  const words = new Set<string>()
  const cjk = new Set<string>()
  const digits = new Set<string>()

  const wordMatches = text.toLowerCase().match(/[a-z]{2,}/g)
  if (wordMatches) {
    for (const w of wordMatches) words.add(w)
  }
  const digitMatches = text.match(/\d+/g)
  if (digitMatches) {
    for (const d of digitMatches) digits.add(d)
  }
  const cjkMatches = text.match(/[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/g)
  if (cjkMatches) {
    for (const ch of cjkMatches) cjk.add(ch)
  }
  return { words, cjk, digits }
}

function hasTokenOverlap(
  input: string,
  output: string,
  vocabulary?: readonly VocabularyEntry[],
): boolean {
  const inTokens = extractTokens(input)
  const outTokens = extractTokens(output)

  // Allow any matched context-vocabulary term to count as legitimate overlap.
  if (vocabulary) {
    for (const entry of vocabulary) {
      if (entry.match !== 'context') continue
      const termTokens = extractTokens(entry.term)
      for (const w of termTokens.words) inTokens.words.add(w)
      for (const c of termTokens.cjk) inTokens.cjk.add(c)
      for (const d of termTokens.digits) inTokens.digits.add(d)
    }
  }

  for (const c of outTokens.cjk) {
    if (inTokens.cjk.has(c)) return true
  }
  for (const d of outTokens.digits) {
    if (inTokens.digits.has(d)) return true
  }
  for (const w of outTokens.words) {
    if (inTokens.words.has(w)) return true
    // Allow simple morphological edits (e.g. run -> running, fix -> fixed)
    if (w.length >= 4) {
      const stem = w.slice(0, 4)
      for (const iw of inTokens.words) {
        if (iw.startsWith(stem) || (iw.length >= 4 && w.startsWith(iw.slice(0, 4)))) return true
      }
    }
  }
  return false
}

/**
 * Conservative guard that rejects clearly implausible dictation-polish outputs (empty results,
 * assistant replies/refusals, unprompted code blocks, wildly expanded/truncated text, or answers
 * completely unrelated to the input) while allowing genuine filler removal and self-correction.
 */
export function checkPolishPlausibility(
  input: string,
  output: string,
  vocabulary?: readonly VocabularyEntry[],
): PolishPlausibility {
  const trimmedIn = input.trim()
  const trimmedOut = output.trim()
  if (!trimmedOut) return { ok: false, reason: 'empty' }
  if (!trimmedIn) return { ok: false, reason: 'empty' }

  // 1. Unprompted fenced code block (typical when a model executes a coding request instead of editing it).
  if (!trimmedIn.includes('```') && trimmedOut.includes('```')) {
    return { ok: false, reason: 'code_fence' }
  }

  // 2. Assistant persona / refusal / meta-preamble not already present in the speaker's input.
  for (const pattern of ASSISTANT_REPLY_PATTERNS) {
    if (pattern.test(trimmedOut) && !pattern.test(trimmedIn)) {
      return { ok: false, reason: 'assistant_reply' }
    }
  }

  const inLen = compactLength(trimmedIn)
  const outLen = compactLength(trimmedOut)

  // 3. Wildly longer: catches answers, explanations, and hallucinated additions while leaving ample
  // headroom for punctuation and light rephrasing on short utterances ("ok" -> "Okay.").
  const maxAllowed = Math.max(Math.ceil(inLen * 2.0), inLen + 25)
  if (outLen > maxAllowed) {
    return { ok: false, reason: 'too_long' }
  }

  // 4. Wildly shorter: only enforced once the input is long enough that legitimate filler/self-correction
  // removal cannot legitimately drop 65-75% of the characters.
  if (inLen >= 80 && outLen < Math.floor(inLen * 0.35)) {
    return { ok: false, reason: 'too_short' }
  }
  if (inLen >= 40 && outLen < Math.floor(inLen * 0.25)) {
    return { ok: false, reason: 'too_short' }
  }

  // 5. Completely unrelated answer to a multi-word / multi-character input (e.g.
  // "What is the capital of France" -> "Paris.", "法国首都是哪里" -> "巴黎。").
  const inTokens = extractTokens(trimmedIn)
  const outTokens = extractTokens(trimmedOut)
  const nontrivialInput = inTokens.words.size >= 3 || inTokens.cjk.size >= 5
  const hasOutputContent = outTokens.words.size > 0 || outTokens.cjk.size > 0 || outTokens.digits.size > 0
  if (nontrivialInput && hasOutputContent && !hasTokenOverlap(trimmedIn, trimmedOut, vocabulary)) {
    return { ok: false, reason: 'unrelated_answer' }
  }

  return { ok: true }
}
