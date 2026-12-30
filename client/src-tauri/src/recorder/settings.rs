use super::ai::Profile;
use crate::{storage::Storage, textproc::PolishStyle};
use serde_json::Value;

pub(super) fn flag(db: &Storage, k: &str, default: bool) -> bool {
    db.get(k, None).as_bool().unwrap_or(default)
}
fn string(db: &Storage, k: &str, default: &str) -> String {
    db.get(k, None).as_str().unwrap_or(default).to_owned()
}

fn microphone(db: &Storage) -> Result<Option<String>, &'static str> {
    // Set when the user turns this mode on. Before that only "system default" carries over:
    // `selectedMic` holds a browser ID.
    let own = db.get("runtime.nativeMic", None);
    let value = if own.is_null() { db.get("selectedMic", None) } else { own };
    let id = value.as_str().ok_or("browser_mic")?.trim();
    if id.is_empty() || id == "default" {
        return Ok(None);
    }
    // MMDevice capture endpoint form. Never try to translate Chromium hashes or match labels.
    let guid = id
        .strip_prefix("{0.0.1.00000000}.{")
        .and_then(|v| v.strip_suffix('}'));
    if guid.is_some_and(|s| s.len() == 36 && uuid::Uuid::parse_str(s).is_ok()) {
        Ok(Some(id.into()))
    } else {
        Err("browser_mic")
    }
}

pub fn eligibility(db: &Storage) -> Result<(), &'static str> {
    if db.get("workMode", None) != "local" {
        return Err("work_mode");
    }
    if flag(db, "historyEnabled", false) {
        return Err(if flag(db, "audioRetentionEnabled", false) {
            "audio_retention"
        } else {
            "history"
        });
    }
    microphone(db)?;
    if flag(db, "contextAwareWritingEnabled", false) {
        return Err("context_aware");
    }
    for (key, reason) in [("shortcutTranslate", "translate"), ("shortcutAsk", "ask")] {
        if !string(db, key, "").trim().is_empty() {
            return Err(reason);
        }
    }
    if flag(db, "muteSystemAudioWhileRecording", false) {
        return Err("mute_system_audio");
    }
    Ok(())
}

pub(super) struct Engine {
    pub id: String,
    pub language: String,
    pub accelerator: String,
    pub gpu: String,
}
impl Engine {
    pub fn read(db: &Storage) -> Self {
        Self {
            id: string(db, "localAsr.modelId", "sensevoice-small-gguf"),
            language: string(db, "localAsr.language", "auto"),
            accelerator: string(db, "localAsr.accelerator", "cpu"),
            gpu: string(db, "localAsr.gpuDevice", ""),
        }
    }
}

pub(super) struct Settings {
    pub engine: Engine,
    pub qwen_model: &'static str,
    pub mic: Option<String>,
    pub captions: bool,
    pub protect: bool,
    pub style: PolishStyle,
    pub min_ms: u64,
    pub profile: Profile,
    pub vocab: Value,
    pub post: Value,
    pub script: Value,
    pub replacements: Value,
}

impl Settings {
    pub fn read(db: &Storage, edit: bool) -> Result<Self, &'static str> {
        let style = match db.get("polishStyle", None).as_str() {
            Some("raw") => PolishStyle::Raw,
            Some("light") => PolishStyle::Light,
            Some("smart") | None => PolishStyle::Smart,
            _ => PolishStyle::Raw,
        };
        let sec = db
            .get("aiMinDurationSec", None)
            .as_f64()
            .unwrap_or_default()
            .clamp(0., 300.);
        Ok(Self {
            engine: Engine::read(db),
            // Existing profiles have no model preference. Only an explicit opt-in selects 4.
            qwen_model: match db.get("cloudSpeech.model", None).as_str() {
                Some("qwen-4") => "qwen-audio-4-asr-streaming",
                _ => "qwen-audio-3.1-asr-flash-message",
            },
            mic: microphone(db).map_err(|_| "Select a microphone in Settings")?,
            captions: flag(db, "streamingDisplayEnabled", true),
            protect: flag(db, "protectClipboard", true),
            style,
            min_ms: (1000. * sec).round() as u64,
            profile: Profile::read(db, edit),
            vocab: db.get("vocabulary", None),
            post: db.get("textPostProcess", None),
            script: db.get("chineseScript", None),
            replacements: db.get("textReplacements", None),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fallback_reasons_and_device_identity() {
        let db = Storage::new(":memory:".into()).unwrap();
        assert_eq!(eligibility(&db), Ok(()));
        db.set("audioRetentionEnabled", &true.into()).unwrap();
        assert_eq!(eligibility(&db), Ok(()));
        db.set("historyEnabled", &true.into()).unwrap();
        assert_eq!(eligibility(&db), Err("audio_retention"));
        db.set("audioRetentionEnabled", &false.into()).unwrap();
        assert_eq!(eligibility(&db), Err("history"));
        db.set("historyEnabled", &false.into()).unwrap();
        for (key, value, reason) in [
            ("workMode", Value::from("server"), "work_mode"),
            ("selectedMic", "browser-id".into(), "browser_mic"),
            ("shortcutTranslate", "F4".into(), "translate"),
            ("shortcutAsk", "F6".into(), "ask"),
            ("contextAwareWritingEnabled", true.into(), "context_aware"),
            (
                "muteSystemAudioWhileRecording",
                true.into(),
                "mute_system_audio",
            ),
        ] {
            let original = db.get(key, None);
            db.set(key, &value).unwrap();
            assert_eq!(eligibility(&db), Err(reason));
            db.set(key, &original).unwrap();
        }
        let id = "{0.0.1.00000000}.{01234567-89ab-cdef-0123-456789abcdef}";
        db.set("selectedMic", &"browser-id".into()).unwrap();
        db.set("runtime.nativeMic", &id.into()).unwrap();
        assert_eq!(eligibility(&db), Ok(()));
        assert_eq!(microphone(&db).unwrap().as_deref(), Some(id));
        db.set("runtime.nativeMic", &"".into()).unwrap();
        assert_eq!(microphone(&db), Ok(None));
    }
}
