use super::*;
use crate::providers::types::{CloudPolishRequest, CloudPolishResult};
mod ledger;

fn deadline_ms() -> u64 {
    chrono::Utc::now().timestamp_millis() as u64
}

fn remaining(until: u64) -> Result<Duration, String> {
    // The web side sets the limit (2 s for dictation, longer for voice edits). This only bounds it.
    let ms = until.saturating_sub(deadline_ms()).min(60_000);
    if ms == 0 {
        return Err("timeout".into());
    }
    Ok(Duration::from_millis(ms))
}

/// This month's spending record. APP_DIR keeps test builds out of the real app's one.
fn ledger_path() -> Option<std::path::PathBuf> {
    let month = chrono::Utc::now().format("%Y-%m.cents").to_string();
    Some(dirs::data_local_dir()?.join(crate::defaults::APP_DIR).join("quota").join(month))
}

/// US cents counted toward the backup's limit this month (UTC).
#[tauri::command]
pub fn backup_reserved_cents() -> Result<u64, String> {
    ledger::reserved(&ledger_path().ok_or("budget")?).ok_or_else(|| "budget".into())
}

// Only pass rate-limit metadata across IPC. Never include a response body,
// URL, provider error message or credential in an error.
fn status_metadata(response: &reqwest::Response) -> String {
    let mut limits = serde_json::Map::new();
    for name in [
        "x-ratelimit-remaining", "ratelimit-remaining",
        "retry-after", "x-ratelimit-reset", "ratelimit-reset",
        "x-ratelimit-reset-requests", "x-ratelimit-reset-tokens",
        "x-ratelimit-remaining-requests", "x-ratelimit-remaining-tokens",
    ] {
        if let Some(value) = response.headers().get(name)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 64)
        {
            limits.insert(name.into(), serde_json::json!(value));
        }
    }
    serde_json::json!({"status":response.status().as_u16(),"limits":limits}).to_string()
}

pub(crate) async fn send(request: &CloudPolishRequest, until: u64) -> Result<CloudPolishResult, String> {
    let start = Instant::now();
    remaining(until)?;
    let config = crate::secrets::resolve(request.ai_config.clone()).map_err(|_| "credential")?;
    let backup = match (config.provider.as_str(), config.model.as_str()) {
        ("groq", "qwen/qwen3.8-27b") => false,
        ("openrouter", "deepseek/deepseek-v4.1-flash") => true,
        _ => return Err("unsupported".into()),
    };
    let context = request.text_context.as_ref().map(|ctx| TextContext {
        selected_text: ctx.selected_text.clone(), ..Default::default()
    });
    let content = wrap_user_text(&request.text, context.as_ref());
    let chars = expected_output_chars(&request.text, context.as_ref());
    let prompt = request.system_prompt.as_deref().ok_or("prompt")?;
    let mut body = build_polish_body(&config.model, prompt, &content, chars);
    if backup {
        body["reasoning"] = serde_json::json!({"effort":"none"});
        body["provider"] = serde_json::json!({
            "allow_fallbacks": false, "require_parameters": true,
            // Only hosts that OpenRouter lists as neither training on nor keeping the text.
            "data_collection": "deny", "zdr": true,
            "max_price":{"prompt":1,"completion":2,"request":0}
        });
        let path = ledger_path().ok_or("budget")?;
        std::fs::create_dir_all(path.parent().ok_or("budget")?).map_err(|_| "budget")?;
        if !ledger::reserve(
            &path,
            request.backup_cap_cents.unwrap_or_default(),
            body.to_string().len(),
            polish_max_tokens(chars),
        ) {
            return Err("budget".into());
        }
    }
    dispatch(&config, &body, until, start).await
}

pub(super) async fn dispatch(
    config: &AiProviderConfig,
    body: &serde_json::Value,
    until: u64,
    start: Instant,
) -> Result<CloudPolishResult, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    let client = CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            // Some gateways answer 403 to a request without one.
            .user_agent(crate::providers::http_client::USER_AGENT)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()
    }).as_ref().map_err(|_| "offline")?;
    let response = client.post(format!("{}/chat/completions", config.api_url))
        .bearer_auth(&config.api_key)
        .json(body)
        .timeout(remaining(until)?)
        .send().await.map_err(|e| if e.is_timeout() { "timeout" } else { "offline" })?;
    let metadata = status_metadata(&response);
    if !response.status().is_success() {
        return Err(metadata);
    }
    let (raw, truncated) = read_bounded_body(response, MAX_RESPONSE_BYTES)
        .await.map_err(|_| "read")?;
    let data = serde_json::from_str(&raw).map_err(|_| "invalid")?;
    if truncated || finish_reason(&data) != Some("stop") {
        return Err("incomplete".into());
    }
    let text = strip_thinking(&extract_chat_completion_text(&data).ok_or("empty")?);
    if text.trim().is_empty() {
        return Err("empty".into());
    }
    Ok(CloudPolishResult {
        result: AiResult { text, elapsed_ms: start.elapsed().as_millis() as u64 },
        quota_status: Some(metadata),
    })
}
