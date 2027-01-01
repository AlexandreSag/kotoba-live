//! FFmpeg / FFprobe integration: media probing, 16 kHz mono PCM extraction and
//! subtitle burn-in encoding.
//!
//! Binaries are discovered in this order:
//! 1. `KOTOBA_FFMPEG` / `KOTOBA_FFPROBE` environment overrides,
//! 2. next to the application executable (bundled sidecar, `bin/`, `resources/`),
//! 3. `PATH`.
//!
//! Subtitle burn-in writes the generated ASS file into a private temporary directory
//! and runs FFmpeg with that directory as working directory, so filter arguments never
//! need fragile path escaping (spaces, colons, quotes, non-ASCII paths all work).

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::Value;

use crate::error::{KotobaError, Result};
use crate::formats::write_ass;
use crate::settings::SubtitleStyle;
use crate::types::{ContentMode, MediaInfo, VideoContainer};

/// Resolved FFmpeg toolchain.
#[derive(Debug, Clone)]
pub struct Ffmpeg {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    version: String,
}

// Reap FFmpeg even when LID, ASR or the consumer exits early.
struct Decoder(Child);
impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Ffmpeg {
    /// Discover working FFmpeg and FFprobe binaries.
    pub fn discover() -> Result<Self> {
        let mut searched: Vec<String> = Vec::new();

        // 1. Explicit environment overrides.
        if let Ok(ff) = std::env::var("KOTOBA_FFMPEG") {
            let ffmpeg = PathBuf::from(&ff);
            let ffprobe = std::env::var("KOTOBA_FFPROBE")
                .map(PathBuf::from)
                .unwrap_or_else(|_| sibling_tool(&ffmpeg, "ffprobe"));
            if is_executable(&ffmpeg) && is_executable(&ffprobe) {
                return Self::from_binaries(ffmpeg, ffprobe);
            }
            searched.push(format!("KOTOBA_FFMPEG={ff}"));
        }

        // 2. Next to the application executable and common bundle folders.
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.to_path_buf());
                dirs.push(dir.join("bin"));
                dirs.push(dir.join("resources"));
                dirs.push(dir.join("ffmpeg"));
                // macOS .app bundle: Contents/MacOS/app → Contents/Resources
                if let Some(contents) = dir.parent() {
                    dirs.push(contents.join("Resources"));
                    dirs.push(contents.join("Resources").join("bin"));
                }
            }
        }
        for dir in &dirs {
            if let (Some(ffmpeg), Some(ffprobe)) =
                (find_tool(dir, "ffmpeg"), find_tool(dir, "ffprobe"))
            {
                return Self::from_binaries(ffmpeg, ffprobe);
            }
            searched.push(dir.display().to_string());
        }

        // 3. PATH.
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                if let (Some(ffmpeg), Some(ffprobe)) =
                    (find_tool(&dir, "ffmpeg"), find_tool(&dir, "ffprobe"))
                {
                    return Self::from_binaries(ffmpeg, ffprobe);
                }
            }
        }
        searched.push("PATH".into());
        Err(KotobaError::FfmpegMissing(searched.join(", ")))
    }

    /// Wrap explicit binary paths (used by tests and advanced configuration).
    pub fn with_binaries(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Result<Self> {
        Self::from_binaries(ffmpeg.into(), ffprobe.into())
    }

    fn from_binaries(ffmpeg: PathBuf, ffprobe: PathBuf) -> Result<Self> {
        let mut cmd = hidden_command(&ffmpeg);
        cmd.arg("-version");
        let output = cmd
            .output()
            .map_err(|e| KotobaError::FfmpegMissing(format!("{}: {e}", ffmpeg.display())))?;
        if !output.status.success() {
            return Err(KotobaError::FfmpegMissing(format!(
                "{} exited with {}",
                ffmpeg.display(),
                output.status
            )));
        }
        let version = String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("ffmpeg")
            .trim()
            .to_string();
        Ok(Self {
            ffmpeg,
            ffprobe,
            version,
        })
    }

    pub fn ffmpeg_path(&self) -> &Path {
        &self.ffmpeg
    }

    pub fn ffprobe_path(&self) -> &Path {
        &self.ffprobe
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// Probe a media file with FFprobe.
    pub fn probe(&self, path: &Path) -> Result<MediaInfo> {
        let mut cmd = hidden_command(&self.ffprobe);
        cmd.args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path);
        let output = cmd
            .output()
            .map_err(|e| KotobaError::Ffmpeg(format!("ffprobe failed to start: {e}")))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(KotobaError::Ffmpeg(format!("ffprobe: {}", err.trim())));
        }
        let root: Value = serde_json::from_slice(&output.stdout)?;
        let info = parse_probe(path, &root);
        if info.audio_codec.is_none() && !info.has_video {
            return Err(KotobaError::NoMedia(path.display().to_string()));
        }
        Ok(info)
    }

    /// Decode any audio/video file to mono 16 kHz float PCM using FFmpeg.
    /// `on_seconds` is called periodically with the decoded duration in seconds.
    pub fn decode_pcm(
        &self,
        path: &Path,
        cancel: Option<&AtomicBool>,
        mut on_seconds: impl FnMut(f32),
    ) -> Result<Vec<f32>> {
        let mut samples = Vec::new();
        let mut next = 8000;
        for block in self.pcm_blocks(path)? {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(KotobaError::Cancelled);
            }
            samples.extend(block?);
            if samples.len() >= next {
                on_seconds(samples.len() as f32 / 16000.);
                next = samples.len() + 8000;
            }
        }
        Ok(samples)
    }

    /// Pull 250 ms at a time. Pipe backpressure bounds audio memory.
    pub fn pcm_blocks(&self, path: &Path) -> Result<impl Iterator<Item = Result<Vec<f32>>>> {
        let mut cmd = hidden_command(&self.ffmpeg);
        cmd.args(["-hide_banner", "-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args([
                "-vn",
                "-sn",
                "-dn",
                "-map",
                "0:a:0?",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-f",
                "f32le",
                "-acodec",
                "pcm_f32le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        let child = cmd
            .spawn()
            .map_err(|e| KotobaError::Ffmpeg(format!("cannot start ffmpeg: {e}")))?;
        let mut decoder = Decoder(child);
        let mut stdout = BufReader::new(decoder.0.stdout.take().unwrap());
        let mut stderr = decoder.0.stderr.take().unwrap();
        let mut errors = Some(thread::spawn(move || {
            let mut prefix = Vec::new();
            let _ = stderr.by_ref().take(16384).read_to_end(&mut prefix);
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            String::from_utf8_lossy(&prefix).into_owned()
        }));
        let mut empty = true;
        let mut raw = Vec::with_capacity(16000);
        Ok(std::iter::from_fn(move || {
            errors.as_ref()?;
            raw.clear();
            if let Err(e) = stdout.by_ref().take(16000).read_to_end(&mut raw) {
                errors.take();
                return Some(Err(KotobaError::Ffmpeg(e.to_string())));
            }
            if !raw.len().is_multiple_of(4) {
                errors.take();
                return Some(Err(KotobaError::Ffmpeg("truncated PCM sample".into())));
            }
            if !raw.is_empty() {
                empty = false;
                return Some(Ok(raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| {
                        let v = f32::from_le_bytes(*b);
                        if v.is_finite() {
                            v.clamp(-1., 1.)
                        } else {
                            0.
                        }
                    })
                    .collect()));
            }
            let status = decoder.0.wait();
            let message = errors.take()?.join().unwrap_or_default();
            match status {
                Err(e) => Some(Err(KotobaError::Ffmpeg(e.to_string()))),
                Ok(s) if !s.success() => Some(Err(KotobaError::Ffmpeg(format!("{s}: {message}")))),
                _ if empty => Some(Err(KotobaError::NoMedia(
                    "no decodable audio stream".into(),
                ))),
                _ => None,
            }
        }))
    }

    /// Burn an ASS subtitle file into a video. Returns the path written.
    #[allow(clippy::too_many_arguments)]
    pub fn burn_subtitles(
        &self,
        input: &Path,
        output: &Path,
        transcript: &crate::types::Transcript,
        style: &SubtitleStyle,
        options: &BurnOptions,
        cancel: Option<Arc<AtomicBool>>,
        mut on_progress: impl FnMut(f32),
    ) -> Result<PathBuf> {
        let input_abs = std::fs::canonicalize(input).map_err(|e| {
            KotobaError::InvalidInput(format!("input file {}: {e}", input.display()))
        })?;
        let output_abs = if output.is_absolute() {
            output.to_path_buf()
        } else {
            std::env::current_dir()?.join(output)
        };
        if let Some(parent) = output_abs.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp_dir = std::env::temp_dir().join(format!("kotoba-burn-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir)?;
        let cleanup = |dir: &Path| {
            let _ = std::fs::remove_dir_all(dir);
        };
        if let Err(e) = write_ass(
            transcript,
            style,
            options.content_mode,
            &temp_dir.join("sub.ass"),
        ) {
            cleanup(&temp_dir);
            return Err(e);
        }

        let duration_ms = transcript.duration_ms.max(1);
        let mut cmd = hidden_command(&self.ffmpeg);
        cmd.current_dir(&temp_dir);
        cmd.args([
            "-y",
            "-hide_banner",
            "-nostdin",
            "-v",
            "error",
            "-nostats",
            "-progress",
            "pipe:1",
        ])
        .arg("-i")
        .arg(&input_abs)
        .args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", "ass=sub.ass"])
        .args(video_encode_args(options))
        .args(audio_encode_args(&options.container));

        match options.container {
            VideoContainer::Mp4 | VideoContainer::Mov => {
                cmd.args(["-movflags", "+faststart"]);
            }
            _ => {}
        }
        cmd.args(["-sn", "-dn"])
            .arg(&output_abs)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                cleanup(&temp_dir);
                return Err(KotobaError::Ffmpeg(format!("cannot start ffmpeg: {e}")));
            }
        };
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let stderr_handle = thread::spawn(move || {
            let mut s = String::new();
            let _ = BufReader::new(stderr).read_to_string(&mut s);
            s
        });
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let mut last_progress = 0f32;
        let mut cancelled = false;
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let trimmed = line.trim();
                    if let Some(value) = trimmed.strip_prefix("out_time_us=") {
                        if let Ok(us) = value.parse::<i64>() {
                            let p =
                                (us.max(0) as f32 / (duration_ms as f32 * 1000.0)).clamp(0.0, 1.0);
                            if p >= last_progress + 0.005 || p >= 1.0 {
                                last_progress = p;
                                on_progress(p);
                            }
                        }
                    }
                    if cancel
                        .as_ref()
                        .map(|c| c.load(Ordering::Relaxed))
                        .unwrap_or(false)
                    {
                        cancelled = true;
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if cancelled {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stderr_handle.join();
            let _ = std::fs::remove_file(&output_abs);
            cleanup(&temp_dir);
            return Err(KotobaError::Cancelled);
        }
        let status = child
            .wait()
            .map_err(|e| KotobaError::Ffmpeg(format!("waiting for ffmpeg: {e}")))?;
        let stderr_text = stderr_handle.join().unwrap_or_default();
        cleanup(&temp_dir);
        if !status.success() {
            let _ = std::fs::remove_file(&output_abs);
            return Err(KotobaError::Ffmpeg(format!(
                "ffmpeg: {}",
                stderr_text.trim()
            )));
        }
        on_progress(1.0);
        Ok(output_abs)
    }

    /// Check whether FFmpeg exposes an encoder by name (e.g. `h264_nvenc`).
    pub fn has_encoder(&self, name: &str) -> bool {
        let mut cmd = hidden_command(&self.ffmpeg);
        cmd.args(["-hide_banner", "-encoders"]);
        match cmd.output() {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|l| l.split_whitespace().nth(1) == Some(name)),
            Err(_) => false,
        }
    }
}

/// Options for burning subtitles into a video.
#[derive(Debug, Clone)]
pub struct BurnOptions {
    pub container: VideoContainer,
    /// Constant Rate Factor (lower = better quality, 18–24 recommended).
    pub crf: u8,
    /// x264 preset (`ultrafast` … `veryslow`).
    pub preset: String,
    pub content_mode: ContentMode,
    /// Optional hardware H.264 encoder (`h264_nvenc`, `h264_qsv`, `h264_amf`, `h264_videotoolbox`).
    pub hardware_encoder: Option<String>,
}

impl Default for BurnOptions {
    fn default() -> Self {
        Self {
            container: VideoContainer::Mp4,
            crf: 20,
            preset: "medium".into(),
            content_mode: ContentMode::Bilingual,
            hardware_encoder: None,
        }
    }
}

fn video_encode_args(options: &BurnOptions) -> Vec<String> {
    let crf = options.crf.clamp(12, 34);
    if options.container == VideoContainer::Webm {
        return vec![
            "-c:v".into(),
            "libvpx-vp9".into(),
            "-crf".into(),
            (crf + 10).to_string(),
            "-b:v".into(),
            "0".into(),
            "-row-mt".into(),
            "1".into(),
            "-deadline".into(),
            "good".into(),
            "-cpu-used".into(),
            "4".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ];
    }
    let hw = options.hardware_encoder.as_deref().filter(|e| {
        matches!(
            *e,
            "h264_nvenc" | "h264_qsv" | "h264_amf" | "h264_videotoolbox" | "libx264"
        )
    });
    let preset = match options.preset.as_str() {
        "ultrafast" | "superfast" | "veryfast" | "faster" | "fast" | "medium" | "slow"
        | "slower" | "veryslow" => options.preset.as_str(),
        _ => "medium",
    };
    match hw {
        Some("h264_nvenc") => vec![
            "-c:v".into(),
            "h264_nvenc".into(),
            // p4 keeps the same constant-quality output size as p5 while encoding
            // ~25 % faster on an RTX 3060; tune hq and an explicit zero bitrate
            // make NVENC use pure VBR constant quality (-cq).
            "-preset".into(),
            "p4".into(),
            "-tune".into(),
            "hq".into(),
            "-rc".into(),
            "vbr".into(),
            "-b:v".into(),
            "0".into(),
            "-cq".into(),
            crf.to_string(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ],
        Some("h264_qsv") => vec![
            "-c:v".into(),
            "h264_qsv".into(),
            "-global_quality".into(),
            crf.to_string(),
            "-pix_fmt".into(),
            "nv12".into(),
        ],
        Some("h264_amf") => vec![
            "-c:v".into(),
            "h264_amf".into(),
            "-quality".into(),
            "balanced".into(),
            "-qp_i".into(),
            crf.to_string(),
            "-qp_p".into(),
            crf.to_string(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ],
        Some("h264_videotoolbox") => vec![
            "-c:v".into(),
            "h264_videotoolbox".into(),
            "-q:v".into(),
            (100 - crf * 2).clamp(20, 90).to_string(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ],
        _ => vec![
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            preset.into(),
            "-crf".into(),
            crf.to_string(),
            "-pix_fmt".into(),
            "yuv420p".into(),
        ],
    }
}

fn audio_encode_args(container: &VideoContainer) -> Vec<String> {
    match container {
        VideoContainer::Webm => vec![
            "-c:a".into(),
            "libopus".into(),
            "-b:a".into(),
            "160k".into(),
        ],
        _ => vec!["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()],
    }
}

/// Parse the JSON produced by `ffprobe -print_format json -show_format -show_streams`.
pub fn parse_probe(path: &Path, root: &Value) -> MediaInfo {
    let format = root.get("format").cloned().unwrap_or(Value::Null);
    let streams = root
        .get("streams")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    let parse_duration = |v: &Value| -> Option<f64> {
        v.as_str()
            .and_then(|s| s.parse::<f64>().ok())
            .or_else(|| v.as_f64())
    };
    let mut duration_s = format
        .get("duration")
        .and_then(parse_duration)
        .unwrap_or(0.0);
    let mut has_video = false;
    let mut video_codec = None;
    let mut width = None;
    let mut height = None;
    let mut fps = None;
    let mut audio_codec = None;
    let mut sample_rate = None;
    let mut channels = None;
    for stream in &streams {
        match stream.get("codec_type").and_then(|v| v.as_str()) {
            Some("video") => {
                let attached = stream
                    .get("disposition")
                    .and_then(|d| d.get("attached_pic"))
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                if attached == 1 {
                    continue;
                }
                has_video = true;
                video_codec = stream
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                width = stream
                    .get("width")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32);
                height = stream
                    .get("height")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32);
                fps = stream
                    .get("avg_frame_rate")
                    .or_else(|| stream.get("r_frame_rate"))
                    .and_then(|v| v.as_str())
                    .and_then(parse_fraction);
                if duration_s <= 0.0 {
                    if let Some(d) = stream.get("duration").and_then(parse_duration) {
                        duration_s = d;
                    }
                }
            }
            Some("audio") if audio_codec.is_none() => {
                audio_codec = stream
                    .get("codec_name")
                    .and_then(|v| v.as_str())
                    .map(String::from);
                sample_rate = stream
                    .get("sample_rate")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<u32>().ok());
                channels = stream
                    .get("channels")
                    .and_then(|v| v.as_u64())
                    .map(|v| v as u32);
                if duration_s <= 0.0 {
                    if let Some(d) = stream.get("duration").and_then(parse_duration) {
                        duration_s = d;
                    }
                }
            }
            _ => {}
        }
    }
    let title = format
        .get("tags")
        .and_then(|t| t.get("title").or_else(|| t.get("TITLE")))
        .and_then(|v| v.as_str())
        .map(String::from)
        .filter(|s| !s.trim().is_empty());
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let format_name = format
        .get("format_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let bit_rate = format
        .get("bit_rate")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse::<u64>().ok());
    MediaInfo {
        path: path.to_string_lossy().to_string(),
        file_name,
        format: friendly_format(path, &format_name),
        duration_ms: (duration_s.max(0.0) * 1000.0).round() as u64,
        size_bytes,
        has_video,
        video_codec,
        width,
        height,
        fps,
        audio_codec,
        sample_rate,
        channels,
        bit_rate,
        title,
    }
}

/// Human-friendly container label: ffprobe reports e.g. `mov,mp4,m4a,3gp,3g2,mj2` for MP4
/// files, so prefer the file extension when it identifies the container unambiguously.
fn friendly_format(path: &Path, format_name: &str) -> String {
    let lower = format_name.to_lowercase();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let pick_ext = |default: &str| match ext.as_str() {
        "mp4" | "m4v" | "m4a" | "mov" | "3gp" => ext.to_uppercase(),
        _ => default.to_string(),
    };
    if lower.contains("mp4") || lower.contains("mov") {
        return pick_ext("MP4");
    }
    if lower.contains("matroska") || lower.contains("webm") {
        return if ext == "webm" {
            "WEBM".into()
        } else {
            "MKV".into()
        };
    }
    for (needle, label) in [
        ("mp3", "MP3"),
        ("wav", "WAV"),
        ("flac", "FLAC"),
        ("ogg", "OGG"),
        ("aac", "AAC"),
        ("avi", "AVI"),
        ("mpeg", "MPEG"),
    ] {
        if lower.contains(needle) {
            return label.into();
        }
    }
    let first = format_name.split(',').next().unwrap_or("");
    if first.is_empty() {
        "unknown".into()
    } else {
        first.to_uppercase()
    }
}

fn parse_fraction(s: &str) -> Option<f64> {
    if let Some((num, den)) = s.split_once('/') {
        let n: f64 = num.parse().ok()?;
        let d: f64 = den.parse().ok()?;
        if d > 0.0 && n > 0.0 {
            Some(n / d)
        } else {
            None
        }
    } else {
        s.parse::<f64>().ok().filter(|v| *v > 0.0)
    }
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_string()
    }
}

fn sibling_tool(ffmpeg: &Path, stem: &str) -> PathBuf {
    ffmpeg
        .parent()
        .map(|p| p.join(exe_name(stem)))
        .unwrap_or_else(|| PathBuf::from(exe_name(stem)))
}

fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn find_tool(dir: &Path, stem: &str) -> Option<PathBuf> {
    let exact = dir.join(exe_name(stem));
    if is_executable(&exact) {
        return Some(exact);
    }
    // Tauri sidecars may keep a target-triple suffix (ffmpeg-x86_64-unknown-linux-gnu).
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        let base = if cfg!(windows) {
            stem.to_ascii_lowercase() + "-"
        } else {
            stem.to_string() + "-"
        };
        let matches = if cfg!(windows) {
            lower.starts_with(&base) && lower.ends_with(".exe")
        } else {
            lower.starts_with(&base) && !lower.contains('.')
        };
        if matches && entry.path().is_file() {
            return Some(entry.path());
        }
    }
    None
}

/// Create a `Command` that never flashes a console window on Windows.
pub fn hidden_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(not(windows))]
    let _ = &mut cmd;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Read a child's stderr asynchronously (helper for callers that need it).
pub fn spawn_stderr_reader(child: &mut Child) -> Option<thread::JoinHandle<String>> {
    let stderr = child.stderr.take()?;
    Some(thread::spawn(move || {
        let mut s = String::new();
        let mut r = BufReader::new(stderr);
        let _ = r.read_to_string(&mut s);
        s
    }))
}

/// Sleep helper that never blocks cancellation for long (used by pipelines).
pub fn interruptible_sleep(cancel: Option<&AtomicBool>, total: Duration) {
    let step = Duration::from_millis(20);
    let mut elapsed = Duration::ZERO;
    while elapsed < total {
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            break;
        }
        let chunk = step.min(total - elapsed);
        thread::sleep(chunk);
        elapsed += chunk;
    }
}

/// Write bytes to a child's stdin ignoring broken pipes (kept for future piping helpers).
pub fn write_all_ignore(mut w: impl Write, data: &[u8]) {
    let _ = w.write_all(data);
    let _ = w.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fractional_frame_rates() {
        assert!((parse_fraction("30000/1001").unwrap() - 29.97003).abs() < 1e-3);
        assert_eq!(parse_fraction("25/1"), Some(25.0));
        assert_eq!(parse_fraction("0/0"), None);
        assert_eq!(parse_fraction("24"), Some(24.0));
        assert_eq!(parse_fraction("bad"), None);
    }

    #[test]
    fn parses_ffprobe_json() {
        let json: Value = serde_json::from_str(
            r#"{
              "streams": [
                {"codec_type":"video","codec_name":"h264","width":1920,"height":1080,"avg_frame_rate":"30000/1001","duration":"12.5","disposition":{"attached_pic":0}},
                {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2,"duration":"12.5"}
              ],
              "format": {"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"12.500000","bit_rate":"2500000","tags":{"title":"Demo"}}
            }"#,
        )
        .unwrap();
        let info = parse_probe(Path::new("demo.mp4"), &json);
        assert!(info.has_video);
        assert_eq!(info.width, Some(1920));
        assert_eq!(info.height, Some(1080));
        assert!((info.fps.unwrap() - 29.97).abs() < 0.01);
        assert_eq!(info.duration_ms, 12_500);
        assert_eq!(info.audio_codec.as_deref(), Some("aac"));
        assert_eq!(info.sample_rate, Some(48_000));
        assert_eq!(info.channels, Some(2));
        assert_eq!(info.title.as_deref(), Some("Demo"));
        assert_eq!(info.format, "MP4");
    }

    #[test]
    fn ignores_cover_art_as_video() {
        let json: Value = serde_json::from_str(
            r#"{
              "streams": [
                {"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
                {"codec_type":"audio","codec_name":"mp3","sample_rate":"44100","channels":2}
              ],
              "format": {"format_name":"mp3","duration":"3.0"}
            }"#,
        )
        .unwrap();
        let info = parse_probe(Path::new("song.mp3"), &json);
        assert!(!info.has_video);
        assert_eq!(info.audio_codec.as_deref(), Some("mp3"));
        assert_eq!(info.duration_ms, 3000);
    }

    #[test]
    fn discovers_ffmpeg_or_reports_clean_error() {
        match Ffmpeg::discover() {
            Ok(ff) => {
                assert!(ff.version().to_lowercase().contains("ffmpeg"));
                assert!(ff.has_encoder("libx264") || ff.has_encoder("mpeg4"));
            }
            Err(KotobaError::FfmpegMissing(_)) => {
                // Acceptable in minimal environments; discovery error must be descriptive.
            }
            Err(other) => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn hardware_encoder_selects_expected_codec_and_guards() {
        let args_for = |encoder: Option<&str>, container: VideoContainer| {
            video_encode_args(&BurnOptions {
                container,
                hardware_encoder: encoder.map(str::to_string),
                ..BurnOptions::default()
            })
        };
        let codec = |args: &[String]| {
            args.iter()
                .position(|a| a == "-c:v")
                .and_then(|i| args.get(i + 1))
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(codec(&args_for(None, VideoContainer::Mp4)), "libx264");
        assert_eq!(
            codec(&args_for(Some("h264_nvenc"), VideoContainer::Mp4)),
            "h264_nvenc"
        );
        assert_eq!(
            codec(&args_for(Some("h264_qsv"), VideoContainer::Mp4)),
            "h264_qsv"
        );
        assert_eq!(
            codec(&args_for(Some("h264_amf"), VideoContainer::Mp4)),
            "h264_amf"
        );
        assert_eq!(
            codec(&args_for(Some("h264_videotoolbox"), VideoContainer::Mp4)),
            "h264_videotoolbox"
        );
        // Unknown or unsafe encoder names never reach the FFmpeg command line.
        assert_eq!(
            codec(&args_for(Some("h264_evil; rm -rf /"), VideoContainer::Mp4)),
            "libx264"
        );
        // WebM always uses VP9 regardless of the hardware encoder preference.
        assert_eq!(
            codec(&args_for(Some("h264_nvenc"), VideoContainer::Webm)),
            "libvpx-vp9"
        );
        // NVENC carries its constant-quality rate control, fast preset and pixel format.
        let nvenc = args_for(Some("h264_nvenc"), VideoContainer::Mp4);
        assert!(nvenc.windows(2).any(|w| w[0] == "-preset" && w[1] == "p4"));
        assert!(nvenc.windows(2).any(|w| w[0] == "-rc" && w[1] == "vbr"));
        assert!(nvenc.windows(2).any(|w| w[0] == "-b:v" && w[1] == "0"));
        assert!(nvenc.windows(2).any(|w| w[0] == "-cq" && w[1] == "20"));
        assert!(nvenc.windows(2).any(|w| w[0] == "-tune" && w[1] == "hq"));
        assert!(nvenc
            .windows(2)
            .any(|w| w[0] == "-pix_fmt" && w[1] == "yuv420p"));
        // Hardware encoders fall back to x264 parameters when the preset is invalid.
        let fallback = video_encode_args(&BurnOptions {
            preset: "turbo; nope".into(),
            ..BurnOptions::default()
        });
        assert!(fallback
            .windows(2)
            .any(|w| w[0] == "-preset" && w[1] == "medium"));
    }
}
