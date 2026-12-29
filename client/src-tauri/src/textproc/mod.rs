//! Text rules shared by dictation and voice edit: pure functions, no I/O, no async, no logging.
//! Ported from the TypeScript originals and held to them by golden vectors.
//! See docs/WAVE4_ARCHITECTURE.md. Signatures are fixed; changes go through the supervisor.
#![allow(dead_code)] // Wave 4 modules land separately; remove when connected.

mod chinese_script;
mod context;
mod context_aware;
mod guard;
mod js;
mod post_process;
mod prompts;
mod vocabulary;
#[cfg(test)]
mod tests;

use crate::context::{AppContext, TextContext};
use serde_json::Value;

// ── Vocabulary and polish (src/services/polish) ──

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolishStyle {
    Raw,
    Light,
    Smart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritingContext {
    Neutral,
    Chat,
    Email,
    Coding,
    Notes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocabularyMatch {
    Always,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VocabularyEntry {
    pub id: String,
    pub term: String,
    pub aliases: Vec<String>,
    pub matching: VocabularyMatch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolishRequest {
    pub system_prompt: String,
    pub user_content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedPolish {
    /// After local "always" corrections. Also what is inserted when AI is off or fails.
    pub text: String,
    /// `None` = no AI call (raw style or empty text).
    pub request: Option<PolishRequest>,
}

/// `parseVocabulary`: accepts whatever is stored and drops what is invalid.
pub fn parse_vocabulary(stored: &Value) -> Vec<VocabularyEntry> {
    vocabulary::parse_vocabulary(stored)
}

/// `detectWritingContext`
pub fn detect_writing_context(app: &AppContext) -> WritingContext {
    context::detect_writing_context(app)
}

/// `preparePolish`
pub fn prepare_polish(
    text: &str,
    style: PolishStyle,
    context: WritingContext,
    vocabulary: &[VocabularyEntry],
) -> PreparedPolish {
    let sanitized = vocabulary::sanitize_vocabulary_entries(vocabulary);
    let corrected = vocabulary::apply_always_vocabulary(text, &sanitized);

    if style == PolishStyle::Raw || js::js_trim(&corrected).is_empty() {
        return PreparedPolish {
            text: corrected,
            request: None,
        };
    }

    let matched = vocabulary::find_matched_context_vocabulary(&corrected, &sanitized);
    let system_prompt = prompts::build_polish_system_prompt(style, context, &matched);
    PreparedPolish {
        text: corrected.clone(),
        request: Some(PolishRequest {
            system_prompt,
            user_content: corrected,
        }),
    }
}

/// `tidyPolishOutput`, then `joinAddedLines` for the coding context (as clientAiPolish.ts does).
pub fn clean_polish_output(output: &str, input: &str, context: WritingContext) -> String {
    guard::clean_polish_output(output, input, context)
}

/// `checkPolishPlausibility`. The error is the reason code, for example "too_long".
pub fn check_polish(
    input: &str,
    output: &str,
    vocabulary: &[VocabularyEntry],
) -> Result<(), &'static str> {
    guard::check_polish_plausibility(input, output, vocabulary)
}

/// `VOICE_EDIT_PROMPT`
pub fn voice_edit_prompt() -> &'static str {
    prompts::VOICE_EDIT_PROMPT
}

// ── Final text (textPostProcess.ts, textReplacement.ts, textSegmenter.ts, chineseScript.ts) ──

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChineseScript {
    Simplified,
    Traditional,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplacementRule {
    pub from: String,
    pub to: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextOptions {
    pub auto_segment: bool,
    pub normalize_numbers: bool,
    pub strip_trailing_punctuation: bool,
    pub punctuation_to_space: bool,
    pub script: ChineseScript,
    pub replacements: Vec<ReplacementRule>,
}

impl TextOptions {
    /// From the stored `textPostProcess`, `chineseScript` and `textReplacements` values (`Null`
    /// when unset), with the same defaults and leniency as the TypeScript readers.
    pub fn from_stored(post_process: &Value, script: &Value, replacements: &Value) -> Self {
        post_process::text_options_from_stored(post_process, script, replacements)
    }
}

/// `applyTextTransforms`. `raw_asr`: the text was not formatted by AI.
pub fn apply_text_transforms(text: &str, options: &TextOptions, raw_asr: bool) -> String {
    post_process::apply_text_transforms(text, options, raw_asr)
}

/// `applyReplacementsBeforeAi`
pub fn replace_before_ai(text: &str, rules: &[ReplacementRule]) -> String {
    post_process::replace_before_ai(text, rules)
}

// ── Selections (contextAware.ts) ──

/// The part of a captured selection that may be used. `has_objects`: pictures or tables were
/// inside it, so it must not be replaced.
#[derive(Debug, Clone)]
pub struct UsableContext {
    pub context: TextContext,
    pub has_objects: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextOutput {
    pub base_text: String,
    pub raw_asr: bool,
    /// False = the selection must stay as it is.
    pub selected_edit_applied: bool,
}

/// `selectionIsUnreadable`
pub fn selection_is_unreadable(context: &TextContext) -> bool {
    context_aware::selection_is_unreadable(context)
}

/// `usableTextContext`
pub fn usable_text_context(context: &TextContext) -> Option<UsableContext> {
    context_aware::usable_text_context(context)
}

/// `resolveContextAwareOutput`. `ai_applied`: the AI call succeeded.
pub fn resolve_context_output(
    asr_text: &str,
    llm_text: &str,
    ai_applied: bool,
    context: Option<&TextContext>,
) -> ContextOutput {
    context_aware::resolve_context_output(asr_text, llm_text, ai_applied, context)
}

/// `keepSelectionEdges`
pub fn keep_selection_edges(text: &str, selected_text: &str) -> String {
    context_aware::keep_selection_edges(text, selected_text)
}
