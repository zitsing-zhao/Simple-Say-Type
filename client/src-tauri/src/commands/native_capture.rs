//! macOS 原生录音（issue #106 / #115）。
//!
//! 为什么不用网页里的 getUserMedia：录音原来跑在主窗的 WKWebView 里，WebKit 只要判定页面
//! 「不可见」就把麦克风采集挂起。主窗被挡住、收到菜单栏这两种情况靠关遮挡检测、把窗口透明地
//! 「停」在屏幕上绕过去了，可最小化到 Dock、⌘H 隐藏时窗口真的离开屏幕，绕不过去。
//! 这里改成在应用进程里直接从 CoreAudio 取麦克风数据（cpal），和窗口可见与否无关。
//!
//! 数据流：CoreAudio 回调（实时线程，只做下混成单声道、塞进队列）→ 工作线程（重采样到 16 kHz、
//! 转 Int16、按 30 ms 切块）→ `Channel` 发给前端。前端拿到的仍是和原来一样的 16 kHz Int16 PCM，
//! 识别、上传、存档那一侧都不用改。
//!
//! Windows：WASAPI 采集（`wasapi.rs`）+ 一个独占麦克风流的工作线程（`engine.rs`），重采样和 macOS
//! 共用 `pipeline.rs`。另外支持「直送」：`native_capture_start` 带 `stream_session_id` 时，PCM 直接
//! 喂给本地流式识别，前端只收到每块的电平，见该命令的说明。
//!
//! 其他平台的命令直接报不支持。

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};

#[cfg(windows)]
mod engine;
#[cfg(any(windows, target_os = "macos"))]
mod pipeline;
#[cfg(windows)]
mod wasapi;
#[cfg(windows)]
pub(crate) use {engine::{CaptureEvent, Feed}, wasapi::{open_recorder, stop_recorder}};

/// 一个输入设备。`uid` 是 CoreAudio 的设备 UID（Windows 上是 WASAPI 端点 ID），重启、重新插拔后不变，设置里存的就是它。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeInputDevice {
    pub uid: String,
    pub name: String,
    pub is_default: bool,
    pub is_virtual: bool,
}

/// 开流结果：实际打开的是哪个设备、设备本身的格式。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCaptureInfo {
    /// 这一路的编号，关的时候传回来。录音和设置页测麦可能同时各开一路，互不影响。
    pub session_id: u64,
    pub uid: String,
    pub name: String,
    pub is_default: bool,
    pub device_sample_rate: u32,
    pub device_channels: u16,
    /// 从收到命令到流开始运行用了多久
    pub open_ms: u64,
}

/// 关流时的统计，前端写进 Capture stop summary。
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCaptureStats {
    /// CoreAudio 回调次数
    pub callbacks: u64,
    /// 队列满被丢掉的回调次数（工作线程跟不上；正常应为 0）
    pub dropped_callbacks: u64,
    /// 设备采样率下收到的帧数
    pub input_frames: u64,
    /// 发给前端的 16 kHz 样本数
    pub output_samples: u64,
    /// 开流到第一次回调的毫秒数
    pub first_callback_ms: Option<u64>,
    /// Windows: harmless or recovered faults. `errors` there only lists lost audio.
    pub warnings: Vec<String>,
    /// 流运行中报的错（设备被拔掉之类）
    pub errors: Vec<String>,
}

/// 录音中途多久没有新数据就算断了。只在收到过数据之后才算：等用户点系统授权框时本来就没有数据。
#[cfg(any(target_os = "macos", windows, test))]
const STALL_AFTER: std::time::Duration = std::time::Duration::from_secs(2);
/// 音频发出去之后，多久没收到页面的回信就算页面没了，关掉麦克风。
#[cfg(any(target_os = "macos", windows, test))]
const PAGE_GONE_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WatchEvent {
    Stalled,
    PageGone,
}

/// 盯着一路采集：数据断没断、页面还在不在。时间都是相对开流的时长，由工作线程喂进来。
///
/// 页面在不在靠**收到音频后的回信**判断，不用网页定时器发心跳：窗口最小化到 Dock 时定时器
/// 可能被系统放慢，正常录音会被误关；而音频送得到、回信就回得来，两者同生同死。
#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct CaptureWatch {
    first_block: Option<std::time::Duration>,
    last_block: Option<std::time::Duration>,
    stall_reported: bool,
    gone_reported: bool,
}

#[cfg(any(target_os = "macos", test))]
impl CaptureWatch {
    fn on_block(&mut self, now: std::time::Duration) {
        self.first_block.get_or_insert(now);
        self.last_block = Some(now);
    }

    /// 每种情况只报一次。`last_ack` 是最近一次回信的时间，还没回过就是 0。
    fn poll(&mut self, now: std::time::Duration, last_ack: std::time::Duration) -> Option<WatchEvent> {
        let (first, last) = (self.first_block?, self.last_block?);
        if !self.gone_reported && now.saturating_sub(first.max(last_ack)) >= PAGE_GONE_AFTER {
            self.gone_reported = true;
            return Some(WatchEvent::PageGone);
        }
        if !self.stall_reported && now.saturating_sub(last) >= STALL_AFTER {
            self.stall_reported = true;
            return Some(WatchEvent::Stalled);
        }
        None
    }
}

#[tauri::command]
pub fn native_capture_list_devices() -> Result<Vec<NativeInputDevice>, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(imp::list_devices())
    }
    #[cfg(windows)]
    {
        wasapi::list_devices()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("native capture is not implemented on this platform".into())
    }
}

/// 打开麦克风。`device_uid` 为空 = 系统默认输入设备。
/// 音频通过 `on_event` 推给前端：二进制消息是 16 kHz 单声道 Int16 小端 PCM；
/// JSON 消息是 `{ type: "error", message }`（流运行中出错，不一定致命）、
/// `{ type: "warning", message }`（Windows：不丢音频的提示；Windows 上 `error` 表示音频丢了）、
/// `{ type: "lost", reason }`（不会再有数据了：disconnected 设备没了 / invalidated 设备换了采样率、
/// 要重开 / stalled 数据断了）或 `{ type: "end" }`（这一路已经发完）。
///
/// Windows only: with `stream_session_id` (a session from `local_stream_open`) the PCM goes straight
/// to that session and never to the page. The page gets
/// `{ type: "level", samples, rms, finishedSpeaking }` for every block the session accepted, and has
/// to acknowledge those the way it acknowledges PCM. If the session no longer takes audio, the
/// microphone is released and `{ type: "lost", reason: "stream_closed" }` follows. Windows never reopens
/// an interrupted microphone, so it never reports `invalidated`.
#[tauri::command]
pub async fn native_capture_start(
    device_uid: Option<String>,
    on_event: Channel<InvokeResponseBody>,
    stream_session_id: Option<u64>,
) -> Result<NativeCaptureInfo, String> {
    #[cfg(target_os = "macos")]
    {
        if stream_session_id.is_some() {
            return Err("streaming microphone audio to a local session is only implemented on Windows".into());
        }
        // 建流要和 CoreAudio 同步交互（几十毫秒），不占 IPC / 主线程
        tauri::async_runtime::spawn_blocking(move || imp::start(device_uid, on_event))
            .await
            .map_err(|e| format!("native capture start task failed: {e}"))?
    }
    #[cfg(windows)]
    {
        let feed = stream_session_id.map(|id| -> engine::Feed {
            Box::new(move |pcm: &[i16]| crate::models::local_stream::feed_native(id, pcm))
        });
        tauri::async_runtime::spawn_blocking(move || wasapi::start(device_uid, on_event, feed))
            .await
            .map_err(|e| format!("native capture start task failed: {e}"))?
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (device_uid, on_event, stream_session_id);
        Err("native capture is not implemented on this platform".into())
    }
}

/// 关掉一路麦克风。返回前已经把剩下的音频全部发出去，并发了 `{ type: "end" }`。
/// 这一路已经关了（或不存在）时返回 None。
#[tauri::command]
pub async fn native_capture_stop(session_id: u64) -> Result<Option<NativeCaptureStats>, String> {
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn_blocking(move || imp::stop(session_id))
            .await
            .map_err(|e| format!("native capture stop task failed: {e}"))
    }
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || wasapi::stop(session_id))
            .await
            .map_err(|e| format!("native capture stop task failed: {e}"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = session_id;
        Ok(None)
    }
}

/// 页面收到音频后的回信（约每秒一次），见 `CaptureWatch`。
#[tauri::command]
pub fn native_capture_ack(session_id: u64) {
    #[cfg(target_os = "macos")]
    imp::ack(session_id);
    #[cfg(windows)]
    wasapi::ack(session_id);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = session_id;
}

/// 主窗页面开始（重新）加载：旧页面开的麦克风没人会来关了，全部关掉。
pub fn close_all_for_page_reload() {
    #[cfg(target_os = "macos")]
    imp::close_all("page reload");
    #[cfg(windows)]
    wasapi::close_all("page reload");
}

#[cfg(target_os = "macos")]
mod imp {
    use super::pipeline::{downmix, Pipeline, PipelineTotals};
    use super::{CaptureWatch, NativeCaptureInfo, NativeCaptureStats, NativeInputDevice, WatchEvent};
    use crate::commands::system::write_log_line;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicBool;
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};
    use tauri::ipc::{Channel, InvokeResponseBody};

    /// 回调和工作线程之间最多排多少块。一块通常 10 ms 左右，512 块约 5 秒，正常远用不到。
    const QUEUE_DEPTH: usize = 512;

    pub fn list_devices() -> Vec<NativeInputDevice> {
        use crate::platform::macos::audio;
        let default_input = audio::default_device(true);
        audio::input_devices()
            .into_iter()
            .filter_map(|id| {
                let uid = audio::device_uid(id)?;
                let name = audio::device_name(id)?;
                let transport = audio::transport_type(id).unwrap_or(0);
                Some(NativeInputDevice {
                    uid,
                    name,
                    is_default: default_input == Some(id),
                    is_virtual: crate::commands::audio_mute::is_virtual_transport(transport),
                })
            })
            .collect()
    }

    fn default_input_uid() -> Option<String> {
        use crate::platform::macos::audio;
        audio::default_device(true).and_then(audio::device_uid)
    }

    struct Counters {
        callbacks: AtomicU64,
        dropped: AtomicU64,
        input_frames: AtomicU64,
        /// 0 = 还没回调过；否则是开流到第一次回调的毫秒数 + 1
        first_callback_ms_plus1: AtomicU64,
    }

    struct Session {
        stream: cpal::Stream,
        worker: JoinHandle<PipelineTotals>,
        counters: Arc<Counters>,
        errors: Arc<Mutex<Vec<String>>>,
        opened_at: Instant,
        /// 最近一次收到页面回信的时间（相对 opened_at 的毫秒数）
        last_ack_ms: Arc<AtomicU64>,
    }

    /// 同时最多几路。正常只有录音一路，设置页测麦时短暂两路；超过说明前端漏关了。
    const MAX_SESSIONS: usize = 4;

    static SESSIONS: Mutex<Option<HashMap<u64, Session>>> = Mutex::new(None);
    static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);
    static LOGGED_FIRST_START: AtomicBool = AtomicBool::new(false);

    fn with_sessions<T>(f: impl FnOnce(&mut HashMap<u64, Session>) -> T) -> T {
        let mut guard = SESSIONS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        f(guard.get_or_insert_with(HashMap::new))
    }

    fn send_json(channel: &Channel<InvokeResponseBody>, value: serde_json::Value) {
        let _ = channel.send(InvokeResponseBody::Json(value.to_string()));
    }

    fn send_lost(channel: &Channel<InvokeResponseBody>, reason: &str) {
        send_json(channel, serde_json::json!({ "type": "lost", "reason": reason }));
    }

    pub fn ack(session_id: u64) {
        with_sessions(|sessions| {
            if let Some(session) = sessions.get(&session_id) {
                session.last_ack_ms.store(session.opened_at.elapsed().as_millis() as u64, Ordering::Relaxed);
            }
        });
    }

    /// 关流要等工作线程收尾，放到单独的线程里：调用方可能是主线程，也可能就是那个工作线程。
    fn close_in_background(session_id: u64, why: &'static str) {
        write_log_line(&format!("[native-capture] closing session {session_id}: {why}"));
        std::thread::spawn(move || stop(session_id));
    }

    pub fn close_all(why: &'static str) {
        let ids: Vec<u64> = with_sessions(|sessions| sessions.keys().copied().collect());
        for id in ids {
            close_in_background(id, why);
        }
    }

    pub fn start(
        device_uid: Option<String>,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<NativeCaptureInfo, String> {
        let t0 = Instant::now();
        // 前端漏关（页面刷新、热重载）留下的旧流：数量超限时把最早的关掉，免得麦克风一直被占着
        let stale: Vec<u64> = with_sessions(|sessions| {
            let mut ids: Vec<u64> = sessions.keys().copied().collect();
            ids.sort_unstable();
            let excess = (ids.len() + 1).saturating_sub(MAX_SESSIONS);
            ids.into_iter().take(excess).collect()
        });
        for id in stale {
            write_log_line(&format!("[native-capture] closing stale session {id}"));
            let _ = stop(id);
        }

        // 拒绝授权时 CoreAudio 不报错，只会送来全 0；先查清楚，按 getUserMedia 的错误名报出去，
        // 前端现有的「麦克风被拒绝」提示就能直接用。未决定时照常开流，系统会弹授权框。
        let permission = crate::platform::macos::permissions::microphone_status();
        if permission == "denied" || permission == "restricted" {
            return Err(format!("NotAllowedError: microphone access is {permission}"));
        }

        let host = cpal::default_host();
        let requested = device_uid.map(|uid| uid.trim().to_string()).filter(|uid| !uid.is_empty());
        let default_uid = default_input_uid();
        let device = match &requested {
            Some(uid) => {
                let id = cpal::DeviceId::new(cpal::HostId::CoreAudio, uid);
                host.device_by_id(&id)
                    .filter(|device| device.supports_input())
                    .ok_or_else(|| format!("NotFoundError: microphone {uid} is not available"))?
            }
            None => host
                .default_input_device()
                .ok_or_else(|| "NotFoundError: no default microphone".to_string())?,
        };
        let uid = device
            .id()
            .map(|id| id.id().to_string())
            .unwrap_or_else(|_| requested.clone().unwrap_or_default());
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_default();
        let supported = device
            .default_input_config()
            .map_err(|e| format!("microphone {name}: failed to read input format: {e}"))?;
        let device_rate = supported.sample_rate();
        let device_channels = supported.channels().max(1);
        // 用设备当前的采样率和声道数开流：要求别的采样率时 cpal 会去改设备的标称采样率，
        // 那会影响同时在用这个设备的其他程序。降到 16 kHz 由下面的重采样器做。
        let config = cpal::StreamConfig {
            channels: device_channels,
            sample_rate: device_rate,
            buffer_size: cpal::BufferSize::Default,
        };

        let counters = Arc::new(Counters {
            callbacks: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            input_frames: AtomicU64::new(0),
            first_callback_ms_plus1: AtomicU64::new(0),
        });
        let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(QUEUE_DEPTH);

        let mut pipeline = Pipeline::new(device_rate)
            .map_err(|e| format!("microphone {name}: failed to create resampler: {e}"))?;
        let worker_channel = channel.clone();
        let session_id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let opened_at = Instant::now();
        let last_ack_ms = Arc::new(AtomicU64::new(0));
        let worker_ack = last_ack_ms.clone();
        let worker = std::thread::Builder::new()
            .name("sayit-native-capture".into())
            .spawn(move || {
                let send = |pcm: &[i16]| {
                    let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
                    let _ = worker_channel.send(InvokeResponseBody::Raw(bytes));
                };
                let mut watch = CaptureWatch::default();
                loop {
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(block) => {
                            watch.on_block(opened_at.elapsed());
                            pipeline.push(&block, &mut |chunk| send(chunk));
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                    let last_ack = Duration::from_millis(worker_ack.load(Ordering::Relaxed));
                    match watch.poll(opened_at.elapsed(), last_ack) {
                        Some(WatchEvent::Stalled) => {
                            write_log_line(&format!("[native-capture] session {session_id} stalled: no audio from the device"));
                            send_lost(&worker_channel, "stalled");
                        }
                        Some(WatchEvent::PageGone) => close_in_background(session_id, "the page stopped responding"),
                        None => {}
                    }
                }
                // 回调那头已经关了（流被 drop）：把重采样器里剩下的和不满一块的尾巴都发出去
                pipeline.finish(&mut |chunk| send(chunk));
                send_json(&worker_channel, serde_json::json!({ "type": "end" }));
                pipeline.totals()
            })
            .map_err(|e| format!("failed to spawn capture worker: {e}"))?;

        let channels = device_channels as usize;
        let cb_counters = counters.clone();
        let data_callback = move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let frames = data.len() / channels;
            if frames == 0 {
                return;
            }
            if cb_counters.callbacks.fetch_add(1, Ordering::Relaxed) == 0 {
                let ms = opened_at.elapsed().as_millis() as u64;
                cb_counters.first_callback_ms_plus1.store(ms + 1, Ordering::Relaxed);
            }
            cb_counters.input_frames.fetch_add(frames as u64, Ordering::Relaxed);
            let mono = downmix(data, channels);
            // 实时线程不能阻塞：队列满了就丢这一块并记数
            if tx.try_send(mono).is_err() {
                cb_counters.dropped.fetch_add(1, Ordering::Relaxed);
            }
        };
        let err_channel = channel.clone();
        let err_list = errors.clone();
        let error_callback = move |err: cpal::Error| {
            let message = err.to_string();
            // 这两种 cpal 已经自己把流停了，不会再有数据。采样率变了设备还在（蓝牙耳机切到通话
            // 模式就会这样），前端会重开一次；设备没了就结束录音。其余的（如 Xrun）只是丢了一小段。
            let lost = match err.kind() {
                cpal::ErrorKind::DeviceNotAvailable => Some("disconnected"),
                cpal::ErrorKind::StreamInvalidated => Some("invalidated"),
                _ => None,
            };
            write_log_line(&format!("[native-capture] stream error: {message}"));
            if let Ok(mut list) = err_list.lock() {
                if list.len() < 20 {
                    list.push(message.clone());
                }
            }
            send_json(&err_channel, serde_json::json!({ "type": "error", "message": message }));
            if let Some(reason) = lost {
                send_lost(&err_channel, reason);
            }
        };

        let stream = match device.build_input_stream::<f32, _, _>(config, data_callback, error_callback, None) {
            Ok(stream) => stream,
            Err(e) => {
                // data_callback 已经随失败的 build 一起被 drop，tx 跟着没了，工作线程会自己收尾
                let _ = worker.join();
                return Err(format!("microphone {name}: failed to open input stream: {e}"));
            }
        };
        if let Err(e) = stream.play() {
            drop(stream);
            let _ = worker.join();
            return Err(format!("microphone {name}: failed to start input stream: {e}"));
        }

        let open_ms = t0.elapsed().as_millis() as u64;
        let is_default = default_uid.as_deref() == Some(uid.as_str());
        if !LOGGED_FIRST_START.swap(true, Ordering::Relaxed) {
            write_log_line("[native-capture] macOS native microphone capture in use (CoreAudio via cpal)");
        }
        write_log_line(&format!(
            "[native-capture] session {session_id} started device={name:?} uid={uid:?} default={is_default} rate={device_rate} channels={device_channels} permission={permission} open_ms={open_ms}"
        ));
        with_sessions(|sessions| sessions.insert(session_id, Session { stream, worker, counters, errors, opened_at, last_ack_ms }));

        Ok(NativeCaptureInfo {
            session_id,
            uid,
            name,
            is_default,
            device_sample_rate: device_rate,
            device_channels,
            open_ms,
        })
    }

    pub fn stop(session_id: u64) -> Option<NativeCaptureStats> {
        let session = with_sessions(|sessions| sessions.remove(&session_id))?;
        let Session { stream, worker, counters, errors, .. } = session;
        let _ = stream.pause();
        // drop 流 = 停掉 CoreAudio 回调，回调闭包（连同队列发送端）一起释放，工作线程收尾退出
        drop(stream);
        let totals = worker.join().unwrap_or_default();
        let first = counters.first_callback_ms_plus1.load(Ordering::Relaxed);
        let stats = NativeCaptureStats {
            callbacks: counters.callbacks.load(Ordering::Relaxed),
            dropped_callbacks: counters.dropped.load(Ordering::Relaxed),
            input_frames: counters.input_frames.load(Ordering::Relaxed),
            output_samples: totals.output_samples,
            first_callback_ms: (first > 0).then(|| first - 1),
            errors: errors.lock().map(|list| list.clone()).unwrap_or_default(),
            warnings: Vec::new(),
        };
        write_log_line(&format!(
            "[native-capture] session {session_id} stopped callbacks={} dropped={} input_frames={} output_samples={} first_callback_ms={:?} errors={}",
            stats.callbacks,
            stats.dropped_callbacks,
            stats.input_frames,
            stats.output_samples,
            stats.first_callback_ms,
            stats.errors.len()
        ));
        Some(stats)
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    use std::time::Duration;

    fn s(sec: f64) -> Duration {
        Duration::from_secs_f64(sec)
    }

    #[test]
    fn waiting_for_the_first_audio_is_not_a_failure() {
        // 系统授权框开着、用户还没点：没有数据，也不该关
        let mut watch = CaptureWatch::default();
        assert_eq!(watch.poll(s(120.0), s(0.0)), None);
    }

    #[test]
    fn audio_that_stops_is_reported_once() {
        let mut watch = CaptureWatch::default();
        watch.on_block(s(0.1));
        watch.on_block(s(5.0));
        assert_eq!(watch.poll(s(6.9), s(5.0)), None);
        assert_eq!(watch.poll(s(7.0), s(5.0)), Some(WatchEvent::Stalled));
        assert_eq!(watch.poll(s(7.3), s(5.0)), None);
    }

    #[test]
    fn a_page_that_keeps_acknowledging_is_never_cut_off() {
        let mut watch = CaptureWatch::default();
        for tenth in 1..3000 {
            let now = s(tenth as f64 / 10.0);
            watch.on_block(now);
            assert_eq!(watch.poll(now, now.saturating_sub(s(1.0))), None);
        }
    }

    #[test]
    fn a_page_that_stops_acknowledging_releases_the_microphone() {
        let mut watch = CaptureWatch::default();
        let mut fired = None;
        for tenth in 1..600 {
            let now = s(tenth as f64 / 10.0);
            watch.on_block(now);
            // 页面在第 10 秒没了
            if let Some(event) = watch.poll(now, now.min(s(10.0))) {
                assert!(fired.is_none(), "只该报一次");
                fired = Some((event, tenth));
            }
        }
        assert_eq!(fired, Some((WatchEvent::PageGone, 300)));
    }
}
