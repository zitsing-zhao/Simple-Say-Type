//! Windows microphones for the capture engine: WASAPI shared mode through cpal.
//!
//! The microphone is always opened by its endpoint ID, also for "system default". cpal's own default
//! device would follow Windows to another microphone in the middle of a recording.

use super::engine::{Backend, Fault, Feed, OpenError, Opened, Registry, Sink, Timing};
use super::{NativeCaptureInfo, NativeCaptureStats, NativeInputDevice};
use crate::commands::audio_mute::{capture_endpoints_with_ids, CaptureEndpoint};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use tauri::ipc::{Channel, InvokeResponseBody};

// Disjoint namespaces: even a stale page stop, reload or eviction cannot
// address an opening or live recorder session.
pub(super) static RECORDER: Registry = Registry::new();

pub(crate) fn open_recorder(
    device_uid: Option<String>,
    stream: u64,
    listener: impl Fn(super::CaptureEvent) + Send + 'static,
) -> Result<NativeCaptureInfo, String> {
    RECORDER.start_recorder(
        Wasapi { target: Target::from_request(device_uid) },
        Box::new(listener),
        Box::new(move |pcm| crate::models::local_stream::feed_native(stream, pcm)),
        Timing::default(),
    )
}

pub(crate) fn stop_recorder(id: u64) -> Option<NativeCaptureStats> {
    RECORDER.stop(id)
}

static REGISTRY: Registry = Registry::new();

pub fn list_devices() -> Result<Vec<NativeInputDevice>, String> {
    #[cfg(sst_e2e)]
    if crate::e2e::enabled() {
        return Ok(vec![wav::device()]);
    }
    Ok(capture_endpoints_with_ids()?
        .into_iter()
        .filter(|(uid, _)| !uid.is_empty())
        .map(|(uid, endpoint)| NativeInputDevice {
            uid,
            name: endpoint.name,
            is_default: endpoint.is_default,
            is_virtual: endpoint.is_virtual,
        })
        .collect())
}

pub fn start(
    device_uid: Option<String>,
    channel: Channel<InvokeResponseBody>,
    feed: Option<Feed>,
) -> Result<NativeCaptureInfo, String> {
    REGISTRY.start(Wasapi { target: Target::from_request(device_uid) }, channel, feed, Timing::default())
}

pub fn stop(session_id: u64) -> Option<NativeCaptureStats> {
    REGISTRY.stop(session_id)
}

pub fn ack(session_id: u64) {
    REGISTRY.ack(session_id);
}

pub fn close_all(why: &str) {
    REGISTRY.close_all(why);
}

#[derive(Debug, PartialEq)]
enum Target {
    Default,
    /// Chosen by the user, or the default microphone this session already opened.
    Endpoint(String),
}

impl Target {
    fn from_request(uid: Option<String>) -> Self {
        match uid.as_deref().map(str::trim) {
            None | Some("") => Target::Default,
            Some(uid) => Target::Endpoint(uid.to_string()),
        }
    }

    /// Never falls back to another microphone when the one asked for is missing.
    fn find(&self, endpoints: Vec<(String, CaptureEndpoint)>) -> Result<(String, CaptureEndpoint), OpenError> {
        let wanted = |(uid, endpoint): &(String, CaptureEndpoint)| match self {
            Target::Default => endpoint.is_default && !uid.is_empty(),
            Target::Endpoint(target) => uid == target,
        };
        endpoints.into_iter().find(wanted).ok_or_else(|| {
            OpenError::Missing(match self {
                Target::Default => "no default microphone".into(),
                Target::Endpoint(uid) => format!("microphone {uid} is not available"),
            })
        })
    }
}

struct Wasapi {
    target: Target,
}

#[cfg(sst_e2e)]
mod wav;

impl Backend for Wasapi {
    #[cfg(not(sst_e2e))]
    type Stream = cpal::Stream;
    #[cfg(sst_e2e)]
    type Stream = Box<dyn std::any::Any>;

    fn open(&mut self, sink: Sink) -> Result<(Opened, Self::Stream), OpenError> {
        #[cfg(sst_e2e)]
        if crate::e2e::enabled() {
            let (opened, stream) = wav::from_env()?.open(sink)?;
            return Ok((opened, Box::new(stream)));
        }
        let (uid, endpoint) = self.target.find(capture_endpoints_with_ids().map_err(OpenError::Failed)?)?;
        let name = endpoint.name;
        let device = cpal::default_host()
            .device_by_id(&cpal::DeviceId::new(cpal::HostId::Wasapi, &uid))
            .ok_or_else(|| OpenError::Missing(format!("microphone {name} is not available")))?;
        let failed = |what: &str, e: cpal::Error| open_error(format!("microphone {name}: {what}: {e}"));
        // The mix format is the only one shared mode is sure to accept, and it leaves the device as
        // other programs set it.
        let format = device
            .default_input_config()
            .map_err(|e| failed("failed to read the input format", e))?;
        let (rate, channels) = (format.sample_rate(), format.channels());
        let config = cpal::StreamConfig { channels, sample_rate: rate, buffer_size: cpal::BufferSize::Default };
        let stream = build(&device, config, format.sample_format(), sink)
            .map_err(|e| failed("failed to open the input stream", e))?;
        stream.play().map_err(|e| failed("failed to start the input stream", e))?;
        self.target = Target::Endpoint(uid.clone());
        #[cfg(sst_e2e)]
        let stream: Self::Stream = Box::new(stream);
        Ok((Opened { uid, is_default: endpoint.is_default, rate, channels, name }, stream))
    }

    fn endpoint_present(&mut self) -> bool {
        #[cfg(sst_e2e)]
        if crate::e2e::enabled() {
            return true;
        }
        match capture_endpoints_with_ids() {
            Ok(endpoints) => self.target.find(endpoints).is_ok(),
            // Unknown: let reopening decide.
            Err(_) => true,
        }
    }
}

/// cpal has no error kind for "Windows denied the microphone", only the message with the code
/// (`E_ACCESSDENIED`). The code is not translated, the text before it is.
fn open_error(message: String) -> OpenError {
    let denied = ["(os error -2147024891)", "(os error 5)"].iter().any(|code| message.contains(code));
    if denied {
        OpenError::Denied(message)
    } else {
        OpenError::Failed(message)
    }
}

fn build(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: cpal::SampleFormat,
    sink: Sink,
) -> Result<cpal::Stream, cpal::Error> {
    use cpal::SampleFormat::*;
    match format {
        F32 => build_typed::<f32>(device, config, sink),
        F64 => build_typed::<f64>(device, config, sink),
        I16 => build_typed::<i16>(device, config, sink),
        I24 => build_typed::<cpal::I24>(device, config, sink),
        I32 => build_typed::<i32>(device, config, sink),
        U8 => build_typed::<u8>(device, config, sink),
        other => Err(cpal::Error::with_message(
            cpal::ErrorKind::UnsupportedConfig,
            format!("unsupported sample format {other}"),
        )),
    }
}

/// cpal ends the stream on every error of an endpoint opened by ID except these two.
fn classify(kind: cpal::ErrorKind) -> Fault {
    match kind {
        // WASAPI flagged a discontinuity: audio is missing.
        cpal::ErrorKind::Xrun => Fault::Gap,
        cpal::ErrorKind::RealtimeDenied => Fault::Notice,
        _ => Fault::Ended,
    }
}

fn build_typed<T>(device: &cpal::Device, config: cpal::StreamConfig, sink: Sink) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + Send + 'static,
    f32: cpal::FromSample<T>,
{
    let channels = config.channels as usize;
    let faults = sink.clone();
    device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| sink.audio(data, channels),
        move |error: cpal::Error| {
            faults.fault(classify(error.kind()), error.to_string());
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoints() -> Vec<(String, CaptureEndpoint)> {
        [("{usb}", "USB mic", false), ("{built-in}", "Built-in mic", true)]
            .into_iter()
            .map(|(uid, name, is_default)| {
                let endpoint = CaptureEndpoint {
                    name: name.into(),
                    enumerator: "USB".into(),
                    is_virtual: false,
                    is_default,
                    is_default_communications: false,
                };
                (uid.to_string(), endpoint)
            })
            .collect()
    }

    #[test]
    fn a_missing_chosen_microphone_is_an_error_not_the_default_one() {
        let gone = Target::from_request(Some("{gone}".into()));
        assert!(matches!(gone.find(endpoints()), Err(OpenError::Missing(_))));
        let chosen = Target::from_request(Some(" {usb} ".into()));
        assert_eq!(chosen.find(endpoints()).unwrap().0, "{usb}");
    }

    #[test]
    fn no_choice_means_the_system_default() {
        for request in [None, Some(String::new()), Some("  ".into())] {
            let target = Target::from_request(request);
            assert_eq!(target, Target::Default);
            assert_eq!(target.find(endpoints()).unwrap().0, "{built-in}");
        }
    }

    #[test]
    fn only_a_discontinuity_or_an_ended_stream_can_lose_audio() {
        assert_eq!(classify(cpal::ErrorKind::Xrun), Fault::Gap);
        assert_eq!(classify(cpal::ErrorKind::RealtimeDenied), Fault::Notice);
        assert_eq!(classify(cpal::ErrorKind::DeviceNotAvailable), Fault::Ended);
    }

    #[test]
    fn access_denied_is_recognized_in_any_language() {
        // The way cpal turns a Windows error into a message.
        let denied = std::io::Error::from_raw_os_error(0x8007_0005_u32 as i32).to_string();
        assert!(matches!(open_error(format!("microphone X: failed: {denied}")), OpenError::Denied(_)));
        assert!(matches!(open_error("microphone X: device in use".into()), OpenError::Failed(_)));
    }
}
