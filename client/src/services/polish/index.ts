import type { PolishOptions, PreparedPolish } from './contract'
import { buildPolishSystemPrompt } from './prompts'
import { applyAlwaysVocabulary, findMatchedContextVocabulary, parseVocabulary } from './vocabulary'

// Signatures are fixed by the contract.
export * from './contract'
export { AI_PROVIDER_LIST } from './providers'
export { detectWritingContext } from './context'
export { parseVocabulary } from './vocabulary'
export { checkPolishPlausibility, joinAddedLines, tidyPolishOutput, type PolishPlausibility, type PolishRejectReason } from './guard'
export { SMART_POLISH_PROMPT } from './prompts'

export function preparePolish(text: string, options: PolishOptions): PreparedPolish {
  const vocabulary = parseVocabulary(options?.vocabulary)
  const corrected = applyAlwaysVocabulary(text, vocabulary)

  if (options.style === 'raw' || !corrected.trim()) {
    return { text: corrected, request: null }
  }

  const matchedContextVocab = findMatchedContextVocabulary(corrected, vocabulary)
  const systemPrompt = buildPolishSystemPrompt(options.style, options.context, matchedContextVocab)

  return {
    text: corrected,
    request: {
      systemPrompt,
      userContent: corrected,
    },
  }
}
