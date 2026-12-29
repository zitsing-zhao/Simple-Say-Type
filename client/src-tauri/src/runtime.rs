use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Classic,
    Native,
}

impl Mode {
    pub fn resolve(windows: bool, enabled: Option<bool>) -> Self {
        if windows && enabled == Some(true) {
            Self::Native
        } else {
            Self::Classic
        }
    }

    pub fn hide_on_close(self, label: &str) -> bool {
        self == Self::Classic && label == "main"
    }

    pub fn prevent_exit(self, code: Option<i32>) -> bool {
        // Wry supplies no code when the last window goes away. Quit calls exit(0).
        self == Self::Native && code.is_none()
    }
}

#[tauri::command]
pub fn runtime_mode(mode: tauri::State<Mode>) -> &'static str {
    match *mode {
        Mode::Classic => "classic",
        Mode::Native => "native",
    }
}

/// What the switch in Settings needs. `blocked` is live: it names the saved setting that will send
/// the next start back to the classic recorder.
#[tauri::command]
pub fn runtime_status(mode: tauri::State<Mode>, storage: tauri::State<crate::storage::Storage>) -> serde_json::Value {
    #[cfg(windows)]
    let blocked = crate::recorder::eligibility(&storage).err();
    #[cfg(not(windows))]
    let blocked: Option<&str> = None;
    serde_json::json!({
        "mode": if *mode == Mode::Native { "native" } else { "classic" },
        "enabled": storage.get("runtime.nativeEnabled", None).as_bool() == Some(true),
        "blocked": blocked,
    })
}

pub fn open_settings(app: &AppHandle, about: bool) {
    if *app.state::<Mode>() == Mode::Classic {
        if let Some(window) = app.get_webview_window("main") {
            show(&window, about);
        }
        return;
    }

    // Building WebView2 can pump Windows messages. Keep it out of the
    // single-instance callback and coalesce concurrent tray/launch requests.
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let Ok(_guard) = OPENING.try_lock() else { return };
        if let Some(window) = app.get_webview_window("main") {
            show(&window, about);
            return;
        }
        let config = app.config().app.windows.iter().find(|w| w.label == "main").expect("main window configuration");
        match tauri::WebviewWindowBuilder::from_config(&app, config).and_then(|b| b.build()) {
            Ok(window) => {
                crate::prepare_main_window(&app, &window);
                show(&window, about);
            }
            Err(error) => log::error!("Failed to create Settings: {error}"),
        }
    });
}

fn show(window: &tauri::WebviewWindow, about: bool) {
    #[cfg(windows)]
    if crate::lifecycle_probe::enabled() {
        return; // Exercise creation without activating the test window.
    }
    crate::window::show_main_window(window);
    if about {
        let _ = window.emit("open-about", ());
    }
}

#[cfg(test)]
mod tests {
    use super::Mode::*;
    use super::Mode;

    #[test]
    fn only_explicit_windows_opt_in_destroys_settings() {
        assert_eq!(Mode::resolve(true, None), Classic);
        assert_eq!(Mode::resolve(true, Some(false)), Classic);
        assert_eq!(Mode::resolve(false, Some(true)), Classic);
        assert_eq!(Mode::resolve(true, Some(true)), Native);
        assert!(Classic.hide_on_close("main"));
        assert!(!Classic.hide_on_close("overlay"));
        assert!(!Native.hide_on_close("main"));
    }

    #[test]
    fn only_native_last_window_exit_is_cancelled() {
        assert!(Native.prevent_exit(None));
        assert!(!Classic.prevent_exit(None));
        assert!(!Native.prevent_exit(Some(0)));
        assert!(!Classic.prevent_exit(Some(0)));
    }
}
