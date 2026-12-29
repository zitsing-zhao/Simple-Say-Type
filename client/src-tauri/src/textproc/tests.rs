//! Golden vector tests comparing every public `textproc` function against the TypeScript originals.

use super::*;
use crate::context::{AppContext, TextContext};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoldenFile {
    #[serde(rename = "voice_edit_prompt")]
    voice_edit_prompt: String,
    #[serde(rename = "parse_vocabulary")]
    parse_vocabulary: Vec<ParseVocabCase>,
    #[serde(rename = "detect_writing_context")]
    detect_writing_context: Vec<DetectContextCase>,
    #[serde(rename = "prepare_polish")]
    prepare_polish: Vec<PreparePolishCase>,
    #[serde(rename = "clean_polish_output")]
    clean_polish_output: Vec<CleanPolishCase>,
    #[serde(rename = "check_polish")]
    check_polish: Vec<CheckPolishCase>,
    #[serde(rename = "text_options_from_stored")]
    text_options_from_stored: Vec<FromStoredCase>,
    #[serde(rename = "apply_text_transforms")]
    apply_text_transforms: Vec<ApplyTransformsCase>,
    #[serde(rename = "replace_before_ai")]
    replace_before_ai: Vec<ReplaceBeforeAiCase>,
    #[serde(rename = "selection_is_unreadable")]
    selection_is_unreadable: Vec<SelectionUnreadableCase>,
    #[serde(rename = "usable_text_context")]
    usable_text_context: Vec<UsableContextCase>,
    #[serde(rename = "resolve_context_output")]
    resolve_context_output: Vec<ResolveContextCase>,
    #[serde(rename = "keep_selection_edges")]
    keep_selection_edges: Vec<KeepEdgesCase>,
}

#[derive(Deserialize)]
struct ParseVocabCase {
    input: Value,
    expected: Vec<JsonVocabEntry>,
}

#[derive(Deserialize)]
struct JsonVocabEntry {
    id: String,
    term: String,
    aliases: Vec<String>,
    #[serde(rename = "match")]
    matching: String,
}

impl From<JsonVocabEntry> for VocabularyEntry {
    fn from(v: JsonVocabEntry) -> Self {
        Self {
            id: v.id,
            term: v.term,
            aliases: v.aliases,
            matching: match v.matching.as_str() {
                "always" => VocabularyMatch::Always,
                "context" => VocabularyMatch::Context,
                other => panic!("unknown match kind: {other}"),
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonAppContext {
    process_name: String,
    window_title: String,
    window_class: String,
    focus_class: String,
    control_type: String,
    automation_id: String,
    bundle_id: String,
    is_password: bool,
}

impl From<JsonAppContext> for AppContext {
    fn from(v: JsonAppContext) -> Self {
        Self {
            process_name: v.process_name,
            window_title: v.window_title,
            window_class: v.window_class,
            focus_class: v.focus_class,
            control_type: v.control_type,
            automation_id: v.automation_id,
            bundle_id: v.bundle_id,
            is_password: v.is_password,
            ..Default::default()
        }
    }
}

#[derive(Deserialize)]
struct DetectContextCase {
    app: JsonAppContext,
    expected: String,
}

fn parse_style(s: &str) -> PolishStyle {
    match s {
        "raw" => PolishStyle::Raw,
        "light" => PolishStyle::Light,
        "smart" => PolishStyle::Smart,
        other => panic!("unknown style: {other}"),
    }
}

fn parse_writing_context(s: &str) -> WritingContext {
    match s {
        "neutral" => WritingContext::Neutral,
        "chat" => WritingContext::Chat,
        "email" => WritingContext::Email,
        "coding" => WritingContext::Coding,
        "notes" => WritingContext::Notes,
        other => panic!("unknown context: {other}"),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonPolishRequest {
    system_prompt: String,
    user_content: String,
}

#[derive(Deserialize)]
struct JsonPreparedPolish {
    text: String,
    request: Option<JsonPolishRequest>,
}

#[derive(Deserialize)]
struct PreparePolishCase {
    text: String,
    style: String,
    context: String,
    vocabulary: Vec<JsonVocabEntry>,
    expected: JsonPreparedPolish,
}

#[derive(Deserialize)]
struct CleanPolishCase {
    output: String,
    input: String,
    context: String,
    expected: String,
}

#[derive(Deserialize)]
struct CheckPolishCase {
    input: String,
    output: String,
    vocabulary: Vec<JsonVocabEntry>,
    expected: Option<String>,
}

#[derive(Deserialize)]
struct JsonReplacementRule {
    from: String,
    to: String,
    enabled: bool,
}

impl From<JsonReplacementRule> for ReplacementRule {
    fn from(r: JsonReplacementRule) -> Self {
        Self {
            from: r.from,
            to: r.to,
            enabled: r.enabled,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonTextOptions {
    auto_segment: bool,
    normalize_numbers: bool,
    strip_trailing_punctuation: bool,
    punctuation_to_space: bool,
    script: String,
    replacements: Vec<JsonReplacementRule>,
}

impl From<JsonTextOptions> for TextOptions {
    fn from(o: JsonTextOptions) -> Self {
        Self {
            auto_segment: o.auto_segment,
            normalize_numbers: o.normalize_numbers,
            strip_trailing_punctuation: o.strip_trailing_punctuation,
            punctuation_to_space: o.punctuation_to_space,
            script: match o.script.as_str() {
                "simplified" => ChineseScript::Simplified,
                "traditional" => ChineseScript::Traditional,
                other => panic!("unknown script: {other}"),
            },
            replacements: o.replacements.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FromStoredCase {
    post_process: Value,
    script: Value,
    replacements: Value,
    expected: JsonTextOptions,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyTransformsCase {
    text: String,
    options: JsonTextOptions,
    raw_asr: bool,
    expected: String,
}

#[derive(Deserialize)]
struct ReplaceBeforeAiCase {
    text: String,
    rules: Vec<JsonReplacementRule>,
    expected: String,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct JsonTextContext {
    source: String,
    text_before: String,
    selected_text: String,
    text_after: String,
    selection_truncated: bool,
}

impl From<JsonTextContext> for TextContext {
    fn from(c: JsonTextContext) -> Self {
        Self {
            source: c.source,
            text_before: c.text_before,
            selected_text: c.selected_text,
            text_after: c.text_after,
            selection_truncated: c.selection_truncated,
        }
    }
}

#[derive(Deserialize)]
struct SelectionUnreadableCase {
    context: JsonTextContext,
    expected: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonUsableContext {
    context: JsonTextContext,
    has_objects: bool,
}

#[derive(Deserialize)]
struct UsableContextCase {
    context: JsonTextContext,
    expected: Option<JsonUsableContext>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonContextOutput {
    base_text: String,
    raw_asr: bool,
    selected_edit_applied: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResolveContextCase {
    asr_text: String,
    llm_text: String,
    ai_applied: bool,
    context: Option<JsonTextContext>,
    expected: JsonContextOutput,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KeepEdgesCase {
    text: String,
    selected_text: String,
    expected: String,
}

fn load_golden() -> GoldenFile {
    let raw = include_str!("testdata/golden.json");
    serde_json::from_str(raw).expect("valid golden.json")
}

#[test]
fn golden_voice_edit_prompt_byte_identical() {
    let g = load_golden();
    assert_eq!(voice_edit_prompt(), g.voice_edit_prompt);
}

#[test]
fn golden_parse_vocabulary() {
    let g = load_golden();
    for (i, c) in g.parse_vocabulary.into_iter().enumerate() {
        let got = parse_vocabulary(&c.input);
        let exp: Vec<VocabularyEntry> = c.expected.into_iter().map(Into::into).collect();
        assert_eq!(got, exp, "parse_vocabulary case #{i}");
    }
}

#[test]
fn golden_detect_writing_context() {
    let g = load_golden();
    for (i, c) in g.detect_writing_context.into_iter().enumerate() {
        let app: AppContext = c.app.into();
        let got = detect_writing_context(&app);
        let exp = parse_writing_context(&c.expected);
        assert_eq!(got, exp, "detect_writing_context case #{i}: {app:?}");
    }
}

#[test]
fn golden_prepare_polish() {
    let g = load_golden();
    for (i, c) in g.prepare_polish.into_iter().enumerate() {
        let vocab: Vec<VocabularyEntry> = c.vocabulary.into_iter().map(Into::into).collect();
        let got = prepare_polish(
            &c.text,
            parse_style(&c.style),
            parse_writing_context(&c.context),
            &vocab,
        );
        let exp = PreparedPolish {
            text: c.expected.text,
            request: c.expected.request.map(|r| PolishRequest {
                system_prompt: r.system_prompt,
                user_content: r.user_content,
            }),
        };
        assert_eq!(got, exp, "prepare_polish case #{i}: text={:?}", c.text);
    }
}

#[test]
fn golden_clean_polish_output() {
    let g = load_golden();
    for (i, c) in g.clean_polish_output.into_iter().enumerate() {
        let got = clean_polish_output(&c.output, &c.input, parse_writing_context(&c.context));
        assert_eq!(
            got, c.expected,
            "clean_polish_output case #{i}: out={:?} in={:?}",
            c.output, c.input
        );
    }
}

#[test]
fn golden_check_polish() {
    let g = load_golden();
    for (i, c) in g.check_polish.into_iter().enumerate() {
        let vocab: Vec<VocabularyEntry> = c.vocabulary.into_iter().map(Into::into).collect();
        let got = check_polish(&c.input, &c.output, &vocab).err();
        let exp = c.expected.as_deref();
        assert_eq!(
            got, exp,
            "check_polish case #{i}: in={:?} out={:?}",
            c.input, c.output
        );
    }
}

#[test]
fn golden_text_options_from_stored() {
    let g = load_golden();
    for (i, c) in g.text_options_from_stored.into_iter().enumerate() {
        let got = TextOptions::from_stored(&c.post_process, &c.script, &c.replacements);
        let exp: TextOptions = c.expected.into();
        assert_eq!(got, exp, "text_options_from_stored case #{i}");
    }
}

#[test]
fn golden_apply_text_transforms() {
    let g = load_golden();
    for (i, c) in g.apply_text_transforms.into_iter().enumerate() {
        let opts: TextOptions = c.options.into();
        let got = apply_text_transforms(&c.text, &opts, c.raw_asr);
        assert_eq!(
            got, c.expected,
            "apply_text_transforms case #{i}: text={:?} opts={opts:?} raw_asr={}",
            c.text, c.raw_asr
        );
    }
}

#[test]
fn golden_replace_before_ai() {
    let g = load_golden();
    for (i, c) in g.replace_before_ai.into_iter().enumerate() {
        let rules: Vec<ReplacementRule> = c.rules.into_iter().map(Into::into).collect();
        let got = replace_before_ai(&c.text, &rules);
        assert_eq!(got, c.expected, "replace_before_ai case #{i}");
    }
}

#[test]
fn golden_selection_and_context_aware() {
    let g = load_golden();
    for (i, c) in g.selection_is_unreadable.into_iter().enumerate() {
        let ctx: TextContext = c.context.into();
        assert_eq!(
            selection_is_unreadable(&ctx),
            c.expected,
            "selection_is_unreadable case #{i}"
        );
    }

    for (i, c) in g.usable_text_context.into_iter().enumerate() {
        let ctx: TextContext = c.context.into();
        let got = usable_text_context(&ctx);
        match (got, c.expected) {
            (None, None) => {}
            (Some(g_u), Some(e_u)) => {
                assert_eq!(g_u.has_objects, e_u.has_objects, "usable_text_context has_objects #{i}");
                assert_eq!(g_u.context.source, e_u.context.source, "usable_text_context source #{i}");
                assert_eq!(g_u.context.text_before, e_u.context.text_before, "usable_text_context text_before #{i}");
                assert_eq!(g_u.context.selected_text, e_u.context.selected_text, "usable_text_context selected_text #{i}");
                assert_eq!(g_u.context.text_after, e_u.context.text_after, "usable_text_context text_after #{i}");
                assert_eq!(g_u.context.selection_truncated, e_u.context.selection_truncated, "usable_text_context truncated #{i}");
            }
            (g_u, e_u) => panic!("usable_text_context mismatch #{i}: got={:?} expected_some={}", g_u, e_u.is_some()),
        }
    }

    for (i, c) in g.resolve_context_output.into_iter().enumerate() {
        let ctx: Option<TextContext> = c.context.map(Into::into);
        let got = resolve_context_output(&c.asr_text, &c.llm_text, c.ai_applied, ctx.as_ref());
        let exp = ContextOutput {
            base_text: c.expected.base_text,
            raw_asr: c.expected.raw_asr,
            selected_edit_applied: c.expected.selected_edit_applied,
        };
        assert_eq!(got, exp, "resolve_context_output case #{i}");
    }

    for (i, c) in g.keep_selection_edges.into_iter().enumerate() {
        let got = keep_selection_edges(&c.text, &c.selected_text);
        assert_eq!(got, c.expected, "keep_selection_edges case #{i}");
    }
}

#[test]
fn opencc_lazy_loading_and_memory_stats() {
    let (norm_before, tw2s_before, s2tw_before) = chinese_script::dict_memory_stats();
    let _ = chinese_script::convert_chinese_script("臺灣軟體", ChineseScript::Simplified);
    let (norm_after_tw2s, tw2s_after, s2tw_after_tw2s) = chinese_script::dict_memory_stats();
    assert!(norm_after_tw2s > 0);
    assert!(tw2s_after > 0);
    let _ = chinese_script::convert_chinese_script("台湾软件", ChineseScript::Traditional);
    let (norm_final, tw2s_final, s2tw_final) = chinese_script::dict_memory_stats();
    assert!(s2tw_final > 0);
    eprintln!(
        "opencc_memory: before=({norm_before}, {tw2s_before}, {s2tw_before}) after_tw2s=({norm_after_tw2s}, {tw2s_after}, {s2tw_after_tw2s}) final=(norm={norm_final} B, tw2s={tw2s_final} B, s2tw={s2tw_final} B)"
    );
}

#[derive(Deserialize)]
struct FuzzFile {
    #[serde(default)]
    apply_text_transforms: Vec<ApplyTransformsCase>,
    #[serde(default)]
    prepare_polish: Vec<PreparePolishCase>,
    #[serde(default)]
    clean_polish_output: Vec<CleanPolishCase>,
    #[serde(default)]
    check_polish: Vec<CheckPolishCase>,
    #[serde(default)]
    detect_writing_context: Vec<DetectContextCase>,
    #[serde(default)]
    usable_text_context: Vec<UsableContextCase>,
    #[serde(default)]
    resolve_context_output: Vec<ResolveContextCase>,
    #[serde(default)]
    keep_selection_edges: Vec<KeepEdgesCase>,
    #[serde(default)]
    parse_vocabulary: Vec<ParseVocabCase>,
    #[serde(default)]
    replace_before_ai: Vec<ReplaceBeforeAiCase>,
}

#[test]
fn fuzz_corpus_when_provided() {
    let Ok(path) = std::env::var("TEXTPROC_FUZZ_PATH") else {
        return;
    };
    let raw = std::fs::read_to_string(&path).expect("read fuzz json");
    let f: FuzzFile = serde_json::from_str(&raw).expect("parse fuzz json");
    let mut diffs = 0usize;
    let mut total = 0usize;

    for (i, c) in f.apply_text_transforms.into_iter().enumerate() {
        total += 1;
        let opts: TextOptions = c.options.into();
        let got = apply_text_transforms(&c.text, &opts, c.raw_asr);
        if got != c.expected {
            if diffs < 10 {
                eprintln!(
                    "DIFF apply_text_transforms #{i}\n  in:  {:?}\n  opts: {opts:?} raw_asr={}\n  exp: {:?}\n  got: {:?}",
                    c.text, c.raw_asr, c.expected, got
                );
            }
            diffs += 1;
        }
    }
    for (i, c) in f.prepare_polish.into_iter().enumerate() {
        total += 1;
        let vocab: Vec<VocabularyEntry> = c.vocabulary.into_iter().map(Into::into).collect();
        let got = prepare_polish(
            &c.text,
            parse_style(&c.style),
            parse_writing_context(&c.context),
            &vocab,
        );
        let exp = PreparedPolish {
            text: c.expected.text,
            request: c.expected.request.map(|r| PolishRequest {
                system_prompt: r.system_prompt,
                user_content: r.user_content,
            }),
        };
        if got != exp {
            if diffs < 10 {
                eprintln!("DIFF prepare_polish #{i}\n  in: {:?}\n  exp: {:?}\n  got: {:?}", c.text, exp, got);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.clean_polish_output.into_iter().enumerate() {
        total += 1;
        let got = clean_polish_output(&c.output, &c.input, parse_writing_context(&c.context));
        if got != c.expected {
            if diffs < 10 {
                eprintln!("DIFF clean_polish_output #{i}\n  out={:?} in={:?}\n  exp={:?}\n  got={:?}", c.output, c.input, c.expected, got);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.check_polish.into_iter().enumerate() {
        total += 1;
        let vocab: Vec<VocabularyEntry> = c.vocabulary.into_iter().map(Into::into).collect();
        let got = check_polish(&c.input, &c.output, &vocab).err();
        let exp = c.expected.as_deref();
        if got != exp {
            if diffs < 10 {
                eprintln!("DIFF check_polish #{i}\n  in={:?} out={:?}\n  exp={:?} got={:?}", c.input, c.output, exp, got);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.detect_writing_context.into_iter().enumerate() {
        total += 1;
        let app: AppContext = c.app.into();
        let got = detect_writing_context(&app);
        let exp = parse_writing_context(&c.expected);
        if got != exp {
            if diffs < 10 {
                eprintln!("DIFF detect_writing_context #{i}: {app:?} exp={exp:?} got={got:?}");
            }
            diffs += 1;
        }
    }
    for (i, c) in f.usable_text_context.into_iter().enumerate() {
        total += 1;
        let ctx: TextContext = c.context.into();
        let got = usable_text_context(&ctx);
        let ok = match (&got, &c.expected) {
            (None, None) => true,
            (Some(g_u), Some(e_u)) => {
                g_u.has_objects == e_u.has_objects
                    && g_u.context.source == e_u.context.source
                    && g_u.context.text_before == e_u.context.text_before
                    && g_u.context.selected_text == e_u.context.selected_text
                    && g_u.context.text_after == e_u.context.text_after
                    && g_u.context.selection_truncated == e_u.context.selection_truncated
            }
            _ => false,
        };
        if !ok {
            if diffs < 10 {
                eprintln!("DIFF usable_text_context #{i}");
            }
            diffs += 1;
        }
    }
    for (i, c) in f.resolve_context_output.into_iter().enumerate() {
        total += 1;
        let ctx: Option<TextContext> = c.context.map(Into::into);
        let got = resolve_context_output(&c.asr_text, &c.llm_text, c.ai_applied, ctx.as_ref());
        let exp = ContextOutput {
            base_text: c.expected.base_text,
            raw_asr: c.expected.raw_asr,
            selected_edit_applied: c.expected.selected_edit_applied,
        };
        if got != exp {
            if diffs < 10 {
                eprintln!("DIFF resolve_context_output #{i}\n  asr={:?} llm={:?}\n  exp={exp:?}\n  got={got:?}", c.asr_text, c.llm_text);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.keep_selection_edges.into_iter().enumerate() {
        total += 1;
        let got = keep_selection_edges(&c.text, &c.selected_text);
        if got != c.expected {
            if diffs < 10 {
                eprintln!("DIFF keep_selection_edges #{i}\n  text={:?} sel={:?}\n  exp={:?}\n  got={:?}", c.text, c.selected_text, c.expected, got);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.parse_vocabulary.into_iter().enumerate() {
        total += 1;
        let got = parse_vocabulary(&c.input);
        let exp: Vec<VocabularyEntry> = c.expected.into_iter().map(Into::into).collect();
        if got != exp {
            if diffs < 10 {
                eprintln!("DIFF parse_vocabulary #{i}\n  in={:?}\n  exp={exp:?}\n  got={got:?}", c.input);
            }
            diffs += 1;
        }
    }
    for (i, c) in f.replace_before_ai.into_iter().enumerate() {
        total += 1;
        let rules: Vec<ReplacementRule> = c.rules.into_iter().map(Into::into).collect();
        let got = replace_before_ai(&c.text, &rules);
        if got != c.expected {
            if diffs < 10 {
                eprintln!("DIFF replace_before_ai #{i}\n  text={:?}\n  exp={:?}\n  got={:?}", c.text, c.expected, got);
            }
            diffs += 1;
        }
    }

    eprintln!("FUZZ_SUMMARY: total={total} diffs={diffs}");
    assert_eq!(diffs, 0, "found {diffs} fuzz differences out of {total} cases");
}
