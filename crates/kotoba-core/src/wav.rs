//! Minimal streaming WAV writer (16-bit PCM) used to save live sessions so the
//! editor can replay them, plus a tiny reader for tests and fixtures.

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::error::Result;

/// Streaming mono/multi-channel 16-bit PCM WAV writer.
pub struct WavWriter {
    writer: BufWriter<File>,
    data_bytes: u32,
    sample_rate: u32,
    channels: u16,
    finalized: bool,
}

impl WavWriter {
    pub fn create(path: &Path, sample_rate: u32, channels: u16) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = File::create(path)?;
        let mut writer = BufWriter::new(file);
        write_header(&mut writer, sample_rate, channels, 0)?;
        Ok(Self {
            writer,
            data_bytes: 0,
            sample_rate,
            channels: channels.max(1),
            finalized: false,
        })
    }

    /// Append mono f32 samples in [-1, 1]. Values are clamped and converted to 16-bit PCM.
    pub fn push_samples(&mut self, samples: &[f32]) -> Result<()> {
        if self.finalized {
            return Ok(());
        }
        // Keep chunks modest to avoid large stack/heap spikes on long sessions.
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            let v = if s.is_finite() {
                s.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            let pcm = (v * 32767.0).round() as i16;
            bytes.extend_from_slice(&pcm.to_le_bytes());
        }
        self.writer.write_all(&bytes)?;
        self.data_bytes = self.data_bytes.saturating_add(bytes.len() as u32);
        Ok(())
    }

    /// Patch the RIFF/data sizes and flush the file.
    pub fn finalize(mut self) -> Result<()> {
        self.writer.flush()?;
        let file = self.writer.get_mut();
        file.seek(SeekFrom::Start(0))?;
        write_header(
            &mut self.writer,
            self.sample_rate,
            self.channels,
            self.data_bytes,
        )?;
        self.writer.flush()?;
        self.finalized = true;
        Ok(())
    }

    pub fn duration_ms(&self) -> u64 {
        let bytes_per_frame = 2u64 * self.channels as u64;
        let frames = self.data_bytes as u64 / bytes_per_frame.max(1);
        frames * 1000 / self.sample_rate.max(1) as u64
    }
}

fn write_header<W: Write>(
    w: &mut W,
    sample_rate: u32,
    channels: u16,
    data_bytes: u32,
) -> std::io::Result<()> {
    let channels = channels.max(1);
    let byte_rate = sample_rate * channels as u32 * 2;
    let block_align = channels * 2;
    w.write_all(b"RIFF")?;
    w.write_all(&(36u32.saturating_add(data_bytes)).to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&1u16.to_le_bytes())?; // PCM
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}

/// Write a complete mono 16 kHz WAV file from f32 samples.
pub fn write_mono_wav(path: &Path, samples: &[f32], sample_rate: u32) -> Result<()> {
    let mut w = WavWriter::create(path, sample_rate, 1)?;
    w.push_samples(samples)?;
    w.finalize()
}

/// Read a 16-bit PCM WAV file (mono or multi-channel) into mono f32 samples.
/// Handles extra chunks (LIST, fact, …) by scanning for `fmt ` and `data`.
pub fn read_wav_mono(path: &Path) -> Result<(Vec<f32>, u32)> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    parse_wav_mono(&bytes)
}

/// Parse WAV bytes into mono f32 samples and sample rate. Supports 16-bit PCM and 32-bit float.
pub fn parse_wav_mono(bytes: &[u8]) -> Result<(Vec<f32>, u32)> {
    let invalid =
        |msg: &str| crate::error::KotobaError::InvalidInput(format!("invalid WAV: {msg}"));
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(invalid("missing RIFF/WAVE header"));
    }
    let mut pos = 12usize;
    let mut channels = 1u16;
    let mut sample_rate = 16_000u32;
    let mut bits = 16u16;
    let mut format_tag = 1u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        let body = &bytes[body_start..body_end];
        if id == b"fmt " && body.len() >= 16 {
            format_tag = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]).max(1);
            sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
        } else if id == b"data" {
            data = Some(body);
        }
        pos = body_end + (size & 1);
    }
    let data = data.ok_or_else(|| invalid("missing data chunk"))?;
    let mut frames: Vec<f32> = Vec::new();
    let ch = channels as usize;
    match (format_tag, bits) {
        (1, 16) => {
            for frame in data.chunks_exact(ch * 2) {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let v = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
                    sum += v as f32 / 32768.0;
                }
                frames.push(sum / ch as f32);
            }
        }
        (3, 32) => {
            for frame in data.chunks_exact(ch * 4) {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let v = f32::from_le_bytes([
                        frame[c * 4],
                        frame[c * 4 + 1],
                        frame[c * 4 + 2],
                        frame[c * 4 + 3],
                    ]);
                    sum += v;
                }
                frames.push(sum / ch as f32);
            }
        }
        _ => {
            return Err(invalid(
                "unsupported WAV encoding (expected 16-bit PCM or 32-bit float)",
            ))
        }
    }
    Ok((frames, sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("audio.wav");
        let samples: Vec<f32> = (0..1600).map(|i| ((i as f32) * 0.01).sin() * 0.5).collect();
        write_mono_wav(&path, &samples, 16_000).unwrap();
        let (back, rate) = read_wav_mono(&path).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(back.len(), samples.len());
        for (a, b) in samples.iter().zip(&back) {
            assert!((a - b).abs() < 1e-3);
        }
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.len(), 44 + samples.len() as u64 * 2);
    }

    #[test]
    fn streaming_writer_tracks_duration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.wav");
        let mut w = WavWriter::create(&path, 16_000, 1).unwrap();
        for _ in 0..10 {
            w.push_samples(&vec![0.1f32; 1600]).unwrap();
        }
        assert_eq!(w.duration_ms(), 1000);
        w.finalize().unwrap();
        let (samples, rate) = read_wav_mono(&path).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(samples.len(), 16_000);
        assert!((samples[0] - 0.1).abs() < 1e-3);
    }

    #[test]
    fn handles_extra_chunks_and_float() {
        // Build a minimal 32-bit float stereo WAV with a LIST chunk before data.
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(b"abc\0");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&3u16.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&64000u32.to_le_bytes());
        bytes.extend_from_slice(&8u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        for (l, r) in [(1.0f32, 0.0f32), (0.0, 1.0)] {
            bytes.extend_from_slice(&l.to_le_bytes());
            bytes.extend_from_slice(&r.to_le_bytes());
        }
        let (samples, rate) = parse_wav_mono(&bytes).unwrap();
        assert_eq!(rate, 8000);
        assert_eq!(samples, vec![0.5, 0.5]);
    }
}
