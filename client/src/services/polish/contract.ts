/**
 * Shared contract between the settings window, the recorder and the AI layer.
 * Owned by the lead: do not edit without agreeing the change first.
 */

/** raw = no AI call; light = punctuation, fillers, repeats; smart = natural polish (default). */
export type PolishStyle = 'raw' | 'light' | 'smart'

/** Detected on this PC. This category is the only thing about the target app that is ever sent. */
export type WritingContext = 'neutral' | 'chat' | 'email' | 'coding' | 'notes'

/** One personal vocabulary entry. Stored locally under VOCABULARY_KEY. */
export interface VocabularyEntry {
  id: string
  /** Correct spelling, for example "Claude". */
  term: string
  /** What recognition tends to write instead, for example ["Cloud", "克劳德"]. */
  aliases: string[]
  /**
   * always: every alias is replaced on this PC, in all styles including raw.
   * context: the alias is also a real word ("cloud"), so only the AI may decide, from the sentence.
   */
  match: 'always' | 'context'
}

export type AiProviderId = 'groq' | 'openai' | 'openrouter' | 'openai_compat'

export interface AiProviderInfo {
  id: AiProviderId
  label: string
  defaultUrl: string
  defaultModel: string
  /** Page where the user creates a key; '' for custom. */
  keyUrl: string
  /** Only the custom provider has an editable address. */
  urlEditable: boolean
}

/** Frozen at recording start, so changing a setting cannot affect a dictation in flight. */
export interface PolishOptions {
  style: PolishStyle
  context: WritingContext
  vocabulary: VocabularyEntry[]
}

/** Result of preparing recognised text for one AI request. */
export interface PreparedPolish {
  /** Text after local "always" corrections. This is also what gets inserted when AI is off or fails. */
  text: string
  /** null = no AI call needed (raw style or empty text). */
  request: { systemPrompt: string; userContent: string } | null
}

export const POLISH_STYLE_KEY = 'polishStyle'
export const VOCABULARY_KEY = 'vocabulary'
export const DEFAULT_POLISH_STYLE: PolishStyle = 'smart'
/** Hard limit for the one AI request. After it the locally corrected transcript is inserted. */
export const POLISH_TIMEOUT_MS = 2_000
