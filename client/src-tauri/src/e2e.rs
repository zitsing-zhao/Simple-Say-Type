//! Compiled only for the Windows E2E identity. No transcript or key data in the trace.
use crate::providers::types::AiProviderConfig;
use std::{fs::OpenOptions, io::Write};

pub fn enabled() -> bool {
    option_env!("SST_TEST_APP_ID") == Some("com.simplesaytype.e2e")
        && std::env::var_os("SST_E2E_WAV").is_some()
}

pub fn mock_config(mut config: AiProviderConfig) -> Result<AiProviderConfig, String> {
    if option_env!("SST_TEST_AI_URL") != Some("http://127.0.0.1:8978") || config.provider != "openai_compat" {
        return Err("E2E only accepts the loopback mock".into());
    }
    config.api_url = "http://127.0.0.1:8978/v1".into();
    config.api_key = "wave4-dummy".into();
    Ok(config)
}

/// A loopback stand-in for the speech service, never the real one or a real key.
pub fn speech() -> (&'static str, String) {
    ("ws://127.0.0.1:8979", "wave4-dummy".into())
}

pub fn mark(event: &'static str) {
    if !enabled() {
        return;
    }
    extern "system" {
        fn QueryPerformanceCounter(value: *mut i64) -> i32;
    }
    let mut qpc = 0;
    unsafe {
        QueryPerformanceCounter(&mut qpc);
    }
    let Some(base) = dirs::data_local_dir() else { return };
    let path = base.join(crate::defaults::APP_DIR).join("wave4-timing.jsonl");
    let pid = std::process::id();
    let line = format!("{{\"pid\":{pid},\"qpc\":{qpc},\"event\":\"{event}\"}}\n");
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}
