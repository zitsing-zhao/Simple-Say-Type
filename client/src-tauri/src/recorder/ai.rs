//! Same managed profiles, deadlines and per-process cooldowns as quotaFallback.ts.
//! cloud_polish owns key resolution and the on-disk reservation before any paid send.
use crate::{
    providers::{registry::cloud_polish, types::*},
    secrets,
    storage::Storage,
};
use serde_json::Value;
use std::{
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

const GROQ: &str = "qwen/qwen3.8-27b";
const ROUTER: &str = "deepseek/deepseek-v4.1-flash";
const WARNING: &str = "simple-say-type:quota-credential-warning";
static LAST: Mutex<Option<Value>> = Mutex::new(None);
static LIMITS: Limits = Limits(Mutex::new([0; 2]));

#[tauri::command]
pub fn recorder_quota_warning(clear: bool) -> Option<Value> {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if clear {
        *last = None;
    }
    last.clone()
}

fn warn(app: &AppHandle, provider: &str, reason: &str) {
    let value = serde_json::json!({"provider":provider,"reason":reason});
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(value.clone());
    let _ = app.emit(WARNING, value);
}

fn config(provider: &str, model: &str, url: &str) -> AiProviderConfig {
    let (base, default) = match provider {
        "groq" => ("https://api.groq.com/openai/v1", GROQ),
        "openrouter" => ("https://openrouter.ai/api/v1", ROUTER),
        "openai" => ("https://api.openai.com/v1", "gpt-6-luna"),
        "openai_compat" => (url, ""),
        _ => ("", ""),
    };
    AiProviderConfig {
        provider: provider.into(),
        api_url: base.into(),
        api_key: String::new(),
        model: if model.is_empty() { default } else { model }.into(),
        extra: Value::Null,
    }
}

fn cap(db: &Storage, profile: &AiProviderConfig) -> u32 {
    if profile.provider != "groq"
        || profile.model != GROQ
        || db.get("cloudAi.quotaFallbackEnabled", None) != true
    {
        return 0;
    }
    db.get("cloudAi.backupMonthlyCapCents", None)
        .as_f64()
        .filter(|n| (1.0..=10000.).contains(n) && n.fract() == 0.)
        .unwrap_or(0.) as u32
}

#[derive(Clone)]
pub(super) struct Profile {
    config: AiProviderConfig,
    cap: u32,
}

impl Profile {
    pub fn read(db: &Storage, edit: bool) -> Self {
        let read = |k| db.get(k, None).as_str().unwrap_or("").trim().to_owned();
        let provider = read("cloudAi.provider");
        let mut cfg = config(
            if provider.is_empty() {
                "groq"
            } else {
                &provider
            },
            &read("cloudAi.model"),
            &read("cloudAi.apiUrl"),
        );
        if edit {
            let id = read("contextSelectionAiProfileId");
            if !id.is_empty() {
                let profiles = db.get("cloudAi.profiles", None);
                if let Some(p) = profiles
                    .as_array()
                    .and_then(|a| a.iter().find(|p| p["id"] == id))
                {
                    // A legacy profile can select a managed key, never supply one.
                    cfg = config(
                        p["provider"].as_str().unwrap_or(""),
                        p["model"].as_str().unwrap_or(""),
                        p["apiUrl"].as_str().unwrap_or(""),
                    );
                }
            }
        }
        Self {
            cap: cap(db, &cfg),
            config: cfg,
        }
    }
    pub fn ready(&self) -> bool {
        !self.config.api_url.trim().is_empty()
            && !self.config.model.trim().is_empty()
            && has_key(&self.config.provider)
    }

    pub fn call(
        &self,
        app: &AppHandle,
        lease: &Arc<super::session::Lease>,
        text: String,
        prompt: String,
        selected: Option<&str>,
    ) -> Option<String> {
        let ms = match selected {
            None => 2000,
            Some(s) => (8000
                + 15 * (text.encode_utf16().count() + s.encode_utf16().count()) as u64)
                .min(45000),
        };
        let until = now() + ms;
        // Bound synchronous credential/ledger work too. A delayed worker
        // checks the original deadline and lease again before each attempt.
        let (tx, rx) = mpsc::channel();
        let lease = lease.clone();
        let profile = self.clone();
        let app = app.clone();
        let selection = selected.map(str::to_owned);
        std::thread::Builder::new()
            .name("recording-polish".into())
            .spawn(move || {
                let answer =
                    profile.attempt(&app, &lease, until, text, prompt, selection.as_deref());
                let _ = tx.send(answer);
            })
            .ok()?;
        rx.recv_timeout(Duration::from_millis(until.saturating_sub(now())))
            .ok()
            .flatten()
    }

    fn attempt(
        &self,
        app: &AppHandle,
        lease: &super::session::Lease,
        until: u64,
        text: String,
        prompt: String,
        selected: Option<&str>,
    ) -> Option<String> {
        if !lease.live() || !self.ready() {
            return None;
        }
        let req = CloudPolishRequest {
            ai_config: self.config.clone(),
            text,
            system_prompt: Some(prompt),
            text_context: selected.map(|s| TextContext {
                selected_text: s.into(),
                ..Default::default()
            }),
            output_chars_hint: None,
            quota_deadline_ms: None,
            backup_cap_cents: None,
        };
        let live = || lease.live() && now() < until;
        let send = |req| {
            tauri::async_runtime::block_on(async {
                let left = until.saturating_sub(now());
                if !live() {
                    return Err("timeout".to_owned());
                }
                tokio::time::timeout(Duration::from_millis(left), cloud_polish(req))
                    .await
                    .unwrap_or_else(|_| Err("timeout".into()))
            })
        };
        if self.cap == 0 {
            let result = send(req);
            if let Err(e) = &result {
                for (status, reason) in [(401, "key"), (402, "credit"), (403, "key")] {
                    if e.contains(&format!("API returned error {status} ")) {
                        warn(app, &self.config.provider, reason);
                    }
                }
            }
            return result.ok().filter(|_| live()).map(|r| r.result.text);
        }
        LIMITS.run(
            req,
            self.cap,
            until,
            live,
            || {
                if !has_key("openrouter") {
                    return 0;
                }
                cap(&app.state::<Storage>(), &self.config)
            },
            send,
            |p, r| warn(app, p, r),
        )
    }
}

fn has_key(p: &str) -> bool {
    secrets::secret_has(p.into()).unwrap_or(false)
}
fn now() -> u64 {
    chrono::Utc::now().timestamp_millis() as u64
}

fn delay(value: &str, retry: bool, now: u64) -> u64 {
    use once_cell::sync::Lazy;
    use regex::Regex;
    static NUMBER: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[0-9]+(?:\.[0-9]+)?$").unwrap());
    static UNIT: Lazy<Regex> =
        Lazy::new(|| Regex::new(r"([0-9]+(?:\.[0-9]+)?)(ms|s|m|h|d)").unwrap());
    if NUMBER.is_match(value) {
        let n = value.parse::<f64>().unwrap_or_default();
        let absolute = !retry && n >= 1e9;
        let ms = if absolute && n >= 1e12 { n } else { n * 1000. };
        return (ms.ceil() as u64).saturating_sub(if absolute { now } else { 0 });
    }
    let mut end = 0;
    let mut ms = 0.;
    for c in UNIT.captures_iter(value) {
        if c.get(0).unwrap().start() != end {
            break;
        }
        end = c.get(0).unwrap().end();
        ms += c[1].parse::<f64>().unwrap_or_default()
            * match &c[2] {
                "ms" => 1.,
                "s" => 1000.,
                "m" => 60000.,
                "h" => 3600000.,
                _ => 86400000.,
            };
    }
    if end == value.len() {
        return ms.ceil() as u64;
    }
    chrono::DateTime::parse_from_rfc2822(value)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(value))
        .map(|t| (t.timestamp_millis().max(0) as u64).saturating_sub(now))
        .unwrap_or_default()
}

struct Limits(Mutex<[u64; 2]>);
impl Limits {
    fn record(&self, index: usize, raw: &str, warning: impl FnOnce(&str)) -> bool {
        let v: Value = serde_json::from_str(raw).unwrap_or_default();
        let status = v["status"].as_u64().unwrap_or_default();
        if matches!(status, 401..=403) || raw == "credential" {
            warning(if status == 402 { "credit" } else { "key" });
        }
        let transient = matches!(status, 429 | 500 | 502 | 503 | 504);
        let limits = &v["limits"];
        let entries = || limits.as_object().into_iter().flatten();
        let exhausted = entries().any(|(k, v)| k.contains("remaining") && v == "0");
        if !transient && !exhausted {
            return false;
        }
        let clock = now();
        let mut wait = 0;
        for (k, v) in entries() {
            let retry = k == "retry-after";
            if !retry {
                if !k.contains("reset") {
                    continue;
                }
                if let Some(left) = limits.get(k.replacen("reset", "remaining", 1)) {
                    if left.as_str().and_then(|s| s.parse::<f64>().ok()) != Some(0.) {
                        continue;
                    }
                }
            }
            wait = wait.max(delay(v.as_str().unwrap_or(""), retry, clock));
        }
        if wait != 0 || status == 429 || exhausted {
            let mut limits = self.0.lock().unwrap_or_else(|e| e.into_inner());
            limits[index] =
                limits[index].max(clock.saturating_add(if wait == 0 { 60000 } else { wait }));
        }
        transient
    }

    fn run(
        &self,
        mut req: CloudPolishRequest,
        initial: u32,
        until: u64,
        live: impl Fn() -> bool,
        recheck: impl Fn() -> u32,
        mut send: impl FnMut(CloudPolishRequest) -> Result<CloudPolishResult, String>,
        warning: impl Fn(&str, &str),
    ) -> Option<String> {
        req.quota_deadline_ms = Some(until);
        for (i, p) in ["groq", "openrouter"].into_iter().enumerate() {
            if !live() {
                return None;
            }
            if self.0.lock().unwrap_or_else(|e| e.into_inner())[i] > now() {
                continue;
            }
            let amount = if i == 0 {
                initial
            } else {
                initial.min(recheck())
            };
            if amount == 0 || !live() {
                return None;
            }
            req.ai_config = config(p, "", "");
            req.backup_cap_cents = Some(amount);
            let record = |s: &str| self.record(i, s, |reason| warning(p, reason));
            match send(req.clone()) {
                Ok(r) => {
                    if let Some(meta) = r.quota_status {
                        record(&meta);
                    }
                    return live().then_some(r.result.text);
                }
                Err(e) => {
                    if !record(&e) {
                        return None;
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_default_groq_with_consent_and_whole_cents() {
        let db = Storage::new(":memory:".into()).unwrap();
        let primary = config("groq", "", "");
        db.set("cloudAi.backupMonthlyCapCents", &100.into())
            .unwrap();
        assert_eq!(cap(&db, &primary), 0);
        db.set("cloudAi.quotaFallbackEnabled", &true.into())
            .unwrap();
        assert_eq!(cap(&db, &primary), 100);
        assert_eq!(cap(&db, &config("groq", "other", "")), 0);
        assert_eq!(cap(&db, &config("openrouter", "", "")), 0);
        for bad in [Value::from("1"), 1.5.into(), 10001.into(), 0.into()] {
            db.set("cloudAi.backupMonthlyCapCents", &bad).unwrap();
            assert_eq!(cap(&db, &primary), 0);
        }
    }

    #[test]
    fn sender_sees_only_permitted_attempts_and_a_shared_deadline() {
        let limits = Limits(Mutex::new([0; 2]));
        let until = now() + 2000;
        let req = CloudPolishRequest {
            ai_config: config("groq", "", ""),
            text: "edit".into(),
            system_prompt: Some("prompt".into()),
            text_context: Some(TextContext {
                selected_text: "selection".into(),
                ..Default::default()
            }),
            quota_deadline_ms: None,
            backup_cap_cents: None,
            output_chars_hint: None,
        };
        let attempt = |status: &str, cap| {
            let mut seen = vec![];
            limits.run(
                req.clone(),
                100,
                until,
                || true,
                || cap,
                |r| {
                    assert_eq!(r.quota_deadline_ms, Some(until));
                    assert!(r.ai_config.api_key.is_empty());
                    assert_eq!(r.text_context.unwrap().selected_text, "selection");
                    assert_eq!(r.text, "edit");
                    assert_eq!(r.system_prompt.as_deref(), Some("prompt"));
                    let primary = r.ai_config.provider == "groq";
                    seen.push((r.ai_config.provider, r.backup_cap_cents.unwrap()));
                    Err(if primary { status } else { "transport" }.to_owned())
                },
                |p, r| assert_eq!((p, r), ("groq", "credit")),
            );
            seen
        };
        let primary = ("groq".to_string(), 100);
        let backup = ("openrouter".to_string(), 50);
        for error in [
            "transport",
            "timeout",
            r#"{"status":402}"#,
            r#"{"status":400}"#,
        ] {
            assert_eq!(attempt(error, 50), [primary.clone()]);
        }
        assert_eq!(attempt(r#"{"status":503}"#, 0), [primary.clone()]);
        assert_eq!(
            attempt(r#"{"status":429,"limits":{"retry-after":"1m2.5s"}}"#, 50),
            [primary, backup.clone()]
        );
        assert_eq!(attempt("", 50), [backup]);
        assert!(attempt("", 0).is_empty());
        limits.record(
            1,
            r#"{"status":200,"limits":{"remaining":"0","reset":"2h"}}"#,
            |_| panic!(),
        );
        assert!(attempt("", 100).is_empty());
        assert_eq!(delay("1m2.5s", true, 0), 62500);
        assert_eq!(delay("1800000001", false, 1800000000000), 1000);
        assert_eq!(delay("Thu, 01 Jan 1970 00:01:00 GMT", true, 1), 59999);
    }
}
