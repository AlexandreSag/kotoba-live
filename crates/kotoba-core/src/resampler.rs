//! Streaming mono resampler used by live audio capture.
//!
//! Converts capture-device audio (44.1 / 48 kHz, etc.) into the 16 kHz mono signal
//! expected by TinyASR. Uses a band-limited windowed-sinc interpolator so downsampling
//! does not fold high frequencies into the speech band.

/// Target sample rate of the speech recognizer.
pub const TARGET_RATE: u32 = 16_000;

/// Number of input samples kept on each side of the interpolation center.
const HALF_TAPS: usize = 14;

/// Stateful mono resampler. Feed arbitrary chunk sizes with [`StreamResampler::process`];
/// output is returned as freshly allocated `Vec<f32>`. Call [`StreamResampler::finish`] at
/// the end of the stream to drain the filter tail.
#[derive(Clone)]
pub struct StreamResampler {
    in_rate: u32,
    out_rate: u32,
    /// Input samples advanced per output sample.
    step: f64,
    /// Low-pass cutoff relative to input Nyquist (1.0 = no bandwidth reduction).
    cutoff: f64,
    /// Pending input samples; `pos` is the fractional position of the next output sample.
    buf: Vec<f32>,
    pos: f64,
    finished: bool,
}

impl StreamResampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        let in_rate = in_rate.max(1);
        let out_rate = out_rate.max(1);
        let ratio = out_rate as f64 / in_rate as f64;
        let cutoff = ratio.min(1.0) * 0.96;
        Self {
            in_rate,
            out_rate,
            step: in_rate as f64 / out_rate as f64,
            cutoff,
            buf: vec![0.0; HALF_TAPS],
            pos: 0.0,
            finished: false,
        }
    }

    pub fn new_to_target(in_rate: u32) -> Self {
        Self::new(in_rate, TARGET_RATE)
    }

    pub fn in_rate(&self) -> u32 {
        self.in_rate
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate
    }

    /// Push a chunk of mono input samples and return the resampled output produced so far.
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.finished {
            return Vec::new();
        }
        self.buf
            .extend(input.iter().map(|&s| if s.is_finite() { s } else { 0.0 }));
        self.drain(false)
    }

    /// Flush the remaining samples at end of stream.
    pub fn finish(&mut self) -> Vec<f32> {
        if self.finished {
            return Vec::new();
        }
        // Zero-pad by the full window on the right so every pending output has support.
        self.buf.resize(self.buf.len() + HALF_TAPS * 2, 0.0);
        let out = self.drain(true);
        self.finished = true;
        out
    }

    fn drain(&mut self, flush: bool) -> Vec<f32> {
        let mut out = Vec::new();
        let len = self.buf.len() as f64;
        let limit = if flush {
            len - (HALF_TAPS as f64 + 1.0)
        } else {
            len - (HALF_TAPS as f64 + 1.0)
        };
        while self.pos <= limit && self.pos < len {
            out.push(self.interpolate(self.pos));
            self.pos += self.step;
        }
        // Drop consumed samples (keeping HALF_TAPS history before the next position).
        let keep_from = ((self.pos.floor() as isize) - (HALF_TAPS as isize) + 1).max(0) as usize;
        let drop = keep_from.min(self.buf.len());
        if drop > 0 {
            self.buf.drain(..drop);
            self.pos -= drop as f64;
            if self.pos < 0.0 {
                self.pos = 0.0;
            }
        }
        out
    }

    fn interpolate(&self, pos: f64) -> f32 {
        let center = pos.floor() as isize;
        let frac = pos - center as f64;
        let mut acc = 0.0f64;
        let mut norm = 0.0f64;
        // Window covers ceil(center-pos) ..= floor(center-pos) around pos.
        let k_min = -((HALF_TAPS as isize) - 1);
        let k_max = HALF_TAPS as isize;
        for k in k_min..=k_max {
            let idx = center + k;
            if idx < 0 || idx as usize >= self.buf.len() {
                continue;
            }
            let x = (k as f64) - frac; // distance from interpolation point in input samples
            let ax = x.abs();
            if ax >= HALF_TAPS as f64 {
                continue;
            }
            // Hann-windowed sinc, scaled by cutoff for anti-aliasing when downsampling.
            let window = 0.5 * (1.0 + (std::f64::consts::PI * x / HALF_TAPS as f64).cos());
            let arg = std::f64::consts::PI * self.cutoff * x;
            let sinc = if arg.abs() < 1e-9 {
                1.0
            } else {
                arg.sin() / arg
            };
            let w = self.cutoff * sinc * window;
            acc += w * self.buf[idx as usize] as f64;
            norm += w;
        }
        if norm.abs() > 1e-9 {
            (acc / norm) as f32
        } else {
            0.0
        }
    }
}

/// Downmix interleaved multi-channel samples to mono by averaging channels.
pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    let channels = channels.max(1);
    if channels == 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().sum();
            sum / channels as f32
        })
        .collect()
}

/// One-shot resampling helper (convenience for tests and short buffers).
pub fn resample_mono(input: &[f32], in_rate: u32, out_rate: u32) -> Vec<f32> {
    if in_rate == out_rate {
        return input.to_vec();
    }
    let mut r = StreamResampler::new(in_rate, out_rate);
    let mut out = r.process(input);
    out.extend(r.finish());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, seconds: f32) -> Vec<f32> {
        let n = (rate as f32 * seconds) as usize;
        (0..n)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    fn dominant_freq(samples: &[f32], rate: u32) -> f32 {
        // Count positive-going zero crossings over the middle of the signal.
        let start = samples.len() / 4;
        let end = samples.len() * 3 / 4;
        let mut crossings = 0usize;
        for i in (start + 1)..end {
            if samples[i - 1] <= 0.0 && samples[i] > 0.0 {
                crossings += 1;
            }
        }
        crossings as f32 * rate as f32 / (end - start) as f32
    }

    #[test]
    fn downsample_48k_to_16k_keeps_pitch_and_length() {
        let input = sine(440.0, 48_000, 1.0);
        let out = resample_mono(&input, 48_000, 16_000);
        let expected = 16_000;
        assert!(
            (out.len() as i64 - expected as i64).abs() < 64,
            "len {}",
            out.len()
        );
        let f = dominant_freq(&out[200..out.len() - 200], 16_000);
        assert!((f - 440.0).abs() < 12.0, "frequency {f}");
        let peak = out.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!((peak - 0.5).abs() < 0.08, "peak {peak}");
    }

    #[test]
    fn upsample_8k_to_16k() {
        let input = sine(300.0, 8_000, 1.0);
        let out = resample_mono(&input, 8_000, 16_000);
        assert!((out.len() as i64 - 16_000).abs() < 64);
        let f = dominant_freq(&out[400..out.len() - 400], 16_000);
        assert!((f - 300.0).abs() < 10.0, "frequency {f}");
    }

    #[test]
    fn streaming_equals_oneshot() {
        let input = sine(220.0, 44_100, 0.5);
        let one = resample_mono(&input, 44_100, 16_000);
        let mut r = StreamResampler::new(44_100, 16_000);
        let mut streamed = Vec::new();
        for chunk in input.chunks(441) {
            streamed.extend(r.process(chunk));
        }
        streamed.extend(r.finish());
        assert_eq!(one.len(), streamed.len());
        for (a, b) in one.iter().zip(&streamed) {
            assert!((a - b).abs() < 1e-6);
        }
        // approximately 8000 samples for 0.5 s
        assert!((streamed.len() as i64 - 8000).abs() < 64);
    }

    #[test]
    fn anti_aliasing_attenuates_high_frequencies() {
        // 11 kHz tone at 48 kHz is above the 8 kHz output Nyquist; it must be filtered out rather than alias.
        let input = sine(11_000.0, 48_000, 0.5);
        let out = resample_mono(&input, 48_000, 16_000);
        let mid = &out[500..out.len() - 500];
        let rms = (mid.iter().map(|v| v * v).sum::<f32>() / mid.len() as f32).sqrt();
        assert!(rms < 0.12, "aliased rms too high: {rms}");
    }

    #[test]
    fn downmix_averages_channels() {
        let stereo = [1.0f32, 0.0, 0.5, 0.5, -1.0, 1.0];
        assert_eq!(downmix_to_mono(&stereo, 2), vec![0.5, 0.5, 0.0]);
        assert_eq!(downmix_to_mono(&stereo[..3], 1), vec![1.0, 0.0, 0.5]);
    }
}
