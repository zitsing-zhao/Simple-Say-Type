//! AI keys in Windows Credential Manager. The web side can save, delete and check for a key, but
//! no command ever returns one: `resolve` adds it to a request inside this process.

use crate::error_protocol;
use crate::providers::types::AiProviderConfig;
use crate::storage::Storage;
use serde_json::Value;

const LEGACY_KEY: &str = "cloudAi.apiKey";
const LEGACY_PROFILES: &str = "cloudAi.profiles";
const MAX_KEY_LEN: usize = 1024;

/// Providers offered in this app, with the only address each saved key may be sent to.
/// `None` = the user's own address (custom provider).
fn official_url(provider: &str) -> Option<Option<&'static str>> {
    match provider {
        "groq" => Some(Some("https://api.groq.com/openai/v1")),
        "openai" => Some(Some("https://api.openai.com/v1")),
        "openrouter" => Some(Some("https://openrouter.ai/api/v1")),
        "openai_compat" => Some(None),
        _ => None,
    }
}

/// The speech key. Not an AI provider: `resolve` refuses it, only the recorder reads it.
const SPEECH: &str = "qwen_speech";

fn target(provider: &str) -> Result<String, String> {
    if provider == SPEECH || official_url(provider).is_some() {
        Ok(format!("{}/ai/{provider}", crate::defaults::APP_DIR))
    } else {
        Err("Unknown AI provider".into())
    }
}

/// For `recorder::cloud`, which sends it to one fixed address.
#[cfg(windows)]
pub(crate) fn speech_key() -> Option<String> {
    store::read(&target(SPEECH).ok()?).ok()?
}

/// Plain http is only acceptable to this PC or the local network.
fn custom_url_allowed(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url.trim()) else { return false };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str() else { return false };
    match url.scheme() {
        "https" => true,
        "http" => {
            let host = host.trim_start_matches('[').trim_end_matches(']');
            host.eq_ignore_ascii_case("localhost")
                || match host.parse::<std::net::IpAddr>() {
                    Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
                    Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback(),
                    Err(_) => false,
                }
        }
        _ => false,
    }
}

#[cfg(windows)]
mod store {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };

    fn missing(error: &windows::core::Error) -> bool {
        error.code() == ERROR_NOT_FOUND.to_hresult()
    }

    pub fn write(target: &str, secret: &str) -> Result<(), String> {
        let mut name: Vec<u16> = target.encode_utf16().chain([0]).collect();
        let mut user: Vec<u16> = "api-key".encode_utf16().chain([0]).collect();
        let mut blob = secret.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            UserName: PWSTR(user.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: every pointer above refers to a buffer that outlives the call.
        let result = unsafe { CredWriteW(&credential, 0) };
        blob.fill(0);
        result.map_err(|e| format!("Windows could not save the key ({:#x})", e.code().0))
    }

    pub fn read(target: &str) -> Result<Option<String>, String> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: on success `found` points to one credential, which is freed below.
        unsafe {
            if let Err(e) = CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, 0, &mut found) {
                if missing(&e) {
                    return Ok(None);
                }
                return Err(format!("Windows could not read the key ({:#x})", e.code().0));
            }
            let credential = &*found;
            let bytes = if credential.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize).to_vec()
            };
            CredFree(found as *const _);
            Ok(String::from_utf8(bytes).ok().filter(|key| !key.is_empty()))
        }
    }

    pub fn delete(target: &str) -> Result<(), String> {
        // SAFETY: plain call with an owned, null-terminated string.
        match unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, 0) } {
            Err(e) if !missing(&e) => Err(format!("Windows could not delete the key ({:#x})", e.code().0)),
            _ => Ok(()),
        }
    }
}

#[cfg(not(windows))]
mod store {
    const UNSUPPORTED: &str = "Saving keys is only supported on Windows";
    pub fn write(_: &str, _: &str) -> Result<(), String> { Err(UNSUPPORTED.into()) }
    pub fn read(_: &str) -> Result<Option<String>, String> { Ok(None) }
    pub fn delete(_: &str) -> Result<(), String> { Ok(()) }
}

fn valid_key(key: &str) -> Result<&str, String> {
    let key = key.trim();
    // A key goes into an HTTP header, so anything but visible ASCII is a paste mistake.
    if key.is_empty() || key.len() > MAX_KEY_LEN || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("This does not look like an API key".into());
    }
    Ok(key)
}

#[tauri::command]
pub fn secret_has(provider: String) -> Result<bool, String> {
    #[cfg(sst_e2e)]
    if crate::e2e::enabled() { return Ok(provider == "openai_compat" || provider == SPEECH); }
    Ok(store::read(&target(&provider)?)?.is_some())
}

#[tauri::command]
pub fn secret_set(provider: String, key: String) -> Result<(), String> {
    store::write(&target(&provider)?, valid_key(&key)?)
}

#[tauri::command]
pub fn secret_delete(provider: String) -> Result<(), String> {
    store::delete(&target(&provider)?)
}

/// Fill in the saved key and pin it to the provider's own address. Whatever key or official address
/// the web side sent is ignored, so a saved key cannot be redirected.
pub fn resolve(mut config: AiProviderConfig) -> Result<AiProviderConfig, String> {
    #[cfg(sst_e2e)]
    if crate::e2e::enabled() {
        return crate::e2e::mock_config(config);
    }
    let Some(url) = official_url(&config.provider) else {
        return Err(error_protocol::encode("connect_failed", "Unknown AI provider".to_string()));
    };
    match url {
        Some(url) => config.api_url = url.to_string(),
        None if !custom_url_allowed(&config.api_url) => {
            return Err(error_protocol::encode(
                "connect_failed",
                "The address must start with https:// (http:// only works on your own network)".to_string(),
            ));
        }
        None => {}
    }
    config.api_key = store::read(&target(&config.provider)?)?
        .ok_or_else(|| error_protocol::encode("connect_failed", "No API key is saved for this provider".to_string()))?;
    Ok(config)
}

/// Move a key that an earlier version kept in the settings database into Credential Manager.
///
/// The database copy is erased only after the saved key has been read back and matches. If Windows
/// refuses, the old copy stays (so the user does not lose the key) but is never used, and the move is
/// tried again at the next start. Returns a reason code for the log, never the key.
pub fn migrate_legacy(storage: &Storage) -> &'static str {
    #[cfg(sst_e2e)]
    if crate::e2e::enabled() { return "none"; }
    let text = |key: &str| storage.get(key, None).as_str().unwrap_or("").trim().to_string();
    migrate_with(storage, &text("cloudAi.provider"), &text(LEGACY_KEY), |provider, key| {
        let target = target(provider)?;
        // A key saved by the new version wins over an old leftover.
        if store::read(&target)?.is_none() {
            store::write(&target, key)?;
            if store::read(&target)?.as_deref() != Some(key) {
                return Err("read back mismatch".into());
            }
        }
        Ok(())
    })
}

fn migrate_with(
    storage: &Storage,
    provider: &str,
    key: &str,
    save: impl Fn(&str, &str) -> Result<(), String>,
) -> &'static str {
    let mut result = "none";
    if !key.is_empty() {
        let provider = if official_url(provider).is_some() { provider } else { "openai_compat" };
        if save(provider, key).is_err() {
            return "failed_kept_old_copy";
        }
        result = "moved";
    }
    let profiles = storage.get(LEGACY_PROFILES, None);
    let stale_profiles = profiles.as_array().is_some_and(|list| {
        list.iter().any(|p| p.get("apiKey").and_then(Value::as_str).is_some_and(|k| !k.is_empty()))
    });
    if result == "none" && !stale_profiles {
        return result;
    }
    match storage.erase_secrets(&[LEGACY_KEY, LEGACY_PROFILES]) {
        Ok(()) => result,
        Err(_) => "moved_old_copy_not_erased",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(provider: &str, url: &str) -> AiProviderConfig {
        AiProviderConfig {
            provider: provider.into(),
            api_url: url.into(),
            api_key: "from-web".into(),
            model: "m".into(),
            extra: Value::Null,
        }
    }

    #[test]
    fn unknown_providers_and_bad_keys_are_refused() {
        assert!(target("../other").is_err());
        assert!(resolve(config("evil", "https://example.com")).is_err());
        assert!(target(SPEECH).is_ok());
        assert!(resolve(config(SPEECH, "https://example.com")).is_err());
        for bad in ["", "  ", "a b", "key\nheader: x", "密钥"] {
            assert!(valid_key(bad).is_err(), "{bad:?}");
        }
        assert_eq!(valid_key(" gsk_abc \n").unwrap(), "gsk_abc");
    }

    #[test]
    fn custom_address_needs_https_outside_the_local_network() {
        for ok in ["https://api.example.com/v1", "http://localhost:11434/v1", "http://127.0.0.1:1/v1", "http://192.168.1.5/v1", "http://[::1]/v1"] {
            assert!(custom_url_allowed(ok), "{ok}");
        }
        for bad in ["http://api.example.com/v1", "http://8.8.8.8/v1", "https://user:pw@example.com", "ftp://x", "", "file:///c:/x", "http://localhost.evil.com"] {
            assert!(!custom_url_allowed(bad), "{bad}");
        }
    }

    /// Uses its own entry in the real Credential Manager, never a provider's.
    #[cfg(windows)]
    #[test]
    fn credential_manager_round_trip() {
        let name = format!("{}/test/{}", crate::defaults::APP_DIR, std::process::id());
        assert_eq!(store::read(&name).unwrap(), None);
        store::write(&name, "test-value-1").unwrap();
        store::write(&name, "test-value-2").unwrap();
        assert_eq!(store::read(&name).unwrap().as_deref(), Some("test-value-2"));
        store::delete(&name).unwrap();
        store::delete(&name).unwrap();
        assert_eq!(store::read(&name).unwrap(), None);
    }

    fn storage_with_old_key(dir: &std::path::Path) -> Storage {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let storage = Storage::open_for_test(&dir.join("t.db"));
        storage.set(LEGACY_KEY, &Value::String("sk-plaintext-marker-123".into())).unwrap();
        storage.set(LEGACY_PROFILES, &serde_json::json!([{ "id": "a", "apiKey": "sk-plaintext-marker-123" }])).unwrap();
        storage
    }

    fn files_contain(dir: &std::path::Path, needle: &[u8]) -> bool {
        std::fs::read_dir(dir).unwrap().flatten().any(|f| {
            std::fs::read(f.path()).unwrap_or_default().windows(needle.len()).any(|w| w == needle)
        })
    }

    #[test]
    fn migration_leaves_no_plaintext_on_disk() {
        let dir = std::env::temp_dir().join(format!("sst-secret-ok-{}", std::process::id()));
        let storage = storage_with_old_key(&dir);
        assert!(files_contain(&dir, b"sk-plaintext-marker-123"));
        let saved = std::cell::RefCell::new(None);
        let result = migrate_with(&storage, "groq", "sk-plaintext-marker-123", |provider, key| {
            *saved.borrow_mut() = Some((provider.to_string(), key.to_string()));
            Ok(())
        });
        assert_eq!(result, "moved");
        assert_eq!(saved.into_inner().unwrap(), ("groq".into(), "sk-plaintext-marker-123".into()));
        assert!(storage.get(LEGACY_KEY, None).as_str().unwrap_or("").is_empty());
        assert!(!files_contain(&dir, b"sk-plaintext-marker-123"));
        assert_eq!(migrate_with(&storage, "groq", "", |_, _| panic!("nothing to move")), "none");
        drop(storage);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_migration_keeps_the_old_copy() {
        let dir = std::env::temp_dir().join(format!("sst-secret-fail-{}", std::process::id()));
        let storage = storage_with_old_key(&dir);
        assert_eq!(migrate_with(&storage, "groq", "sk-plaintext-marker-123", |_, _| Err("no".into())), "failed_kept_old_copy");
        assert_eq!(storage.get(LEGACY_KEY, None).as_str(), Some("sk-plaintext-marker-123"));
        drop(storage);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
