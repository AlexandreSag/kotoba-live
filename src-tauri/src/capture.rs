//! Live audio capture: microphone and system audio through CPAL.
//!
//! * **Microphone** — default host input device (WASAPI on Windows, CoreAudio on macOS,
//!   PulseAudio/PipeWire on Linux).
//! * **System audio** — native loopback: WASAPI loopback on Windows, CoreAudio process
//!   tap/aggregate loopback on macOS (CPAL ≥ 0.18), and the default sink's monitor source
//!   through the PulseAudio host on Linux.
//! * **Test feeder** — when `KOTOBA_LIVE_TEST_AUDIO` points to a media file, audio is
//!   streamed from that file in real time (optionally at `KOTOBA_LIVE_TEST_SPEED`×).
//!   This enables deterministic end-to-end tests on headless CI machines.
//!
//! Every source is converted to mono 16 kHz `f32` by [`StreamResampler`] before reaching
//! the recognition worker.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    Error as CpalError, FromSample, HostId, Sample, SampleFormat, SizedSample,
    SupportedStreamConfig,
};
use kotoba_core::audio::Ffmpeg;
use kotoba_core::resampler::StreamResampler;
use kotoba_core::types::{AudioDeviceInfo, AudioSourceKind};

use crate::trace;
use serde::Serialize;

/// Messages sent from the capture thread to the recognition worker.
#[derive(Debug)]
pub enum CaptureMsg {
    /// 16 kHz mono PCM chunk.
    Audio(Vec<f32>),
    /// Fatal capture error (device lost, permission denied, …).
    Error(String),
}

/// Audio callbacks must never wait for the decoder. If it stalls, stop accepting
/// audio at the first gap and let the worker save the contiguous recording.
#[derive(Clone)]
pub struct CaptureSender {
    tx: mpsc::SyncSender<CaptureMsg>,
    overflow: Arc<AtomicBool>,
}

pub fn channel() -> (CaptureSender, mpsc::Receiver<CaptureMsg>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::sync_channel(4096);
    let overflow = Arc::new(AtomicBool::new(false));
    (
        CaptureSender {
            tx,
            overflow: overflow.clone(),
        },
        rx,
        overflow,
    )
}

impl CaptureSender {
    fn send(&self, msg: CaptureMsg) -> Result<(), ()> {
        if self.overflow.load(Ordering::Relaxed) {
            return Err(());
        }
        self.tx.try_send(msg).map_err(|err| {
            if matches!(err, mpsc::TrySendError::Full(_)) {
                self.overflow.store(true, Ordering::Relaxed);
            }
        })
    }
}

#[test]
fn overload_never_resumes_after_a_gap() {
    let (tx, rx, overflow) = channel();
    for _ in 0..4096 {
        assert!(tx.send(CaptureMsg::Audio(vec![0.])).is_ok());
    }
    assert!(tx.send(CaptureMsg::Audio(vec![1.])).is_err());
    assert!(overflow.load(Ordering::Relaxed));
    rx.recv().unwrap();
    assert!(tx.send(CaptureMsg::Audio(vec![2.])).is_err());
}

pub struct CaptureHandle {
    pub stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    /// Signal the capture thread to stop and wait for it to release the device.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceLists {
    pub microphones: Vec<AudioDeviceInfo>,
    pub system: Vec<AudioDeviceInfo>,
}

/// Enumerate microphone and system-audio devices. Never fails: unavailable backends
/// simply yield empty lists.
pub fn list_devices() -> DeviceLists {
    let mut lists = DeviceLists::default();
    // Microphones (default host).
    if let Ok(host) = default_host() {
        let default_name = host.default_input_device().map(|d| device_label(&d));
        if let Ok(devices) = host.input_devices() {
            for d in devices {
                if is_monitor(&d) {
                    continue;
                }
                let name = device_label(&d);
                if name.is_empty() || lists.microphones.iter().any(|x| x.name == name) {
                    continue;
                }
                let is_default = default_name.as_deref() == Some(name.as_str());
                lists.microphones.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    kind: AudioSourceKind::Microphone,
                });
            }
        }
        // Make sure the default device is first when present.
        lists
            .microphones
            .sort_by(|a, b| b.is_default.cmp(&a.is_default));
    }

    // System audio sources.
    let system = enumerate_system_sources();
    lists.system = system;
    lists
}

fn default_host() -> Result<cpal::Host, String> {
    #[cfg(target_os = "linux")]
    {
        cpal::host_from_id(HostId::PulseAudio)
            .map_err(|e| format!("PulseAudio host unavailable: {e}"))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(cpal::default_host())
    }
}

fn enumerate_system_sources() -> Vec<AudioDeviceInfo> {
    let mut out = Vec::new();
    let host = match default_host() {
        Ok(h) => h,
        Err(_) => return out,
    };
    #[cfg(target_os = "linux")]
    {
        if let Ok(devices) = host.input_devices() {
            for d in devices {
                if !is_monitor(&d) {
                    continue;
                }
                let name = device_label(&d);
                if name.is_empty() || out.iter().any(|x: &AudioDeviceInfo| x.name == name) {
                    continue;
                }
                let is_default = out.is_empty();
                out.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    kind: AudioSourceKind::System,
                });
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let default_name = host.default_output_device().map(|d| device_label(&d));
        if let Ok(devices) = host.output_devices() {
            for d in devices {
                let name = device_label(&d);
                if name.is_empty() || out.iter().any(|x: &AudioDeviceInfo| x.name == name) {
                    continue;
                }
                let is_default = default_name.as_deref() == Some(name.as_str());
                out.push(AudioDeviceInfo {
                    id: name.clone(),
                    name,
                    is_default,
                    kind: AudioSourceKind::System,
                });
            }
        }
        out.sort_by(|a, b| b.is_default.cmp(&a.is_default));
    }
    out
}

fn device_label<D: DeviceTrait>(device: &D) -> String {
    device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| device.to_string())
        .trim()
        .to_string()
}

fn is_monitor<D: DeviceTrait>(device: &D) -> bool {
    let text = format!("{} {:?}", device_label(device), device.description().ok()).to_lowercase();
    text.contains("monitor")
}

/// Start capturing from the requested source. Blocks until the stream is running
/// (or fails), then returns a handle that stops the capture thread when dropped.
pub fn start_capture(
    source: AudioSourceKind,
    device_name: Option<String>,
    tx: CaptureSender,
) -> Result<CaptureHandle, String> {
    // Deterministic test feeder for headless environments.
    if let Ok(path) = std::env::var("KOTOBA_LIVE_TEST_AUDIO") {
        if !path.trim().is_empty() {
            return start_test_feeder(path, tx);
        }
    }

    // Linux system audio: record the sink monitor directly over the PulseAudio
    // protocol with a 20 ms fragment. CPAL's PulseAudio host leaves the server
    // fragment at its ~2 s default (or drops audio with a tiny fixed buffer),
    // which delays every live caption by up to two seconds.
    #[cfg(target_os = "linux")]
    if source == AudioSourceKind::System {
        if let Ok(handle) = start_pulse_monitor(device_name.as_deref(), tx.clone()) {
            return Ok(handle);
        }
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let join = thread::Builder::new()
        .name("kotoba-capture".into())
        .spawn(move || run_capture_thread(source, device_name, tx, stop_thread, ready_tx))
        .map_err(|e| format!("cannot spawn capture thread: {e}"))?;
    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(CaptureHandle {
            stop,
            join: Some(join),
        }),
        Ok(Err(e)) => {
            let _ = join.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = join.join();
            Err("audio device did not start within 10 seconds".into())
        }
    }
}

/// Low-latency PulseAudio/PipeWire monitor capture (Linux system audio).
///
/// Returns `Err` when the requested device cannot be resolved or the server refuses
/// the stream, in which case the caller falls back to the CPAL path.
#[cfg(target_os = "linux")]
fn start_pulse_monitor(
    device_name: Option<&str>,
    tx: CaptureSender,
) -> Result<CaptureHandle, String> {
    use futures::executor::block_on;
    use pulseaudio::protocol::{self, ChannelMap, SampleFormat, SampleSpec};

    let client = pulseaudio::Client::from_env(c"kotoba-live")
        .map_err(|e| format!("connect to PulseAudio: {e}"))?;
    let server = block_on(client.server_info()).map_err(|e| format!("server info: {e}"))?;
    let sinks = block_on(client.list_sinks()).map_err(|e| format!("list sinks: {e}"))?;
    let sources = block_on(client.list_sources()).map_err(|e| format!("list sources: {e}"))?;
    let monitors: Vec<&protocol::SourceInfo> = sources
        .iter()
        .filter(|s| s.monitor_of_sink_index.is_some())
        .collect();
    if monitors.is_empty() {
        return Err("no PulseAudio/PipeWire monitor source found for system audio".into());
    }
    let source = if let Some(name) = device_name {
        let want = name.trim().to_lowercase();
        if want.is_empty() {
            default_monitor(&monitors, &sinks, &server)
        } else {
            match monitors.iter().find(|s| {
                let sname = s.name.to_string_lossy().to_lowercase();
                let desc = s
                    .description
                    .as_ref()
                    .map(|d| d.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                sname == want || desc == want || desc.contains(&want) || want.contains(&sname)
            }) {
                Some(s) => s,
                None => return Err(format!("system audio source '{name}' was not found")),
            }
        }
    } else {
        default_monitor(&monitors, &sinks, &server)
    };

    let rate = match source.sample_spec.sample_rate {
        8000..=192000 => source.sample_spec.sample_rate,
        _ => 48_000,
    };
    let channels: u8 = 2;
    let bytes_per_second = rate * channels as u32 * 2;
    let fragment_size = (bytes_per_second / 50).max(256); // 20 ms of s16 samples
    let params = protocol::RecordStreamParams {
        sample_spec: SampleSpec {
            format: SampleFormat::S16Le,
            channels,
            sample_rate: rate,
        },
        channel_map: ChannelMap::stereo(),
        source_index: Some(source.index),
        source_name: None,
        buffer_attr: protocol::stream::BufferAttr {
            max_length: u32::MAX,
            fragment_size,
            ..Default::default()
        },
        flags: protocol::stream::StreamFlags {
            start_corked: true,
            adjust_latency: true,
            ..Default::default()
        },
        ..Default::default()
    };

    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let resampler = Arc::new(Mutex::new(StreamResampler::new_to_target(rate)));
    let cap_total = Arc::new(Mutex::new(0usize));
    let join = thread::Builder::new()
        .name("kotoba-pulse-capture".into())
        .spawn(move || {
            let tx_cb = tx.clone();
            let resampler_cb = resampler.clone();
            let total_cb = cap_total.clone();
            let created = block_on(client.create_record_stream(params, move |buf: &[u8]| {
                if buf.len() < 4 {
                    return;
                }
                let mut mono: Vec<f32> = Vec::with_capacity(buf.len() / 4);
                for frame in buf.chunks_exact(4) {
                    let l = i16::from_le_bytes([frame[0], frame[1]]) as f32 / 32768.0;
                    let r = i16::from_le_bytes([frame[2], frame[3]]) as f32 / 32768.0;
                    mono.push((l + r) * 0.5);
                }
                if let Ok(mut r) = resampler_cb.lock() {
                    let out = r.process(&mono);
                    if !out.is_empty() {
                        if trace::enabled() {
                            if let Ok(mut total) = total_cb.lock() {
                                *total += out.len();
                                trace::event(
                                    "cap",
                                    serde_json::json!({
                                        "samples": out.len(),
                                        "total": *total,
                                    }),
                                );
                            }
                        }
                        let _ = tx_cb.send(CaptureMsg::Audio(out));
                    }
                }
            }));
            let stream = match created {
                Ok(stream) => stream,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("PulseAudio record stream: {e}")));
                    return;
                }
            };
            if let Err(e) = block_on(stream.uncork()) {
                let _ = ready_tx.send(Err(format!("PulseAudio uncork: {e}")));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            while !stop_thread.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(25));
            }
            drop(stream);
            drop(client);
        })
        .map_err(|e| format!("cannot spawn capture thread: {e}"))?;
    match ready_rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(())) => Ok(CaptureHandle {
            stop,
            join: Some(join),
        }),
        Ok(Err(e)) => {
            stop.store(true, Ordering::Relaxed);
            let _ = join.join();
            Err(e)
        }
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            let _ = join.join();
            Err("PulseAudio capture did not start within 10 seconds".into())
        }
    }
}

#[cfg(target_os = "linux")]
fn default_monitor<'a>(
    monitors: &[&'a pulseaudio::protocol::SourceInfo],
    sinks: &[pulseaudio::protocol::SinkInfo],
    server: &pulseaudio::protocol::ServerInfo,
) -> &'a pulseaudio::protocol::SourceInfo {
    let default_sink = server
        .default_sink_name
        .as_ref()
        .map(|n| n.to_string_lossy().to_string());
    let default_index = sinks
        .iter()
        .find(|s| Some(s.name.to_string_lossy().to_string()) == default_sink)
        .map(|s| s.index);
    default_index
        .and_then(|idx| {
            monitors
                .iter()
                .find(|s| s.monitor_of_sink_index == Some(idx))
                .copied()
        })
        .unwrap_or(monitors[0])
}

fn run_capture_thread(
    source: AudioSourceKind,
    device_name: Option<String>,
    tx: CaptureSender,
    stop: Arc<AtomicBool>,
    ready: mpsc::Sender<Result<(), String>>,
) {
    match build_and_play(source, device_name.as_deref(), tx.clone()) {
        Ok(stream) => {
            let _ = ready.send(Ok(()));
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(25));
            }
            // Dropping the stream releases the microphone / loopback device.
            drop(stream);
        }
        Err(e) => {
            let _ = ready.send(Err(e.clone()));
            let _ = tx.send(CaptureMsg::Error(e));
        }
    }
}

fn resolve_device(
    host: &cpal::Host,
    source: AudioSourceKind,
    device_name: Option<&str>,
) -> Result<(cpal::Device, SupportedStreamConfig), String> {
    match source {
        AudioSourceKind::Microphone => {
            let device = if let Some(name) = device_name {
                host.input_devices()
                    .map_err(|e| format!("cannot list input devices: {e}"))?
                    .find(|d| device_label(d) == name)
                    .ok_or_else(|| format!("microphone '{name}' was not found"))?
            } else {
                host.default_input_device()
                    .ok_or_else(|| "no microphone is available".to_string())?
            };
            let config = device
                .default_input_config()
                .map_err(|e| format!("microphone configuration: {e}"))?;
            Ok((device, config))
        }
        AudioSourceKind::System => {
            #[cfg(target_os = "linux")]
            {
                let mut monitors: Vec<cpal::Device> = host
                    .input_devices()
                    .map_err(|e| format!("cannot list PulseAudio sources: {e}"))?
                    .filter(is_monitor)
                    .collect();
                if monitors.is_empty() {
                    return Err(
                        "no PulseAudio/PipeWire monitor source found for system audio".into(),
                    );
                }
                // Prefer the first (default) monitor unless a specific device was requested.
                let device = if let Some(name) = device_name {
                    monitors
                        .iter()
                        .position(|d| device_label(d) == name)
                        .map(|i| monitors.swap_remove(i))
                        .ok_or_else(|| format!("system audio source '{name}' was not found"))?
                } else {
                    monitors.remove(0)
                };
                let config = device
                    .default_input_config()
                    .map_err(|e| format!("monitor configuration: {e}"))?;
                Ok((device, config))
            }
            #[cfg(not(target_os = "linux"))]
            {
                // WASAPI loopback and CoreAudio loopback both capture by creating an input
                // stream on an *output* device with its output configuration.
                let device = if let Some(name) = device_name {
                    host.output_devices()
                        .map_err(|e| format!("cannot list output devices: {e}"))?
                        .find(|d| device_label(d) == name)
                        .ok_or_else(|| format!("output device '{name}' was not found"))?
                } else {
                    host.default_output_device()
                        .ok_or_else(|| "no audio output device is available".to_string())?
                };
                let config = device
                    .default_output_config()
                    .map_err(|e| format!("output configuration: {e}"))?;
                Ok((device, config))
            }
        }
    }
}

fn build_and_play(
    source: AudioSourceKind,
    device_name: Option<&str>,
    tx: CaptureSender,
) -> Result<cpal::Stream, String> {
    let host = default_host()?;
    let (device, supported) = resolve_device(&host, source, device_name)?;
    let channels = supported.channels() as usize;
    let rate = supported.sample_rate();
    let format = supported.sample_format();
    ensure_supported_format(format)?;
    let config: cpal::StreamConfig = supported.into();
    let resampler = Arc::new(Mutex::new(StreamResampler::new_to_target(rate)));
    let attempt = build_stream_for_format(
        format,
        &device,
        &config,
        channels,
        resampler.clone(),
        tx.clone(),
    );
    let stream = attempt.map_err(|e| format!("cannot open audio stream: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("cannot start audio stream: {e}"))?;
    Ok(stream)
}

fn ensure_supported_format(format: SampleFormat) -> Result<(), String> {
    match format {
        SampleFormat::F32
        | SampleFormat::F64
        | SampleFormat::I16
        | SampleFormat::U16
        | SampleFormat::I32
        | SampleFormat::I8
        | SampleFormat::U8
        | SampleFormat::I64 => Ok(()),
        other => Err(format!("unsupported audio sample format: {other:?}")),
    }
}

fn make_err_fn(tx: CaptureSender) -> impl FnMut(CpalError) + Send + 'static {
    move |e: CpalError| {
        if is_transient_capture_error(e.kind()) {
            return;
        }
        let _ = tx.send(CaptureMsg::Error(format!("capture stream error: {e}")));
    }
}

fn build_stream_for_format(
    format: SampleFormat,
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    resampler: Arc<Mutex<StreamResampler>>,
    tx: CaptureSender,
) -> Result<cpal::Stream, cpal::Error> {
    let err_fn = make_err_fn(tx.clone());
    match format {
        SampleFormat::F32 => build_typed::<f32>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::F64 => build_typed::<f64>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::I16 => build_typed::<i16>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::U16 => build_typed::<u16>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::I32 => build_typed::<i32>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::I8 => build_typed::<i8>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::U8 => build_typed::<u8>(device, config, channels, resampler, tx, err_fn),
        SampleFormat::I64 => build_typed::<i64>(device, config, channels, resampler, tx, err_fn),
        _ => unreachable!("format checked by ensure_supported_format"),
    }
}

/// Errors that do not invalidate the capture stream.
///
/// * **Xrun** — WASAPI loopback reports `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY` whenever
///   playback starts, pauses, seeks or the shared audio engine wakes up; the stream keeps
///   delivering audio afterwards, so aborting the session on it (as 0.2.2 did) breaks
///   system-audio capture on Windows as soon as a video starts playing.
/// * **DeviceChanged** — CPAL rerouted the default endpoint and the stream follows it.
fn is_transient_capture_error(kind: cpal::ErrorKind) -> bool {
    matches!(kind, cpal::ErrorKind::Xrun | cpal::ErrorKind::DeviceChanged)
}

fn build_typed<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    resampler: Arc<Mutex<StreamResampler>>,
    tx: CaptureSender,
    err_fn: impl FnMut(CpalError) + Send + 'static,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = channels.max(1);
    let mut cap_total: usize = 0;
    device.build_input_stream::<T, _, _>(
        config.clone(),
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if data.is_empty() {
                return;
            }
            let mono: Vec<f32> = if channels == 1 {
                data.iter().map(|&s| f32::from_sample(s)).collect()
            } else {
                data.chunks_exact(channels)
                    .map(|frame| {
                        let sum: f32 = frame.iter().map(|&s| f32::from_sample(s)).sum();
                        sum / channels as f32
                    })
                    .collect()
            };
            if let Ok(mut r) = resampler.lock() {
                let out = r.process(&mono);
                if !out.is_empty() {
                    if trace::enabled() {
                        cap_total += out.len();
                        trace::event(
                            "cap",
                            serde_json::json!({ "samples": out.len(), "total": cap_total }),
                        );
                    }
                    let _ = tx.send(CaptureMsg::Audio(out));
                }
            }
        },
        err_fn,
        Some(Duration::from_secs(5)),
    )
}

/// Real-time playback of a media file through the capture pipeline (headless tests).
fn start_test_feeder(path: String, tx: CaptureSender) -> Result<CaptureHandle, String> {
    let ff = Ffmpeg::discover().map_err(|e| e.to_string())?;
    let pcm = ff
        .decode_pcm(Path::new(&path), None, |_| {})
        .map_err(|e| format!("test audio: {e}"))?;
    let speed: f32 = std::env::var("KOTOBA_LIVE_TEST_SPEED")
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .filter(|s| *s > 0.1 && *s <= 50.0)
        .unwrap_or(1.0);
    let loop_audio = std::env::var("KOTOBA_LIVE_TEST_LOOP")
        .map(|v| v == "1")
        .unwrap_or(false);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    let join = thread::Builder::new()
        .name("kotoba-test-feeder".into())
        .spawn(move || {
            const CHUNK: usize = 320; // 20 ms at 16 kHz
            let frame = Duration::from_millis(20);
            let mut next = Instant::now();
            'outer: loop {
                let mut offset = 0usize;
                while offset < pcm.len() {
                    if stop_thread.load(Ordering::Relaxed) {
                        break 'outer;
                    }
                    let end = (offset + CHUNK).min(pcm.len());
                    if tx
                        .send(CaptureMsg::Audio(pcm[offset..end].to_vec()))
                        .is_err()
                    {
                        break 'outer;
                    }
                    offset = end;
                    next += Duration::from_secs_f32(frame.as_secs_f32() / speed);
                    let now = Instant::now();
                    if next > now {
                        thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
                if !loop_audio {
                    break;
                }
            }
        })
        .map_err(|e| format!("cannot start test feeder: {e}"))?;
    Ok(CaptureHandle {
        stop,
        join: Some(join),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::ErrorKind;

    #[test]
    fn loopback_discontinuities_are_not_fatal() {
        assert!(is_transient_capture_error(ErrorKind::Xrun));
        assert!(is_transient_capture_error(ErrorKind::DeviceChanged));
        assert!(!is_transient_capture_error(ErrorKind::DeviceNotAvailable));
        assert!(!is_transient_capture_error(ErrorKind::StreamInvalidated));
        assert!(!is_transient_capture_error(ErrorKind::PermissionDenied));
    }
}
