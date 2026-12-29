//! Opt-in Windows E2E measurement only. See benchmarks/wave4/lifecycle/measure.py.
use tauri::{AppHandle, Manager, Wry};

pub fn enabled() -> bool {
    option_env!("SST_TEST_APP_ID") == Some("com.simplesaytype.e2e")
        && std::env::var_os("SST_LIFECYCLE_PROBE").is_some()
}

pub fn configure(builder: tauri::Builder<Wry>, context: &tauri::Context<Wry>) -> tauri::Builder<Wry> {
    if !enabled() {
        return builder;
    }
    assert_eq!(context.config().identifier, crate::defaults::APP_DIR);
    let dir = std::path::PathBuf::from(std::env::var_os("SST_LIFECYCLE_PROBE").unwrap());
    // Settings normally requests a temporary stream to obtain device names.
    let init = "if (navigator.mediaDevices) navigator.mediaDevices.getUserMedia = async () => { throw Error('probe') };";
    #[cfg(sst_e2e)]
    let init = if crate::e2e::enabled() {
        format!("{init}localStorage.setItem('sayit.windowsDirectCapture','on');")
    } else { init.to_owned() };
    builder.plugin(tauri::plugin::Builder::<Wry>::new("lifecycle-probe")
        .js_init_script(init)
        .setup(move |app, _| {
            let app = app.clone();
            std::thread::spawn(move || serve(app, &dir));
            Ok(())
        }).build())
}

fn serve(app: AppHandle, dir: &std::path::Path) {
    let command = dir.join("command");
    let response = dir.join("response");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let Ok(cmd) = std::fs::read_to_string(&command) else { continue };
        if cmd.is_empty() || response.exists() || std::fs::remove_file(&command).is_err() {
            continue;
        }
        match cmd.as_str() {
            #[cfg(sst_e2e)]
            "wave4-mode" if crate::e2e::enabled() => {
                let mode = crate::runtime::runtime_mode(app.state::<crate::runtime::Mode>());
                let registered = app.try_state::<crate::recorder::RecorderHandle>().is_some();
                std::fs::write(&response, format!("{mode} {}", registered as u8)).unwrap();
                continue;
            }
            "open" => {
                crate::runtime::open_settings(&app, false);
                crate::runtime::open_settings(&app, true);
            }
            "close" => app.get_webview_window("main").unwrap().close().unwrap(),
            "sample" => crate::keyboard::write_health_snapshot("lifecycle"),
            #[cfg(sst_e2e)]
            "unload" if crate::e2e::enabled() => { crate::models::gguf_asr::unload(); }
            "cold-reload" => {
                crate::models::gguf_asr::unload();
                app.get_webview_window("main").unwrap().reload().unwrap();
            }
            "quit" => {
                app.exit(0);
                break;
            }
            _ => {}
        }
        let state = format!("{} {} {}",
            app.webview_windows().len(),
            app.tray_by_id("simple-say-type-tray").is_some() as u8,
            crate::models::gguf_asr::current_backend().is_some() as u8);
        std::fs::write(&response, state).unwrap();
    }
}
