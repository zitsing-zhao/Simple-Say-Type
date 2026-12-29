//! 前端 `src/services/defaults.ts` 里也有、Rust 侧要用到的默认值，Rust 这边只在这里写一份。
//!
//! 原来同一个默认键在 Rust 里抄了四处（storage 种子、main.rs 兜底、shortcuts.rs 两处、
//! keyboard 的 fallback），改漏一处就是"界面显示一个键、实际监听另一个键"。
//! 两种语言没法共用一个常量，所以下面的测试直接读 defaults.ts 的源码对账：
//! 任何一边改了、另一边没跟上，`cargo test` 就红。

/// Folder under %LOCALAPPDATA% that holds settings, logs, models and WebView data.
/// Must match `identifier` in tauri.conf.json (checked by a test below) and must never be
/// `com.sayit.app`: SayIt can be installed and running on the same PC.
///
/// SST_TEST_APP_ID is read when compiling, never when running. An end-to-end test build sets it,
/// together with the same `identifier`, to get its own data folder and Credential Manager names,
/// so tests cannot reach the settings or API keys of an installed copy.
pub const APP_DIR: &str = match option_env!("SST_TEST_APP_ID") {
    Some(id) => id,
    None => "com.simplesaytype.app",
};

// 两个快捷键默认值按平台不同，先用宏给出字面量：storage 的种子是 JSON 字面量，
// `concat!` 只吃字面量，用不了下面的 const。
//
// Windows：免提 = 右 Ctrl（右 Alt 是 SayIt 的默认键，两个应用会同时响应）。macOS：免提 = 右 ⌘（MetaRight）。
// 前端对应 services/defaults.ts 的 DEFAULTS 与 MAC_DEFAULT_OVERRIDES，下面的测试会对账。
//
// 「按住说话」默认键是空串、两个平台一样，所以不需要按平台分的宏。0.2.6 下线、0.2.7 作为独立
// 快捷键加回来，0.2.8 起并入免提键（按住免提键说话、松开即停），独立的键不再监听。
#[macro_export]
macro_rules! default_shortcut_ptt {
    () => {
        ""
    };
}
#[cfg(not(target_os = "macos"))]
#[macro_export]
macro_rules! default_shortcut_hands_free {
    () => {
        "ControlRight"
    };
}
#[cfg(target_os = "macos")]
#[macro_export]
macro_rules! default_shortcut_hands_free {
    () => {
        "MetaRight"
    };
}

/// 独立「按住说话」键：恒为空串 = 不监听（keyboard::ptt_key_config 把空串解析成 disabled）。
///
/// 0.2.8 起并入免提键（issue #110）。运行时**不读**存量的 shortcutPTT：老用户库里存着自己设的键，
/// 导入旧配置 / 恢复备份也会把它带回来，读了就是一个界面上看不见、改不了的全局热键。
/// 启动时还会把存量值清成空串（main.rs）。
pub const SHORTCUT_PTT: &str = crate::default_shortcut_ptt!();
/// 免提模式的默认键。
pub const SHORTCUT_HANDS_FREE: &str = crate::default_shortcut_hands_free!();
/// AI 整理开关的快捷键。留空 = 不注册，避免升级时意外占用用户已有的全局组合键。
pub const SHORTCUT_TOGGLE_AI: &str = "";

/// WebDAV 备份默认只含配置：录音库能有几个 GB，网盘有流量额度，默认打开等于替用户做了很贵的决定。
pub const WEBDAV_INCLUDE_HISTORY: bool = false;
pub const WEBDAV_INCLUDE_AUDIO: bool = false;
pub const WEBDAV_KEEP_COUNT: u64 = 5;

/// Default local ASR idle unload timeout (minutes) when the preference is unset. 0 = never.
/// A saved preference always wins. Reloading takes about half a second, also from a cold disk, and
/// overlaps with speech (benchmarks/wave4/e2e/results).
pub const LOCAL_ASR_UNLOAD_IDLE_MINUTES: u64 = 10;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const DEFAULTS_TS: &str = include_str!("../../src/services/defaults.ts");

    /// macOS 上覆盖默认值的那一段（`MAC_DEFAULT_OVERRIDES = { … }`）。
    fn mac_overrides_block() -> &'static str {
        let start = DEFAULTS_TS
            .find("export const MAC_DEFAULT_OVERRIDES")
            .expect("defaults.ts has no MAC_DEFAULT_OVERRIDES block");
        let rest = &DEFAULTS_TS[start..];
        let end = rest.find("\n}").expect("MAC_DEFAULT_OVERRIDES block is not closed");
        &rest[..end]
    }

    fn find_line<'a>(source: &'a str, key: &str) -> Option<&'a str> {
        let bare = format!("{key}:");
        let quoted = format!("'{key}':");
        source
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with(&bare) || l.starts_with(&quoted))
    }

    /// 取 defaults.ts 里 `key: 值,` 那一行的值，按 JSON 解析（只支持字符串、布尔、数字这类单行字面量）。
    /// macOS 上先看 MAC_DEFAULT_OVERRIDES，那里没有才用通用 DEFAULTS。
    fn ts_default(key: &str) -> Value {
        let mac_line = if cfg!(target_os = "macos") {
            find_line(mac_overrides_block(), key)
        } else {
            None
        };
        let line = mac_line
            .or_else(|| find_line(DEFAULTS_TS, key))
            .unwrap_or_else(|| panic!("defaults.ts has no `{key}` entry"));
        let raw = line.splitn(2, ':').nth(1).unwrap();
        let raw = raw.split("//").next().unwrap().trim().trim_end_matches(',').trim();
        let as_json = if raw.starts_with('\'') && raw.ends_with('\'') {
            format!("\"{}\"", &raw[1..raw.len() - 1])
        } else {
            raw.to_string()
        };
        serde_json::from_str(&as_json).unwrap_or_else(|e| panic!("cannot parse `{key}` = {raw}: {e}"))
    }

    #[test]
    fn rust_defaults_match_frontend_defaults() {
        assert_eq!(ts_default("shortcutPTT"), json!(SHORTCUT_PTT));
        assert_eq!(ts_default("shortcutHandsFree"), json!(SHORTCUT_HANDS_FREE));
        assert_eq!(ts_default("shortcutToggleAi"), json!(SHORTCUT_TOGGLE_AI));
        assert_eq!(ts_default("webdav.includeHistory"), json!(WEBDAV_INCLUDE_HISTORY));
        assert_eq!(ts_default("webdav.includeAudio"), json!(WEBDAV_INCLUDE_AUDIO));
        assert_eq!(ts_default("webdav.keepCount"), json!(WEBDAV_KEEP_COUNT));
        assert_eq!(
            ts_default("localAsr.unloadIdleMinutes"),
            json!(LOCAL_ASR_UNLOAD_IDLE_MINUTES)
        );
        assert!(!SHORTCUT_PTT.contains("Shift"));
    }

    /// The data folder is spelled out in Rust and in the Tauri config; both must be ours, not SayIt's.
    #[test]
    fn app_identity_is_isolated_from_sayit() {
        let config: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], json!(APP_DIR));
        assert_ne!(APP_DIR, "com.sayit.app");
        assert_eq!(config["productName"], json!("Simple Say Type"));
        assert_ne!(env!("CARGO_PKG_NAME"), "sayit");
    }

    /// storage 的种子是 JSON 字面量，用不了常量，所以单独对一遍。
    #[test]
    fn storage_seed_matches_defaults() {
        let seed = |key: &str| -> Value {
            let (_, raw) = crate::storage::DEFAULT_SETTINGS
                .iter()
                .find(|(k, _)| *k == key)
                .unwrap_or_else(|| panic!("storage seed has no `{key}`"));
            serde_json::from_str(raw).unwrap()
        };
        assert_eq!(seed("shortcutPTT"), json!(SHORTCUT_PTT));
        assert_eq!(seed("shortcutHandsFree"), json!(SHORTCUT_HANDS_FREE));
        assert_eq!(seed("shortcutToggleAi"), json!(SHORTCUT_TOGGLE_AI));
        assert_eq!(seed("selectedMic"), ts_default("selectedMic"));
        for key in ["shortcutEdit", "workMode", "localAsr.accelerator"] {
            assert_eq!(seed(key), ts_default(key), "{key}");
        }
        // localAsr.unloadIdleMinutes must stay unseeded so unset databases follow
        // LOCAL_ASR_UNLOAD_IDLE_MINUTES and remain easy to gate without touching user DBs.
        assert!(
            !crate::storage::DEFAULT_SETTINGS
                .iter()
                .any(|(k, _)| *k == "localAsr.unloadIdleMinutes")
        );
    }
}
