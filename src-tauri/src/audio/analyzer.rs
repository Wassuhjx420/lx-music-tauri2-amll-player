//! Bounded, cancellable AutoMix analysis. This is CPU/blocking work: callers should
//! run `analyze_audio_source` on a worker, never on the audio render callback.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use rustfft::{num_complex::Complex, FftPlanner};
use symphonia::core::audio::{AudioBuffer, AudioBufferRef, Signal};
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::conv::FromSample;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::sample::Sample;
use symphonia::core::units::{Time, TimeBase};
use tokio::sync::Notify;

use crate::audio::automix_types::{
    CamelotKey, LoopUnit, MixEndingKind, SegmentAnalysis, SegmentKind,
};
use crate::audio::source::{open_audio_source_background, OpenedSource, StreamedMediaSource};
use crate::audio_proxy::AudioProxy;
use crate::http_bridge::ProxyConfig;
use crate::storage::db::SqliteDb;

pub const ANALYZER_VERSION: i64 = 7;
pub const ANALYSIS_SAMPLE_RATE: u32 = 22_050;
pub const ANALYSIS_WINDOW_SEC: f64 = 48.0;
const FFT_SIZE: usize = 1024;
const HOP_SIZE: usize = 512;
const MAX_CACHE_ENTRIES: usize = 64;
const MAX_VOCAL_SPANS: usize = 48;
const VOCAL_MERGE_GAP_SEC: f64 = 0.45;
const CANCELLED: &str = "audio analysis canceled";
const MAX_ANALYSIS_READ_BYTES: usize = 16 * 1024 * 1024;
const READ_BUDGET_EXCEEDED: &str = "audio analysis read budget exceeded";

struct AnalysisIoBudget {
    remaining: AtomicUsize,
    cancel: Arc<AtomicBool>,
}

impl AnalysisIoBudget {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Ordering::Acquire) {
            // Interrupted is retried by Symphonia, so use a terminal I/O error.
            Err(io::Error::new(io::ErrorKind::ConnectionAborted, CANCELLED))
        } else if self.remaining.load(Ordering::Relaxed) == 0 {
            Err(io::Error::other(READ_BUDGET_EXCEEDED))
        } else {
            Ok(())
        }
    }
}

/// The same cumulative budget covers probing, demuxer seeking and decoding.
/// Seeking never replenishes it, including backwards seeks and re-reads.
struct BoundedMediaSource {
    inner: Box<dyn MediaSource>,
    budget: Arc<AnalysisIoBudget>,
}

impl BoundedMediaSource {
    fn new(inner: Box<dyn MediaSource>, cancel: Arc<AtomicBool>, bytes: usize) -> Self {
        Self {
            inner,
            budget: Arc::new(AnalysisIoBudget {
                remaining: AtomicUsize::new(bytes),
                cancel,
            }),
        }
    }
}

impl Read for BoundedMediaSource {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        self.budget.check()?;
        if output.is_empty() {
            return Ok(0);
        }
        let limit = output
            .len()
            .min(self.budget.remaining.load(Ordering::Relaxed))
            .min(64 * 1024);
        let read = self.inner.read(&mut output[..limit])?;
        self.budget.remaining.fetch_sub(read, Ordering::Relaxed);
        check_cancel(&self.budget.cancel)
            .map_err(|error| io::Error::new(io::ErrorKind::ConnectionAborted, error))?;
        Ok(read)
    }
}

impl Seek for BoundedMediaSource {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.budget.check()?;
        let position = self.inner.seek(position)?;
        self.budget.check()?;
        Ok(position)
    }
}

impl MediaSource for BoundedMediaSource {
    fn is_seekable(&self) -> bool {
        self.inner.is_seekable()
    }

    fn byte_len(&self) -> Option<u64> {
        self.inner.byte_len()
    }
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err(CANCELLED.to_string())
    } else {
        Ok(())
    }
}

fn finite_time(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

// Decoders normally supply normalized PCM. Contain corrupt float samples before
// squaring/FFT so neither non-finite nor absurdly large samples poison a window.
fn finite_sample(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn median(mut values: Vec<f32>, fallback: f32) -> f32 {
    if values.is_empty() {
        return fallback;
    }
    values.sort_unstable_by(f32::total_cmp);
    let middle = values.len() / 2;
    if values.len() % 2 == 0 {
        (values[middle - 1] + values[middle]) * 0.5
    } else {
        values[middle]
    }
}

fn moving_average(values: &[f32], radius: usize) -> Vec<f32> {
    let mut output = Vec::with_capacity(values.len());
    let mut sum = 0.0_f64;
    let mut left = 0;
    let mut right = 0;
    for index in 0..values.len() {
        let next_right = (index + radius + 1).min(values.len());
        while right < next_right {
            sum += f64::from(values[right]);
            right += 1;
        }
        let next_left = index.saturating_sub(radius);
        while left < next_left {
            sum -= f64::from(values[left]);
            left += 1;
        }
        output.push((sum / (right - left) as f64) as f32);
    }
    output
}

fn box_sample(input: &[f32], center: usize, radius: usize, cancel: &AtomicBool) -> Option<f32> {
    let start = center.saturating_sub(radius);
    let end = center
        .saturating_add(radius)
        .saturating_add(1)
        .min(input.len());
    let mut sum = 0.0_f64;
    for chunk in input[start..end].chunks(4096) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        sum += chunk
            .iter()
            .map(|&sample| f64::from(finite_sample(sample)))
            .sum::<f64>();
    }
    Some((sum / (end - start) as f64) as f32)
}

fn resample_mono(input: &[f32], sample_rate: u32, cancel: &AtomicBool) -> Option<Vec<f32>> {
    if sample_rate == 0 || input.is_empty() {
        return None;
    }
    let ratio = f64::from(sample_rate) / f64::from(ANALYSIS_SAMPLE_RATE);
    // Integer duration arithmetic avoids losing a sample at exact boundaries
    // (e.g. 96,000 samples at 48 kHz must become exactly 44,100 samples).
    let count = ((input.len() as u128 * u128::from(ANALYSIS_SAMPLE_RATE)) / u128::from(sample_rate))
        .min((ANALYSIS_WINDOW_SEC * f64::from(ANALYSIS_SAMPLE_RATE)) as u128)
        as usize;
    let mut output = Vec::with_capacity(count);
    // A centered box is evaluated only at the two interpolation endpoints. This
    // avoids allocating another full-rate buffer (notably for 192 kHz files).
    let radius = if ratio > 1.5 {
        ((ratio * 0.5).floor() as usize).max(1)
    } else {
        0
    };
    for index in 0..count {
        if index % 256 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let position = index as f64 * ratio;
        let left = (position.floor() as usize).min(input.len() - 1);
        let right = (left + 1).min(input.len() - 1);
        let fraction = (position - left as f64) as f32;
        let (a, b) = if radius > 0 {
            (
                box_sample(input, left, radius, cancel)?,
                box_sample(input, right, radius, cancel)?,
            )
        } else {
            (finite_sample(input[left]), finite_sample(input[right]))
        };
        output.push(a + fraction * (b - a));
    }
    Some(output)
}

struct LoudnessBiquad {
    b: [f64; 3],
    a: [f64; 2],
    state: [f64; 2],
}

impl LoudnessBiquad {
    fn new(b: [f64; 3], a: [f64; 2]) -> Self {
        Self {
            b,
            a,
            state: [0.0; 2],
        }
    }

    fn process(&mut self, sample: f64) -> f64 {
        let output = self.b[0] * sample + self.state[0];
        self.state[0] = self.b[1] * sample - self.a[0] * output + self.state[1];
        self.state[1] = self.b[2] * sample - self.a[1] * output;
        output
    }
}

struct LoudnessChannel {
    shelf: LoudnessBiquad,
    high_pass: LoudnessBiquad,
    low_pass: LoudnessBiquad,
}

impl LoudnessChannel {
    fn new(sample_rate: u32) -> Self {
        let rate = f64::from(sample_rate);
        // Redesign BS.1770's +4 dB shelf and RLB at the original playback rate.
        // Keep unusual low-rate input stable if the shelf would exceed Nyquist.
        let k = (std::f64::consts::PI * 1681.974450955533_f64.min(rate * 0.45) / rate).tan();
        let q = 0.7071752369554196;
        let vh = 10.0_f64.powf(3.999843853973347 / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = LoudnessBiquad::new(
            [
                (vh + vb * k / q + k * k) / a0,
                2.0 * (k * k - vh) / a0,
                (vh - vb * k / q + k * k) / a0,
            ],
            [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        );
        let k = (std::f64::consts::PI * 38.13547087602444_f64.min(rate * 0.45) / rate).tan();
        let q = 0.5003270373238773;
        let a0 = 1.0 + k / q + k * k;
        let low_k = (std::f64::consts::PI * 200.0_f64.min(rate * 0.45) / rate).tan();
        let low_k2 = low_k * low_k;
        let low_a0 = 1.0 + std::f64::consts::SQRT_2 * low_k + low_k2;
        Self {
            shelf,
            // RLB uses the unity [1, -2, 1] numerator, as in BS.1770.
            high_pass: LoudnessBiquad::new(
                [1.0, -2.0, 1.0],
                [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
            ),
            // Independent second-order Butterworth low-pass at the playback
            // rate. Never filter a mono fold-down: anti-phase bass must survive.
            low_pass: LoudnessBiquad::new(
                [low_k2 / low_a0, 2.0 * low_k2 / low_a0, low_k2 / low_a0],
                [
                    2.0 * (low_k2 - 1.0) / low_a0,
                    (1.0 - std::f64::consts::SQRT_2 * low_k + low_k2) / low_a0,
                ],
            ),
        }
    }
}

struct LoudnessMetrics {
    integrated_lufs: f32,
    active_rms_db: f32,
    median_rms_db: f32,
    peak_linear: f32,
    energy_curve_db_10hz: Vec<f32>,
    low_band_rms_db: f32,
}

/// Streaming full-rate meter: filter each playback channel independently, then
/// sum powers (never amplitudes). Stereo is BS.1770 calibrated; extra channels
/// use equal power weights. Raw RMS uses the same total-channel-power reference.
struct LoudnessMeter {
    channels: Vec<LoudnessChannel>,
    hop: usize,
    hop_samples: usize,
    completed_hops: usize,
    raw_energy: f64,
    weighted_energy: f64,
    low_band_energy: f64,
    hop_powers: [f64; 4],
    absolute_blocks: Vec<f64>,
    active_energy: f64,
    active_samples: usize,
    active_low_band_energy: f64,
    active_low_band_samples: usize,
    active_levels: Vec<f32>,
    peak_linear: f32,
    energy_curve_db_10hz: Vec<f32>,
}

impl LoudnessMeter {
    fn new(sample_rate: u32, channels: usize) -> Self {
        Self {
            channels: (0..channels)
                .map(|_| LoudnessChannel::new(sample_rate))
                .collect(),
            hop: (sample_rate as usize / 10).max(1),
            hop_samples: 0,
            completed_hops: 0,
            raw_energy: 0.0,
            weighted_energy: 0.0,
            low_band_energy: 0.0,
            hop_powers: [0.0; 4],
            absolute_blocks: Vec::new(),
            active_energy: 0.0,
            active_samples: 0,
            active_low_band_energy: 0.0,
            active_low_band_samples: 0,
            active_levels: Vec::new(),
            peak_linear: 0.0,
            energy_curve_db_10hz: Vec::new(),
        }
    }

    // Also returns the mono proxy so decoded samples are converted only once.
    fn push_frame(&mut self, samples: impl Iterator<Item = f32>) -> f32 {
        let mut mono = 0.0;
        for (channel, sample) in self.channels.iter_mut().zip(samples) {
            let sample = finite_sample(sample);
            self.peak_linear = self.peak_linear.max(sample.abs());
            let sample = f64::from(sample);
            mono += sample;
            self.raw_energy += sample * sample;
            let weighted = channel.high_pass.process(channel.shelf.process(sample));
            self.weighted_energy += weighted * weighted;
            let low_band = channel.low_pass.process(sample);
            self.low_band_energy += low_band * low_band;
        }
        self.hop_samples += 1;
        if self.hop_samples == self.hop {
            self.finish_hop(true);
        }
        (mono / self.channels.len() as f64) as f32
    }

    fn finish_hop(&mut self, complete: bool) {
        let raw_db = 10.0
            * (self.raw_energy / self.hop_samples as f64)
                .max(1e-12)
                .log10();
        // Preserve absolute total-channel power before mono folding, including
        // silent and incomplete hops that do not enter the loudness gates.
        self.energy_curve_db_10hz
            .push(raw_db.clamp(-90.0, 0.0) as f32);
        if raw_db > -55.0 {
            self.active_energy += self.raw_energy;
            self.active_samples += self.hop_samples;
            self.active_levels.push(raw_db as f32);
        }
        let low_band_power = self.low_band_energy / self.hop_samples as f64;
        if low_band_power > 10.0_f64.powf(-55.0 / 10.0) {
            self.active_low_band_energy += self.low_band_energy;
            self.active_low_band_samples += self.hop_samples;
        }
        // Four complete 100ms hops form each 400ms block, with 75% overlap.
        // The incomplete tail contributes to RMS/peak, never to LUFS gates.
        if complete {
            self.hop_powers[self.completed_hops % 4] = self.weighted_energy;
            self.completed_hops += 1;
            if self.completed_hops >= 4 {
                let power = self.hop_powers.iter().sum::<f64>() / (4 * self.hop) as f64;
                if Self::lufs(power) > -70.0 {
                    self.absolute_blocks.push(power);
                }
            }
        }
        self.hop_samples = 0;
        self.raw_energy = 0.0;
        self.weighted_energy = 0.0;
        self.low_band_energy = 0.0;
    }

    fn lufs(power: f64) -> f64 {
        -0.691 + 10.0 * power.max(1e-12).log10()
    }

    fn finish(mut self, cancel: &AtomicBool) -> Option<LoudnessMetrics> {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        if self.hop_samples > 0 {
            self.finish_hop(false);
        }
        let integrated_lufs = if self.absolute_blocks.is_empty() {
            -70.0
        } else {
            let mean = self.absolute_blocks.iter().sum::<f64>() / self.absolute_blocks.len() as f64;
            let relative_gate = Self::lufs(mean) - 10.0;
            let mut sum = 0.0;
            let mut count = 0;
            for power in self.absolute_blocks {
                if Self::lufs(power) > relative_gate {
                    sum += power;
                    count += 1;
                }
            }
            if count > 0 {
                Self::lufs(sum / f64::from(count)).clamp(-70.0, 0.0) as f32
            } else {
                -70.0
            }
        };
        Some(LoudnessMetrics {
            integrated_lufs,
            active_rms_db: if self.active_samples > 0 {
                (10.0
                    * (self.active_energy / self.active_samples as f64)
                        .max(1e-12)
                        .log10()) as f32
            } else {
                -70.0
            },
            median_rms_db: median(self.active_levels, -60.0),
            peak_linear: self.peak_linear,
            energy_curve_db_10hz: self.energy_curve_db_10hz,
            low_band_rms_db: if self.active_low_band_samples > 0 {
                (10.0
                    * (self.active_low_band_energy / self.active_low_band_samples as f64)
                        .max(1e-12)
                        .log10())
                .clamp(-70.0, 0.0) as f32
            } else {
                -70.0
            },
        })
    }
}

fn measure_mono_loudness(
    pcm: &[f32],
    sample_rate: u32,
    cancel: &AtomicBool,
) -> Option<LoudnessMetrics> {
    let mut meter = LoudnessMeter::new(sample_rate, 1);
    for samples in pcm.chunks(4096) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        for &sample in samples {
            meter.push_frame(std::iter::once(sample));
        }
    }
    meter.finish(cancel)
}

#[cfg(test)]
fn compute_gated_loudness(pcm: &[f32], cancel: &AtomicBool) -> Option<(f32, f32, f32)> {
    let metrics = measure_mono_loudness(pcm, ANALYSIS_SAMPLE_RATE, cancel)?;
    Some((
        metrics.integrated_lufs,
        metrics.active_rms_db,
        metrics.peak_linear,
    ))
}

struct SpectralFeatures {
    rms_db: Vec<f32>,
    vocal: Vec<f32>,
    onset: Vec<f32>,
    low_onset: Vec<f32>,
    chroma: [f32; 12],
    frame_chromas: Vec<[f32; 12]>,
    band_powers: Vec<[f32; 4]>,
    drum: Vec<f32>,
    bass: Vec<f32>,
    vocal_activity: Vec<f32>,
    novelty_ratio: f64,
}

fn normalize_chroma(energy: &[f64; 12]) -> [f32; 12] {
    let norm = energy.iter().map(|value| value * value).sum::<f64>().sqrt();
    let mut chroma = [0.0; 12];
    if norm > 1e-12 {
        for (output, value) in chroma.iter_mut().zip(energy) {
            *output = (value / norm) as f32;
        }
    }
    chroma
}

fn activity_gate(power: f64) -> f32 {
    ((10.0 * power.max(1e-12).log10() + 60.0) / 40.0).clamp(0.0, 1.0) as f32
}

fn spectral_features(pcm: &[f32], cancel: &AtomicBool) -> Option<SpectralFeatures> {
    let frame_count = pcm.len().div_ceil(HOP_SIZE);
    let mut planner = FftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut buffer = vec![Complex::new(0.0, 0.0); FFT_SIZE];
    let mut scratch = vec![Complex::new(0.0, 0.0); fft.get_inplace_scratch_len()];
    let hann: Vec<f32> = (0..FFT_SIZE)
        .map(|index| {
            0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / (FFT_SIZE - 1) as f32).cos()
        })
        .collect();
    let mut previous_log = [0.0_f32; FFT_SIZE / 2 + 1];
    let mut chroma_energy = [0.0_f64; 12];
    let mut rms_db = Vec::with_capacity(frame_count);
    let mut vocal = Vec::with_capacity(frame_count);
    let mut onset = Vec::with_capacity(frame_count);
    let mut low_onset = Vec::with_capacity(frame_count);
    let mut frame_chromas = Vec::with_capacity(frame_count);
    let mut band_powers = Vec::with_capacity(frame_count);
    let mut drum = Vec::with_capacity(frame_count);
    let mut bass = Vec::with_capacity(frame_count);
    let mut vocal_activity = Vec::with_capacity(frame_count);
    let mut total_flux = 0.0_f64;
    let mut total_spectral_mass = 0.0_f64;
    let mut previous_rms = 0.0_f32;
    // Pitch mapping is invariant across the window; reuse it for global and
    // per-frame chroma rather than doing logarithms again for every FFT.
    let frequencies: [f64; FFT_SIZE / 2 + 1] =
        std::array::from_fn(|bin| bin as f64 * f64::from(ANALYSIS_SAMPLE_RATE) / FFT_SIZE as f64);
    let pitch_classes: [Option<usize>; FFT_SIZE / 2 + 1] = std::array::from_fn(|bin| {
        let frequency = frequencies[bin];
        (65.0..=2000.0).contains(&frequency).then(|| {
            let midi = 69.0 + 12.0 * (frequency / 440.0).log2();
            (midi.round() as i32).rem_euclid(12) as usize
        })
    });

    // Center frames at their reported timestamps, padding only the FFT at the
    // edges. RMS uses valid samples, so an abrupt EOF is not mistaken for a fade.
    for frame in 0..frame_count {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let center = frame * HOP_SIZE;
        let mut sum_squares = 0.0_f64;
        let mut sample_count = 0;
        let mut sample_peak = 0.0_f32;
        for index in 0..FFT_SIZE {
            let source_index = center as isize + index as isize - (FFT_SIZE / 2) as isize;
            let sample = if source_index >= 0 && (source_index as usize) < pcm.len() {
                let value = pcm[source_index as usize];
                sum_squares += f64::from(value) * f64::from(value);
                sample_count += 1;
                sample_peak = sample_peak.max(value.abs());
                value
            } else {
                0.0
            };
            buffer[index] = Complex::new(sample * hann[index], 0.0);
        }
        let rms = (sum_squares / sample_count.max(1) as f64).sqrt() as f32;
        rms_db.push(20.0 * rms.max(1e-7).log10());
        fft.process_with_scratch(&mut buffer, &mut scratch);

        let mut energy = 0.0_f64;
        let mut vocal_energy = 0.0_f64;
        let mut vocal_log_energy = 0.0_f64;
        let mut vocal_bins = 0;
        let mut harmonic_mid_energy = 0.0_f64;
        let mut harmonic_mid_log_energy = 0.0_f64;
        let mut harmonic_mid_bins = 0;
        let mut low_flux = 0.0_f32;
        let mut mid_flux = 0.0_f32;
        let mut spectral_mass = 0.0_f32;
        let mut full_flux = 0.0_f32;
        let mut upper_flux = 0.0_f32;
        let mut full_mass = 0.0_f32;
        let mut frame_chroma = [0.0_f64; 12];
        let mut bands = [0.0_f64; 4];
        for bin in 0..=FFT_SIZE / 2 {
            let frequency = frequencies[bin];
            let magnitude = buffer[bin].norm() * (2.0 / FFT_SIZE as f32);
            let power = f64::from(magnitude) * f64::from(magnitude);
            energy += power;
            if (300.0..=3500.0).contains(&frequency) {
                let log_power = power.max(1e-16).ln();
                harmonic_mid_energy += power;
                harmonic_mid_log_energy += log_power;
                harmonic_mid_bins += 1;
                if frequency <= 3400.0 {
                    vocal_energy += power;
                    vocal_log_energy += log_power;
                    vocal_bins += 1;
                }
            }
            let log_magnitude = (10.0 * magnitude).ln_1p();
            let flux = (log_magnitude - previous_log[bin]).max(0.0);
            previous_log[bin] = log_magnitude;
            if frequency >= 35.0 {
                full_flux += flux;
                full_mass += log_magnitude;
                let band = if frequency < 180.0 {
                    0
                } else if frequency < 800.0 {
                    1
                } else if frequency < 3500.0 {
                    2
                } else {
                    3
                };
                bands[band] += power;
                if frequency >= 180.0 {
                    upper_flux += flux;
                }
            }
            if (40.0..160.0).contains(&frequency) {
                low_flux += flux;
                spectral_mass += 1.4 * log_magnitude;
            } else if (160.0..=4000.0).contains(&frequency) {
                mid_flux += flux;
                spectral_mass += log_magnitude;
            }
            if let Some(pitch_class) = pitch_classes[bin] {
                chroma_energy[pitch_class] += power;
                frame_chroma[pitch_class] += power;
            }
        }
        let flatness = if vocal_energy > 1e-14 && vocal_bins > 0 {
            ((vocal_log_energy / vocal_bins as f64).exp() / (vocal_energy / vocal_bins as f64))
                .clamp(0.0, 1.0)
        } else {
            1.0
        };
        vocal.push(if energy > 1e-14 {
            ((vocal_energy / energy) * (1.0 - flatness)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        });
        let mid_tonality = if harmonic_mid_energy > 1e-14 && harmonic_mid_bins > 0 {
            1.0 - ((harmonic_mid_log_energy / harmonic_mid_bins as f64).exp()
                / (harmonic_mid_energy / harmonic_mid_bins as f64))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        vocal_activity.push(
            (harmonic_mid_energy / energy.max(1e-14)).clamp(0.0, 1.0) as f32
                * mid_tonality as f32
                * activity_gate(harmonic_mid_energy),
        );
        bass.push(
            (bands[0] / energy.max(1e-14)).clamp(0.0, 1.0).sqrt() as f32 * activity_gate(bands[0]),
        );
        let flux_fraction =
            ((0.7 * full_flux + 0.3 * upper_flux) / full_mass.max(1e-9) - 0.015).max(0.0);
        let sharpness = ((rms - previous_rms) / rms.max(1e-7)).clamp(0.0, 1.0);
        let crest = ((sample_peak / rms.max(1e-7) - 1.5) / 2.0).clamp(0.0, 1.0);
        // Relative flux alone magnifies quiet leakage. Require audible energy,
        // and weight sharp attacks above the slow motion of a sustained pad.
        drum.push(if frame >= 2 && frame + 2 < frame_count {
            (3.0 * flux_fraction).clamp(0.0, 1.0)
                * (0.5 + 0.35 * sharpness + 0.15 * crest)
                * activity_gate(f64::from(rms).powi(2))
        } else {
            0.0
        });
        previous_rms = rms;
        frame_chromas.push(frame_chroma.map(|value| value as f32));
        band_powers.push(bands.map(|value| value as f32));
        let flux = 1.4 * low_flux + mid_flux;
        onset.push(flux);
        low_onset.push(low_flux);
        // Exclude padded edges: they are artificial onsets on stationary tones.
        if frame >= 2 && frame + 2 < frame_count {
            total_flux += f64::from(flux);
            total_spectral_mass += f64::from(spectral_mass);
        }
    }
    Some(SpectralFeatures {
        rms_db: moving_average(&rms_db, 3),
        vocal: moving_average(&vocal, 11),
        onset,
        low_onset,
        chroma: normalize_chroma(&chroma_energy),
        frame_chromas,
        band_powers,
        drum,
        bass: moving_average(&bass, 2),
        vocal_activity: moving_average(&vocal_activity, 4),
        novelty_ratio: total_flux / total_spectral_mass.max(1e-12),
    })
}

fn estimate_tempo(
    onset: &[f32],
    novelty_ratio: f64,
    cancel: &AtomicBool,
) -> Option<(f32, f32, Vec<f32>)> {
    let fps = f64::from(ANALYSIS_SAMPLE_RATE) / HOP_SIZE as f64;
    let local_mean = moving_average(onset, (0.25 * fps).round() as usize);
    let whitened: Vec<f32> = onset
        .iter()
        .zip(local_mean)
        .map(|(&value, mean)| (value - mean).max(0.0))
        .collect();
    // Include the adjacent integer lags so interpolation can reach both ends
    // of the requested tempo interval (the endpoints are fractional frames).
    let min_lag = (fps * 60.0 / 195.0).floor() as usize;
    let max_lag = (fps * 60.0 / 65.0).ceil() as usize;
    let power = whitened
        .iter()
        .map(|&value| f64::from(value).powi(2))
        .sum::<f64>();
    // Normalization alone would promote tiny sinusoidal FFT leakage to a very
    // confident tempo. Require real spectral motion as well as periodicity.
    if novelty_ratio < 0.002 || power < 1e-10 || whitened.len() <= 2 * min_lag {
        return Some((0.0, 0.0, whitened));
    }
    let acf_len = (2 * max_lag + 2).min(whitened.len());
    let mut acf = vec![0.0_f64; acf_len];
    for lag in 1..acf_len {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut cross = 0.0_f64;
        let mut left_power = 0.0_f64;
        let mut right_power = 0.0_f64;
        for index in lag..whitened.len() {
            let left = f64::from(whitened[index - lag]);
            let right = f64::from(whitened[index]);
            cross += left * right;
            left_power += left * left;
            right_power += right * right;
        }
        acf[lag] = (cross / (left_power * right_power).sqrt().max(1e-12)).clamp(0.0, 1.0);
    }
    let last_lag = max_lag.min(acf_len - 2);
    if last_lag < min_lag {
        return Some((0.0, 0.0, whitened));
    }
    let mut best_lag = min_lag;
    let mut best_score = 0.0_f64;
    for lag in min_lag..=last_lag {
        let bpm = 60.0 * fps / lag as f64;
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.45).powi(2)).exp();
        let double = acf.get(2 * lag).copied().unwrap_or(0.0);
        let half_position = lag as f64 * 0.5;
        let half_index = half_position.floor() as usize;
        let half =
            acf[half_index] + half_position.fract() * (acf[half_index + 1] - acf[half_index]);
        let score = (acf[lag] + 0.35 * double + 0.25 * half) * prior;
        if score > best_score {
            best_score = score;
            best_lag = lag;
        }
    }
    let baseline = f64::from(median(
        acf[min_lag..=last_lag]
            .iter()
            .map(|&value| value as f32)
            .collect(),
        0.0,
    ));
    let peak = acf[best_lag];
    let confidence = ((peak - baseline) / (1.0 - baseline).max(1e-9)).clamp(0.0, 1.0) as f32;
    let curvature = acf[best_lag - 1] - 2.0 * peak + acf[best_lag + 1];
    let adjustment = if curvature < -1e-9 {
        (0.5 * (acf[best_lag - 1] - acf[best_lag + 1]) / curvature).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    let bpm = (60.0 * fps / (best_lag as f64 + adjustment)).clamp(65.0, 195.0) as f32;
    Some((
        if confidence >= 0.20 { bpm } else { 0.0 },
        confidence,
        whitened,
    ))
}

fn track_beats(onset: &[f32], bpm: f32, cancel: &AtomicBool) -> Option<Vec<usize>> {
    if onset.is_empty() || bpm <= 0.0 {
        return Some(Vec::new());
    }
    let fps = f64::from(ANALYSIS_SAMPLE_RATE) / HOP_SIZE as f64;
    let period = (60.0 / f64::from(bpm)) * fps;
    let min_dt = (0.5 * period).ceil().max(1.0) as usize;
    let max_dt = (2.0 * period).floor() as usize;
    let rms = (onset
        .iter()
        .map(|&value| f64::from(value).powi(2))
        .sum::<f64>()
        / onset.len() as f64)
        .sqrt();
    if rms < 1e-9 {
        return Some(Vec::new());
    }
    let penalties: Vec<f64> = (0..=max_dt)
        .map(|dt| {
            if dt >= min_dt {
                -100.0 * (dt as f64 / period).ln().powi(2)
            } else {
                f64::NEG_INFINITY
            }
        })
        .collect();
    let mut scores = vec![0.0_f64; onset.len()];
    let mut previous = vec![usize::MAX; onset.len()];
    for frame in 0..onset.len() {
        if frame % 64 == 0 && cancel.load(Ordering::Relaxed) {
            return None;
        }
        let mut best = 0.0;
        for dt in min_dt..=max_dt.min(frame) {
            let candidate = scores[frame - dt] + penalties[dt];
            if candidate > best {
                best = candidate;
                previous[frame] = frame - dt;
            }
        }
        scores[frame] = best + f64::from(onset[frame]) / rms;
    }
    let final_start = onset.len().saturating_sub(period.ceil() as usize);
    let mut end = final_start;
    for frame in final_start..scores.len() {
        if scores[frame] > scores[end] {
            end = frame;
        }
    }
    let mut beats = Vec::new();
    loop {
        beats.push(end);
        if previous[end] == usize::MAX {
            break;
        }
        end = previous[end];
    }
    beats.reverse();
    Some(beats)
}

/// Find the longest local run of at least eight observed beats. A sliding
/// start retains the valid suffix when a second missing beat is encountered.
fn find_tempo_steady_span(beats_sec: &[f64], bpm: f32) -> Option<(f64, f64)> {
    if beats_sec.len() < 8 || !bpm.is_finite() || bpm <= 0.0 {
        return None;
    }
    let period = 60.0 / f64::from(bpm);
    let mut start = 0;
    let mut missed_interval_end = None;
    let mut best: Option<(f64, f64)> = None;
    for index in 1..beats_sec.len() {
        let spacing = beats_sec[index] - beats_sec[index - 1];
        let valid =
            beats_sec[index - 1].is_finite() && beats_sec[index].is_finite() && spacing > 0.0;
        if valid && (spacing - period).abs() <= 0.025 + 1e-9 {
            // Ordinary beat interval.
        } else if valid && (spacing - 2.0 * period).abs() <= 0.025 + 1e-9 {
            if let Some(previous_end) = missed_interval_end {
                start = previous_end;
            }
            missed_interval_end = Some(index);
        } else {
            start = index;
            missed_interval_end = None;
        }
        if index + 1 - start >= 8 {
            let candidate = (beats_sec[start], beats_sec[index]);
            if best.is_none_or(|(left, right)| candidate.1 - candidate.0 > right - left) {
                best = Some(candidate);
            }
        }
    }
    best
}

fn estimate_key(chroma: &[f32; 12]) -> Option<CamelotKey> {
    const MAJOR: [f64; 12] = [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ];
    const MINOR: [f64; 12] = [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ];
    const MAJOR_CAMELOT: [u8; 12] = [8, 3, 10, 5, 12, 7, 2, 9, 4, 11, 6, 1];
    const MINOR_CAMELOT: [u8; 12] = [5, 12, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];
    let mean = chroma.iter().map(|&value| f64::from(value)).sum::<f64>() / 12.0;
    let variance = chroma
        .iter()
        .map(|&value| (f64::from(value) - mean).powi(2))
        .sum::<f64>();
    if variance < 1e-12 {
        return None;
    }
    let mut best = 0.35;
    let mut key = None;
    for (is_major, profile, mapping) in
        [(true, MAJOR, MAJOR_CAMELOT), (false, MINOR, MINOR_CAMELOT)]
    {
        let profile_mean = profile.iter().sum::<f64>() / 12.0;
        let profile_variance = profile
            .iter()
            .map(|value| (value - profile_mean).powi(2))
            .sum::<f64>();
        for (tonic, &number) in mapping.iter().enumerate() {
            let covariance = (0..12)
                .map(|pitch| {
                    (f64::from(chroma[pitch]) - mean)
                        * (profile[(pitch + 12 - tonic) % 12] - profile_mean)
                })
                .sum::<f64>();
            let correlation = covariance / (variance * profile_variance).sqrt();
            if correlation >= best {
                best = correlation;
                key = Some(CamelotKey { number, is_major });
            }
        }
    }
    key
}

fn energy_curve(pcm: &[f32], cancel: &AtomicBool) -> Option<Vec<f32>> {
    let mut curve = Vec::with_capacity(pcm.len().div_ceil(ANALYSIS_SAMPLE_RATE as usize / 10));
    let mut peak = 0.0_f32;
    for chunk in pcm.chunks(ANALYSIS_SAMPLE_RATE as usize / 10) {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let rms = (chunk
            .iter()
            .map(|&value| f64::from(value).powi(2))
            .sum::<f64>()
            / chunk.len() as f64)
            .sqrt() as f32;
        peak = peak.max(rms);
        curve.push(rms);
    }
    for value in &mut curve {
        *value = if peak > 1e-7 {
            (*value / peak).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    Some(curve)
}

fn activity_curve_10hz(values: &[f32], count: usize, retain_peaks: bool) -> Vec<f32> {
    let mut output = vec![0.0_f32; count];
    let mut counts = vec![0_usize; count];
    if count == 0 {
        return output;
    }
    for (frame, &value) in values.iter().enumerate() {
        let index = (frame * HOP_SIZE * 10 / ANALYSIS_SAMPLE_RATE as usize).min(count - 1);
        if retain_peaks {
            output[index] = output[index].max(value);
        } else {
            output[index] += value;
        }
        counts[index] += 1;
    }
    for (value, frames) in output.iter_mut().zip(counts) {
        if frames == 0 {
            // Original-rate meters can contain one extra partial hop after
            // integer resampling. Extend the final spectral value to that hop.
            *value = values.last().copied().unwrap_or(0.0);
        } else if !retain_peaks {
            *value /= frames as f32;
        }
        *value = value.clamp(0.0, 1.0);
    }
    output
}

struct HarmonicBlock {
    start_sec: f64,
    chroma: [f32; 12],
    band_db: [f32; 4],
    is_four_bar_start: bool,
}

fn summarize_spectrum(
    features: &SpectralFeatures,
    start: usize,
    end: usize,
) -> ([f32; 12], [f32; 4]) {
    // Padding at the window edges spreads stationary tones across bands. Omit
    // those FFTs from structural summaries, just as tempo excludes edge onsets.
    let end = end.min(features.frame_chromas.len().saturating_sub(2));
    let start = start.max(2).min(end);
    let mut chroma = [0.0_f64; 12];
    let mut bands = [0.0_f64; 4];
    for frame in start..end {
        for (sum, &power) in chroma.iter_mut().zip(&features.frame_chromas[frame]) {
            *sum += f64::from(power);
        }
        for (sum, &power) in bands.iter_mut().zip(&features.band_powers[frame]) {
            *sum += f64::from(power);
        }
    }
    let count = (end - start).max(1) as f64;
    (
        normalize_chroma(&chroma),
        bands.map(|power| (10.0 * (power / count).max(1e-12).log10()).clamp(-90.0, 0.0) as f32),
    )
}

fn bar_features(
    features: &SpectralFeatures,
    beats_sec: &[f64],
    bpm_confidence: f32,
    downbeat_phase: usize,
    window_offset_sec: f64,
    window_duration_sec: f64,
    cancel: &AtomicBool,
) -> Option<Vec<HarmonicBlock>> {
    // Preserve the leading/trailing partial bars as well as complete bars.
    let mut starts = vec![(0.0, false)];
    if beats_sec.len() >= 4 && bpm_confidence >= 0.35 {
        for (index, &beat) in beats_sec.iter().enumerate() {
            if index % 4 != downbeat_phase {
                continue;
            }
            let time = beat - window_offset_sec;
            let four_bar_start = index % 16 == downbeat_phase;
            if time.abs() < 1e-9 {
                starts[0].1 = four_bar_start;
            } else if time.is_finite()
                && time > starts.last().unwrap().0 + 1e-9
                && time < window_duration_sec - 1e-9
            {
                starts.push((time, four_bar_start));
            }
        }
    } else {
        let mut time = 2.0;
        while time < window_duration_sec - 1e-9 {
            starts.push((time, false));
            time += 2.0;
        }
    }
    let fps = f64::from(ANALYSIS_SAMPLE_RATE) / HOP_SIZE as f64;
    let mut blocks = Vec::with_capacity(starts.len());
    for (index, &(start, is_four_bar_start)) in starts.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let end = starts
            .get(index + 1)
            .map_or(window_duration_sec, |next| next.0);
        let (chroma, band_db) = summarize_spectrum(
            features,
            (start * fps).ceil() as usize,
            (end * fps).ceil() as usize,
        );
        blocks.push(HarmonicBlock {
            start_sec: window_offset_sec + start,
            chroma,
            band_db,
            is_four_bar_start,
        });
    }
    Some(blocks)
}

fn spectral_difference(
    left_chroma: &[f32; 12],
    right_chroma: &[f32; 12],
    left_bands: &[f32; 4],
    right_bands: &[f32; 4],
) -> f32 {
    let harmonic = if left_chroma
        .iter()
        .chain(right_chroma)
        .all(|&value| value == 0.0)
    {
        0.0
    } else {
        1.0 - left_chroma
            .iter()
            .zip(right_chroma)
            .map(|(left, right)| left * right)
            .sum::<f32>()
            .clamp(0.0, 1.0)
    };
    let differences: [f32; 4] = std::array::from_fn(|index| {
        ((left_bands[index].max(-60.0) - right_bands[index].max(-60.0)).abs() / 18.0).min(1.0)
    });
    let band_novelty = 0.5
        * (differences.iter().sum::<f32>() / 4.0
            + differences.iter().copied().fold(0.0_f32, f32::max));
    0.6 * harmonic + 0.4 * band_novelty
}

fn mean_bar_context(blocks: &[HarmonicBlock]) -> ([f32; 12], [f32; 4]) {
    let mut chroma = [0.0_f64; 12];
    let mut bands = [0.0_f32; 4];
    for block in blocks {
        for (sum, &value) in chroma.iter_mut().zip(&block.chroma) {
            *sum += f64::from(value);
        }
        for (sum, &value) in bands.iter_mut().zip(&block.band_db) {
            *sum += value;
        }
    }
    let count = blocks.len().max(1) as f32;
    (normalize_chroma(&chroma), bands.map(|sum| sum / count))
}

fn detect_phrase_boundaries(
    features: &SpectralFeatures,
    blocks: &[HarmonicBlock],
    reliable_beats: bool,
    window_offset_sec: f64,
    window_duration_sec: f64,
    cancel: &AtomicBool,
) -> Option<Vec<f64>> {
    let mut novelty = vec![0.0_f32; blocks.len()];
    for index in 1..blocks.len() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        // Two-bar contexts suppress ordinary alternating chords. Adjacent-bar
        // contrast keeps a section change centered on its actual boundary.
        let (left_chroma, left_bands) = mean_bar_context(&blocks[index.saturating_sub(2)..index]);
        let (right_chroma, right_bands) =
            mean_bar_context(&blocks[index..(index + 2).min(blocks.len())]);
        let context = spectral_difference(&left_chroma, &right_chroma, &left_bands, &right_bands);
        let adjacent = spectral_difference(
            &blocks[index - 1].chroma,
            &blocks[index].chroma,
            &blocks[index - 1].band_db,
            &blocks[index].band_db,
        );
        novelty[index] = 0.65 * context + 0.35 * adjacent;
        if blocks[index].is_four_bar_start {
            novelty[index] *= 1.1;
        }
    }
    let threshold = 0.14_f32.max(1.5 * median(novelty.clone(), 0.0));
    let mut candidates = Vec::new();
    for index in 1..blocks.len() {
        let score = novelty[index];
        if score >= threshold
            && score >= novelty[index - 1]
            && score > novelty.get(index + 1).copied().unwrap_or(0.0)
        {
            candidates.push((blocks[index].start_sec, score));
        }
    }
    let frame_sec = HOP_SIZE as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
    if !reliable_beats {
        // The 2s blocks nominate a change; refine it using cached spectra on
        // either side of each local peak, without introducing a second FFT.
        let radius = (0.5 / frame_sec).round() as usize;
        let search = (2.0 / frame_sec).ceil() as usize;
        for (time, _) in &mut candidates {
            let center = ((*time - window_offset_sec) / frame_sec).round() as usize;
            let first = center.saturating_sub(search).max(radius);
            let last = (center + search).min(features.frame_chromas.len().saturating_sub(radius));
            let mut best_score = -1.0_f32;
            for frame in first..=last {
                if frame % 32 == 0 && cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let (left_chroma, left_bands) = summarize_spectrum(features, frame - radius, frame);
                let (right_chroma, right_bands) =
                    summarize_spectrum(features, frame, frame + radius);
                let score =
                    spectral_difference(&left_chroma, &right_chroma, &left_bands, &right_bands);
                if score > best_score {
                    best_score = score;
                    *time = window_offset_sec + frame as f64 * frame_sec;
                }
            }
        }
    }
    candidates.sort_unstable_by(|left, right| right.1.total_cmp(&left.1));
    let min_spacing = if reliable_beats && blocks.len() > 1 {
        (1.5 * window_duration_sec / blocks.len() as f64).max(1.0)
    } else {
        2.0
    };
    let window_end = window_offset_sec + window_duration_sec;
    let mut boundaries: Vec<f64> = Vec::new();
    for (time, _) in candidates {
        if time.is_finite()
            && time > window_offset_sec
            && time < window_end
            && boundaries
                .iter()
                .all(|previous| (time - previous).abs() >= min_spacing)
        {
            boundaries.push(time);
        }
    }
    boundaries.sort_unstable_by(f64::total_cmp);
    Some(boundaries)
}

fn classify_ending(
    kind: SegmentKind,
    features: &SpectralFeatures,
    median_rms_db: f32,
    boundary_sec: f64,
    boundary_energy_rel_db: f32,
) -> MixEndingKind {
    if kind == SegmentKind::Intro || median_rms_db <= -50.0 || features.rms_db.is_empty() {
        return MixEndingKind::Unknown;
    }
    let frame_sec = HOP_SIZE as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
    let end = ((boundary_sec / frame_sec).round() as usize).min(features.rms_db.len() - 1);
    let mut start = end;
    let mut later_peak = features.rms_db[end];
    for index in (0..=end).rev() {
        let level = features.rms_db[index];
        // A significant rebound interrupts the decay even if it remains below
        // the window's median. Small envelope ripple is not a new ending.
        if level > median_rms_db - 2.0 || level < later_peak - 1.5 {
            break;
        }
        start = index;
        later_peak = later_peak.max(level);
    }
    let decay_sec = (end - start) as f64 * frame_sec;
    let count = end + 1 - start;
    let mean_time = (count - 1) as f64 * frame_sec * 0.5;
    let mut covariance = 0.0;
    let mut time_variance = 0.0;
    for (index, &level) in features.rms_db[start..=end].iter().enumerate() {
        let time = index as f64 * frame_sec - mean_time;
        covariance += time * f64::from(level);
        time_variance += time * time;
    }
    let slope_db_per_sec = -covariance / time_variance.max(1e-12);
    let trailing_start = ((boundary_sec - 1.5).max(0.0) / frame_sec).floor() as usize;
    let onset_end = (end + 1).min(features.onset.len().saturating_sub(2));
    let trailing_start = trailing_start.min(onset_end);
    let onset_power = |start: usize, end: usize| {
        features.onset[start..end]
            .iter()
            .map(|&value| f64::from(value).powi(2))
            .sum::<f64>()
            / (end - start).max(1) as f64
    };
    // Omit the artificial FFT edge attacks from both the reference and tail.
    let reference_power = onset_power(2.min(trailing_start), trailing_start);
    let trailing_power = onset_power(trailing_start, onset_end);
    let trailing_onset_ratio = trailing_power / reference_power.max(1e-8);
    if decay_sec >= 5.0
        && slope_db_per_sec > 0.5
        && slope_db_per_sec <= 8.5
        && boundary_energy_rel_db <= -6.0
    {
        MixEndingKind::FadeOut
    } else if decay_sec >= 1.5
        && slope_db_per_sec > 0.5
        && slope_db_per_sec <= 20.0
        && boundary_energy_rel_db <= -4.5
        // A natural ring-out loses attacks; a fade may still contain a beat.
        && trailing_onset_ratio <= 1.0
    {
        MixEndingKind::RingOut
    } else {
        MixEndingKind::Hard
    }
}

fn sanitize_and_merge_spans(spans: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut spans: Vec<_> = spans
        .iter()
        .copied()
        .filter(|&(start, end)| start.is_finite() && end.is_finite() && end > start)
        .collect();
    spans.sort_unstable_by(|left, right| left.0.total_cmp(&right.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        if let Some(previous) = merged.last_mut() {
            if start <= previous.1 + VOCAL_MERGE_GAP_SEC + 1e-9 {
                previous.1 = previous.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

/// Lyrics are authoritative when supplied: do not union the mid-band proxy
/// into instrumental gaps between lines. Invalid lyric intervals are discarded;
/// audio is used only when the caller has no lyric intervals at all.
pub fn merge_vocal_spans(
    audio_spans: &[(f64, f64)],
    lyric_spans: &[(f64, f64)],
) -> Vec<(f64, f64)> {
    sanitize_and_merge_spans(if lyric_spans.is_empty() {
        audio_spans
    } else {
        lyric_spans
    })
}

fn extract_vocal_spans(
    vocal: &[f32],
    rms_db: &[f32],
    threshold: f32,
    window_offset_sec: f64,
    window_duration_sec: f64,
) -> Vec<(f64, f64)> {
    let frame_sec = HOP_SIZE as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
    let count = vocal.len().min(rms_db.len());
    let absolute_time =
        |index: usize| window_offset_sec + (index as f64 * frame_sec).min(window_duration_sec);
    let mut spans = Vec::new();
    let mut start = None;
    for index in 0..=count {
        let active = index < count && vocal[index] > threshold && rms_db[index] > -36.0;
        if active {
            start.get_or_insert(index);
        } else if let Some(first) = start.take() {
            spans.push((absolute_time(first), absolute_time(index)));
        }
    }
    sanitize_and_merge_spans(&spans)
        .into_iter()
        .filter(|&(start, end)| end - start >= 0.25)
        .take(MAX_VOCAL_SPANS)
        .collect()
}

fn loop_unit_candidate(
    analysis: &SegmentAnalysis,
    features: &SpectralFeatures,
    beat_index: usize,
    beats: usize,
) -> Option<LoopUnit> {
    if !matches!(beats, 4 | 8) {
        return None;
    }
    let beat_end = beat_index.checked_add(beats)?;
    let beat_window = analysis.beats_sec.get(beat_index..=beat_end)?;
    if beat_window
        .windows(2)
        .any(|pair| !pair[0].is_finite() || !pair[1].is_finite() || pair[0] >= pair[1])
    {
        return None;
    }
    let start_sec = beat_window[0];
    let end_sec = beat_window[beats];
    let duration = end_sec - start_sec;
    if !(1.2..=5.5).contains(&duration)
        || start_sec < analysis.window_offset_sec
        || end_sec > analysis.effective_boundary_sec
        || analysis
            .vocal_spans
            .iter()
            .any(|&(start, end)| start_sec < end && end_sec > start)
    {
        return None;
    }

    // Include every 100ms bin intersecting the candidate, including partial
    // edge bins. Missing activity/level data must never imply a clean window.
    let first_bin = ((start_sec - analysis.window_offset_sec) * 10.0).floor() as usize;
    let end_bin = ((end_sec - analysis.window_offset_sec) * 10.0).ceil() as usize;
    let vocal = analysis.vocal_activity_10hz.get(first_bin..end_bin)?;
    let energy = analysis.energy_curve_db_10hz.get(first_bin..end_bin)?;
    if vocal.is_empty() || vocal.iter().chain(energy).any(|value| !value.is_finite()) {
        return None;
    }
    let vocal_mean = vocal.iter().map(|&value| f64::from(value)).sum::<f64>() / vocal.len() as f64;
    let vocal_peak = vocal.iter().copied().fold(0.0_f32, f32::max);
    let energy_mean =
        energy.iter().map(|&value| f64::from(value)).sum::<f64>() / energy.len() as f64;
    if vocal_mean >= f64::from(0.35_f32) || vocal_peak >= 0.55 || energy_mean <= -36.0 {
        return None;
    }
    let energy_variance = energy
        .iter()
        .map(|&value| (f64::from(value) - energy_mean).powi(2))
        .sum::<f64>()
        / energy.len() as f64;

    let fps = f64::from(ANALYSIS_SAMPLE_RATE) / HOP_SIZE as f64;
    let frame_at = |time: f64| ((time - analysis.window_offset_sec) * fps).ceil() as usize;
    let first_frame = frame_at(start_sec);
    let end_frame = frame_at(end_sec).min(features.rms_db.len());
    if first_frame >= end_frame {
        return None;
    }
    let seam_delta = (features.rms_db[first_frame] - features.rms_db[end_frame - 1]).abs();
    let chroma_between =
        |start: f64, end: f64| summarize_spectrum(features, frame_at(start), frame_at(end)).0;
    // These summaries are already L2-normalized, so their dot product is the
    // chroma cosine similarity. Short edge contexts measure the wrap seam.
    let similarity = |left: &[f32; 12], right: &[f32; 12]| {
        left.iter()
            .zip(right)
            .map(|(left, right)| left * right)
            .sum::<f32>()
            .clamp(0.0, 1.0)
    };
    let edge_sec = (duration * 0.25).min(0.4);
    let edge_similarity = similarity(
        &chroma_between(start_sec, start_sec + edge_sec),
        &chroma_between(end_sec - edge_sec, end_sec),
    );
    let bar_similarity = if beats == 8 {
        let middle = beat_window[4];
        similarity(
            &chroma_between(start_sec, middle),
            &chroma_between(middle, end_sec),
        )
    } else if let Some(&next_end) = analysis.beats_sec.get(beat_end + 4).filter(|&&time| {
        time.is_finite() && time > end_sec && time <= analysis.effective_boundary_sec
    }) {
        similarity(
            &chroma_between(start_sec, end_sec),
            &chroma_between(end_sec, next_end),
        )
    } else if let Some(&previous_start) = beat_index
        .checked_sub(4)
        .and_then(|index| analysis.beats_sec.get(index))
        .filter(|&&time| time.is_finite() && time >= analysis.window_offset_sec && time < start_sec)
    {
        similarity(
            &chroma_between(previous_start, start_sec),
            &chroma_between(start_sec, end_sec),
        )
    } else {
        edge_similarity
    };
    // A 4.5dB mismatch halves the seam score. Energy standard deviation of
    // 4dB halves stability; harmonic closure carries most of the confidence.
    let seam_score = (1.0 - seam_delta / 9.0).clamp(0.0, 1.0);
    let stability = (1.0 / (1.0 + energy_variance / 16.0)) as f32;
    let confidence =
        (0.25 * seam_score + 0.35 * edge_similarity + 0.25 * bar_similarity + 0.15 * stability)
            .clamp(0.0, 1.0);
    (confidence.is_finite() && confidence >= 0.45).then_some(LoopUnit {
        start_sec,
        end_sec,
        beats: beats as u8,
        confidence,
    })
}

fn detect_loop_units(
    analysis: &SegmentAnalysis,
    features: &SpectralFeatures,
    cancel: &AtomicBool,
) -> Option<Vec<LoopUnit>> {
    check_cancel(cancel).ok()?;
    if analysis.kind != SegmentKind::Outro
        || analysis.beats_sec.len() < 8
        || !analysis.bpm_confidence.is_finite()
        || analysis.bpm_confidence < 0.45
        || !analysis.window_offset_sec.is_finite()
        || !analysis.effective_boundary_sec.is_finite()
        || analysis.effective_boundary_sec <= analysis.window_offset_sec
    {
        return Some(Vec::new());
    }
    let mut candidates = Vec::new();
    for beat_index in 0..analysis.beats_sec.len() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        for beats in [4, 8] {
            if let Some(unit) = loop_unit_candidate(analysis, features, beat_index, beats) {
                candidates.push((unit, beat_index % 4 == analysis.downbeat_phase));
            }
        }
    }
    candidates.sort_unstable_by(|left, right| {
        right
            .0
            .confidence
            .total_cmp(&left.0.confidence)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| right.0.beats.cmp(&left.0.beats))
            .then_with(|| left.0.start_sec.total_cmp(&right.0.start_sec))
    });
    let mut selected: Vec<LoopUnit> = Vec::with_capacity(4);
    for (unit, _) in candidates {
        if selected.iter().all(|previous| {
            unit.start_sec >= previous.end_sec || unit.end_sec <= previous.start_sec
        }) {
            selected.push(unit);
            if selected.len() == 4 {
                break;
            }
        }
    }
    selected.sort_unstable_by(|left, right| left.start_sec.total_cmp(&right.start_sec));
    Some(selected)
}

/// Analyze at most 48 seconds of normalized mono PCM. For oversized inputs, use
/// the first window for Intro and last window for Outro, updating its offset.
/// All reported timestamps are absolute track seconds; the energy curve and
/// activity curves are window-relative. Invalid float samples are treated as silence.
#[cfg_attr(not(test), allow(dead_code))]
pub fn analyze_pcm_segment(
    mono_pcm: &[f32],
    sample_rate: u32,
    kind: SegmentKind,
    window_offset_sec: f64,
    track_duration_sec: f64,
    cancel: &AtomicBool,
) -> Option<SegmentAnalysis> {
    analyze_pcm_with_loudness(
        mono_pcm,
        sample_rate,
        kind,
        window_offset_sec,
        track_duration_sec,
        cancel,
        None,
    )
}

fn analyze_pcm_with_loudness(
    mono_pcm: &[f32],
    sample_rate: u32,
    kind: SegmentKind,
    window_offset_sec: f64,
    track_duration_sec: f64,
    cancel: &AtomicBool,
    loudness: Option<LoudnessMetrics>,
) -> Option<SegmentAnalysis> {
    if cancel.load(Ordering::Acquire) || sample_rate == 0 || mono_pcm.len() < sample_rate as usize {
        return None;
    }
    let max_samples = (ANALYSIS_WINDOW_SEC * f64::from(sample_rate)) as usize;
    let start = if kind == SegmentKind::Outro {
        mono_pcm.len().saturating_sub(max_samples)
    } else {
        0
    };
    let end = start.saturating_add(max_samples).min(mono_pcm.len());
    let loudness =
        loudness.or_else(|| measure_mono_loudness(&mono_pcm[start..end], sample_rate, cancel))?;
    let pcm = resample_mono(&mono_pcm[start..end], sample_rate, cancel)?;
    if pcm.len() < ANALYSIS_SAMPLE_RATE as usize {
        return None;
    }
    let window_offset_sec = finite_time(window_offset_sec) + start as f64 / f64::from(sample_rate);
    let window_duration_sec = pcm.len() as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
    let track_duration_sec =
        finite_time(track_duration_sec).max(window_offset_sec + window_duration_sec);
    let features = spectral_features(&pcm, cancel)?;
    let rms = &features.rms_db;
    let frame_sec = HOP_SIZE as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
    let absolute_time =
        |index: usize| window_offset_sec + (index as f64 * frame_sec).min(window_duration_sec);
    // Relative envelope features must compare levels from the same mono proxy.
    // Exported RMS/LUFS/peak below come exclusively from original channel powers.
    let proxy_median_rms_db = median(
        rms.iter().copied().filter(|&value| value > -55.0).collect(),
        -60.0,
    );
    let boundary = match kind {
        SegmentKind::Outro => rms.iter().rposition(|&value| value > -42.0),
        SegmentKind::Intro => rms.iter().position(|&value| value > -40.0),
    };
    let effective_boundary_sec = boundary.map(&absolute_time).unwrap_or(match kind {
        SegmentKind::Outro => window_offset_sec + window_duration_sec,
        SegmentKind::Intro => window_offset_sec,
    });
    let energy_threshold = proxy_median_rms_db - 6.0;
    let transition = match kind {
        SegmentKind::Intro => rms.iter().position(|&value| value >= energy_threshold),
        SegmentKind::Outro => {
            let mut below_suffix = vec![0_usize; rms.len() + 1];
            for index in (0..rms.len()).rev() {
                below_suffix[index] =
                    below_suffix[index + 1] + usize::from(rms[index] <= energy_threshold);
            }
            (0..rms.len()).find(|&index| {
                index as f64 * frame_sec >= (window_duration_sec - 24.0).max(0.0)
                    && rms[index] <= energy_threshold
                    && below_suffix[index] * 10 >= (rms.len() - index) * 7
            })
        }
    };
    let energy_transition_sec = transition
        .map(&absolute_time)
        .unwrap_or(effective_boundary_sec);
    let (boundary_start, boundary_end) = match kind {
        SegmentKind::Outro => (
            (effective_boundary_sec - window_offset_sec - 2.0).max(0.0),
            effective_boundary_sec - window_offset_sec,
        ),
        SegmentKind::Intro => (
            effective_boundary_sec - window_offset_sec,
            (effective_boundary_sec - window_offset_sec + 2.0).min(window_duration_sec),
        ),
    };
    let mut boundary_sum = 0.0_f64;
    let mut boundary_count = 0;
    for (index, &value) in rms.iter().enumerate() {
        let time = index as f64 * frame_sec;
        if time >= boundary_start && time <= boundary_end {
            boundary_sum += f64::from(value);
            boundary_count += 1;
        }
    }
    let boundary_energy_rel_db = if boundary_count > 0 {
        (boundary_sum / boundary_count as f64) as f32 - proxy_median_rms_db
    } else {
        0.0
    };
    let ending_kind = classify_ending(
        kind,
        &features,
        proxy_median_rms_db,
        effective_boundary_sec - window_offset_sec,
        boundary_energy_rel_db,
    );
    let median_vocal = median(
        features
            .vocal
            .iter()
            .zip(rms)
            .filter_map(|(&vocal, &level)| (level > -55.0).then_some(vocal))
            .collect(),
        0.0,
    );
    let vocal_threshold = 0.32_f32.max(median_vocal * 0.85);
    let vocal_spans = extract_vocal_spans(
        &features.vocal,
        rms,
        vocal_threshold,
        window_offset_sec,
        window_duration_sec,
    );
    let vocal_active = |index: usize| features.vocal[index] > vocal_threshold && rms[index] > -36.0;
    let vocal_boundary = match kind {
        SegmentKind::Outro => (0..rms.len()).rfind(|&index| vocal_active(index)),
        SegmentKind::Intro => {
            let needed = (0.4 / frame_sec).ceil() as usize;
            let mut run = 0;
            let mut found = None;
            for index in 0..rms.len() {
                run = if vocal_active(index) { run + 1 } else { 0 };
                if run >= needed {
                    found = Some(index + 1 - run);
                    break;
                }
            }
            found
        }
    };
    let vocal_boundary_sec = vocal_boundary
        .map(&absolute_time)
        .unwrap_or(effective_boundary_sec);
    let (bpm, bpm_confidence, whitened) =
        estimate_tempo(&features.onset, features.novelty_ratio, cancel)?;
    let beat_frames = if bpm_confidence >= 0.20 && bpm > 0.0 {
        track_beats(&whitened, bpm, cancel)?
    } else {
        Vec::new()
    };
    let mut phase_energy = [0.0_f64; 4];
    for (index, &frame) in beat_frames.iter().enumerate() {
        phase_energy[index % 4] += f64::from(features.low_onset[frame]);
    }
    let mut downbeat_phase = 0;
    for phase in 1..4 {
        if phase_energy[phase] > phase_energy[downbeat_phase] {
            downbeat_phase = phase;
        }
    }
    let beats_sec: Vec<f64> = beat_frames.into_iter().map(absolute_time).collect();
    let tempo_steady_span = find_tempo_steady_span(&beats_sec, bpm);
    let energy_curve_10hz = energy_curve(&pcm, cancel)?;
    let activity_count = loudness.energy_curve_db_10hz.len();
    let drum_activity_10hz = activity_curve_10hz(&features.drum, activity_count, true);
    let bass_activity_10hz = activity_curve_10hz(&features.bass, activity_count, false);
    let vocal_activity_10hz = activity_curve_10hz(&features.vocal_activity, activity_count, false);
    let blocks = bar_features(
        &features,
        &beats_sec,
        bpm_confidence,
        downbeat_phase,
        window_offset_sec,
        window_duration_sec,
        cancel,
    )?;
    let phrase_boundaries_sec = detect_phrase_boundaries(
        &features,
        &blocks,
        beats_sec.len() >= 4 && bpm_confidence >= 0.35,
        window_offset_sec,
        window_duration_sec,
        cancel,
    )?;
    let bar_chromas = blocks
        .into_iter()
        .map(|block| (block.start_sec, block.chroma))
        .collect();
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let mut analysis = SegmentAnalysis {
        kind,
        sample_rate: ANALYSIS_SAMPLE_RATE,
        window_offset_sec,
        window_duration_sec,
        track_duration_sec,
        median_rms_db: loudness.median_rms_db,
        integrated_lufs: loudness.integrated_lufs,
        active_rms_db: loudness.active_rms_db,
        peak_linear: loudness.peak_linear,
        ending_kind,
        effective_boundary_sec,
        energy_transition_sec,
        vocal_boundary_sec,
        vocal_spans,
        tempo_steady_span,
        boundary_energy_rel_db,
        bpm,
        bpm_confidence,
        beats_sec,
        downbeat_phase,
        chroma: features.chroma,
        camelot_key: estimate_key(&features.chroma),
        energy_curve_10hz,
        energy_curve_db_10hz: loudness.energy_curve_db_10hz,
        bar_chromas,
        drum_activity_10hz,
        bass_activity_10hz,
        vocal_activity_10hz,
        low_band_rms_db: loudness.low_band_rms_db,
        phrase_boundaries_sec,
        loop_units: Vec::new(),
    };
    analysis.loop_units = detect_loop_units(&analysis, &features, cancel)?;
    Some(analysis)
}

/// Open through the local-file / background AudioProxy path without activating playback.
/// Network waits are woken by `cancel_notify`; all CPU loops also check `cancel`.
#[allow(clippy::too_many_arguments)]
pub fn analyze_audio_source(
    src: &str,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    audio_proxy: Arc<AudioProxy>,
    kind: SegmentKind,
    duration_hint_sec: Option<f64>,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Result<SegmentAnalysis, String> {
    check_cancel(&cancel)?;
    let opened = tauri::async_runtime::block_on(async {
        let notified = cancel_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        check_cancel(&cancel)?;
        tokio::select! {
            biased;
            _ = &mut notified => Err(CANCELLED.to_string()),
            result = open_audio_source_background(src, proxy, headers, audio_proxy, Arc::clone(&cancel), Arc::clone(&cancel_notify)) => result,
        }
    })?;
    check_cancel(&cancel)?;
    let (media_source, ext_hint): (Box<dyn MediaSource>, Option<String>) = match opened {
        OpenedSource::Local { path, ext_hint } => {
            let file = File::open(&path)
                .map_err(|error| format!("open failed ({}): {error}", path.display()))?;
            let len = file
                .metadata()
                .map_err(|error| format!("audio file metadata failed: {error}"))?
                .len();
            (
                Box::new(StreamedMediaSource::from_file(file, len)),
                ext_hint,
            )
        }
        OpenedSource::Stream { source, ext_hint } => (Box::new(source), ext_hint),
    };
    decode_audio_window(
        media_source,
        ext_hint.as_deref(),
        kind,
        duration_hint_sec,
        &cancel,
    )
}

fn timestamp_sec(time_base: TimeBase, timestamp: u64) -> f64 {
    let time = time_base.calc_time(timestamp);
    time.seconds as f64 + time.frac
}

fn decode_audio_window(
    media_source: Box<dyn MediaSource>,
    ext_hint: Option<&str>,
    kind: SegmentKind,
    duration_hint_sec: Option<f64>,
    cancel: &Arc<AtomicBool>,
) -> Result<SegmentAnalysis, String> {
    check_cancel(cancel)?;
    let seekable = media_source.is_seekable();
    let bounded =
        BoundedMediaSource::new(media_source, Arc::clone(cancel), MAX_ANALYSIS_READ_BYTES);
    let io_budget = Arc::clone(&bounded.budget);
    let mut hint = Hint::new();
    if let Some(extension) = ext_hint {
        hint.with_extension(extension);
    }
    let probed = symphonia::default::get_probe().format(
        &hint,
        MediaSourceStream::new(Box::new(bounded), Default::default()),
        &FormatOptions {
            enable_gapless: true,
            ..Default::default()
        },
        &MetadataOptions::default(),
    );
    // Demuxers may swallow I/O errors while probing indexes or metadata.
    io_budget.check().map_err(|error| error.to_string())?;
    let probed = probed.map_err(|error| format!("audio analysis probe failed: {error}"))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .filter(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .or_else(|| {
            format
                .tracks()
                .iter()
                .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        })
        .cloned()
        .ok_or_else(|| "no decodable audio track".to_string())?;
    let params = &track.codec_params;
    let time_base = params
        .time_base
        .filter(|base| base.numer > 0 && base.denom > 0)
        .or_else(|| {
            params
                .sample_rate
                .filter(|&rate| rate > 0)
                .map(|rate| TimeBase::new(1, rate))
        });
    let duration = params
        .n_frames
        .and_then(|frames| time_base.map(|base| timestamp_sec(base, frames)))
        .filter(|duration| duration.is_finite() && *duration > 0.0)
        .or(duration_hint_sec.filter(|duration| duration.is_finite() && *duration > 0.0));
    if kind == SegmentKind::Outro && duration.is_none() {
        return Err("track duration is required for outro analysis".to_string());
    }
    let requested_offset = if kind == SegmentKind::Outro {
        (duration.unwrap_or(0.0) - ANALYSIS_WINDOW_SEC).max(0.0)
    } else {
        0.0
    };
    let mut fallback_packet_sec = 0.0;
    if requested_offset > 0.0 {
        if !seekable {
            return Err("non-seekable source for outro analysis".to_string());
        }
        let base = time_base.ok_or_else(|| "missing time base for outro analysis".to_string())?;
        let seek_to = SeekTo::Time {
            time: Time::from(requested_offset),
            track_id: Some(track.id),
        };
        // Accurate MP3 seeks can scan from byte zero. Coarse seeks still share
        // the probe/decode byte budget and never get an unbounded retry.
        let seek = format.seek(SeekMode::Coarse, seek_to);
        io_budget.check().map_err(|error| error.to_string())?;
        let seek = seek.map_err(|error| format!("outro analysis seek failed: {error}"))?;
        fallback_packet_sec = timestamp_sec(base, seek.actual_ts.saturating_sub(params.start_ts));
        // Never decode a distant seek point forward through the whole track.
        if fallback_packet_sec + 1.0 < requested_offset {
            return Err("outro seek requires more than 1s of pre-roll".to_string());
        }
        if fallback_packet_sec > requested_offset + 1.0 {
            return Err("outro seek overshot the analysis window".to_string());
        }
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(params, &DecoderOptions::default())
        .map_err(|error| format!("audio analysis decoder init failed: {error}"))?;
    decoder.reset();
    let mut pcm = Vec::new();
    let mut sample_rate = None;
    let mut loudness: Option<LoudnessMeter> = None;
    let mut decoded_frames = 0_usize;
    let mut window_offset = requested_offset;
    let mut packet_count = 0;
    loop {
        check_cancel(cancel)?;
        // Also bound malformed streams containing only errors/empty/other tracks.
        packet_count += 1;
        if packet_count > 65_536 {
            return Err("audio analysis packet limit exceeded".to_string());
        }
        let packet = format.next_packet();
        io_budget.check().map_err(|error| error.to_string())?;
        let packet = match packet {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(error))
                if error.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(error) => {
                check_cancel(cancel)?;
                return Err(format!("audio analysis packet read failed: {error}"));
            }
        };
        check_cancel(cancel)?;
        if packet.track_id() != track.id {
            continue;
        }
        let packet_sec = time_base
            .map(|base| timestamp_sec(base, packet.ts().saturating_sub(params.start_ts)))
            .unwrap_or(fallback_packet_sec);
        if requested_offset > 0.0 && pcm.is_empty() && packet_sec + 1.0 < requested_offset {
            return Err("outro seek requires more than 1s of pre-roll".to_string());
        }
        if packet_sec >= requested_offset + ANALYSIS_WINDOW_SEC {
            break;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(error) => {
                check_cancel(cancel)?;
                return Err(format!("audio analysis decode failed: {error}"));
            }
        };
        let rate = decoded.spec().rate;
        // Prevent corrupt metadata from requesting multi-gigabyte PCM buffers.
        let channels = decoded.spec().channels.count();
        if rate == 0 || rate > 768_000 || channels == 0 {
            return Err("invalid audio signal specification".to_string());
        }
        if sample_rate.is_some_and(|previous| previous != rate) {
            return Err("audio sample rate changed during analysis".to_string());
        }
        sample_rate = Some(rate);
        let meter = loudness.get_or_insert_with(|| LoudnessMeter::new(rate, channels));
        if meter.channels.len() != channels {
            return Err("audio channel count changed during analysis".to_string());
        }
        let decode_limit = ((ANALYSIS_WINDOW_SEC + 1.0) * f64::from(rate)) as usize;
        let available = decoded
            .frames()
            .min(decode_limit.saturating_sub(decoded_frames));
        decoded_frames = decoded_frames.saturating_add(available);
        fallback_packet_sec = packet_sec + decoded.frames() as f64 / f64::from(rate);
        let expected_sec = if pcm.is_empty() {
            requested_offset
        } else {
            window_offset + pcm.len() as f64 / f64::from(rate)
        };
        let skip = (((expected_sec - packet_sec).max(0.0) * f64::from(rate) - 1e-6)
            .ceil()
            .max(0.0) as usize)
            .min(available);
        let kept_start = packet_sec + skip as f64 / f64::from(rate);
        if available > skip {
            if pcm.is_empty() {
                window_offset = requested_offset.max(kept_start);
            }
            let window_limit = (ANALYSIS_WINDOW_SEC * f64::from(rate)) as usize;
            // Preserve timestamp gaps from damaged packets rather than shifting
            // the following beats earlier on the absolute track timeline.
            let gap = (((kept_start - window_offset) * f64::from(rate))
                .round()
                .max(0.0) as usize)
                .saturating_sub(pcm.len())
                .min(window_limit.saturating_sub(pcm.len()));
            pcm.resize(pcm.len() + gap, 0.0);
            for frame in 0..gap {
                if frame % 4096 == 0 {
                    check_cancel(cancel)?;
                }
                meter.push_frame(std::iter::repeat(0.0));
            }
            let take = (available - skip).min(window_limit.saturating_sub(pcm.len()));
            append_decoded_mono(&decoded, skip, take, &mut pcm, meter, cancel)?;
            if pcm.len() >= window_limit {
                break;
            }
        }
        if decoded_frames >= decode_limit {
            break;
        }
    }
    check_cancel(cancel)?;
    let rate = sample_rate.ok_or_else(|| "no audio samples decoded".to_string())?;
    let loudness = loudness.and_then(|meter| meter.finish(cancel));
    analyze_pcm_with_loudness(
        &pcm,
        rate,
        kind,
        window_offset,
        duration.unwrap_or(0.0),
        cancel,
        loudness,
    )
    .ok_or_else(|| {
        if cancel.load(Ordering::Acquire) {
            CANCELLED.to_string()
        } else {
            "less than 1s of audio for analysis".to_string()
        }
    })
}

fn append_decoded_mono(
    decoded: &AudioBufferRef<'_>,
    skip: usize,
    take: usize,
    output: &mut Vec<f32>,
    meter: &mut LoudnessMeter,
    cancel: &AtomicBool,
) -> Result<(), String> {
    // Convert only retained frames directly from planar data. SampleBuffer would
    // copy the entire multichannel decoder capacity, including discarded pre-roll.
    macro_rules! mix {
        ($buffer:expr) => {
            mix_planar($buffer, skip, take, output, meter, cancel)
        };
    }
    match decoded {
        AudioBufferRef::U8(buffer) => mix!(buffer),
        AudioBufferRef::U16(buffer) => mix!(buffer),
        AudioBufferRef::U24(buffer) => mix!(buffer),
        AudioBufferRef::U32(buffer) => mix!(buffer),
        AudioBufferRef::S8(buffer) => mix!(buffer),
        AudioBufferRef::S16(buffer) => mix!(buffer),
        AudioBufferRef::S24(buffer) => mix!(buffer),
        AudioBufferRef::S32(buffer) => mix!(buffer),
        AudioBufferRef::F32(buffer) => mix!(buffer),
        AudioBufferRef::F64(buffer) => mix!(buffer),
    }
}

fn mix_planar<S: Sample>(
    buffer: &AudioBuffer<S>,
    skip: usize,
    take: usize,
    output: &mut Vec<f32>,
    meter: &mut LoudnessMeter,
    cancel: &AtomicBool,
) -> Result<(), String>
where
    f32: FromSample<S>,
{
    let channels = buffer.spec().channels.count();
    if channels == 0 {
        return Err("audio has no channels".to_string());
    }
    let planes: Vec<&[S]> = (0..channels).map(|channel| buffer.chan(channel)).collect();
    let end = skip.saturating_add(take).min(buffer.frames());
    for frame in skip..end {
        if frame % 4096 == 0 {
            check_cancel(cancel)?;
        }
        output.push(meter.push_frame(planes.iter().map(|plane| f32::from_sample(plane[frame]))));
    }
    Ok(())
}

type CacheEntry = (String, SegmentKind, SegmentAnalysis);

/// Small shared RAM LRU with optional best-effort SQLite persistence. Capacity
/// zero disables RAM caching; larger RAM requests are capped at 64. Returned
/// analyses are owned snapshots, not references under the lock.
pub struct AnalysisCache {
    capacity: usize,
    entries: Mutex<VecDeque<CacheEntry>>,
    db: Option<Arc<SqliteDb>>,
}

impl AnalysisCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.min(MAX_CACHE_ENTRIES),
            entries: Mutex::new(VecDeque::new()),
            db: None,
        }
    }

    pub fn with_db(capacity: usize, db: Arc<SqliteDb>) -> Self {
        Self {
            db: Some(db),
            ..Self::new(capacity)
        }
    }

    pub fn get(&self, key: &str, kind: SegmentKind) -> Option<SegmentAnalysis> {
        {
            let mut entries = self.entries.lock();
            if let Some(index) = entries
                .iter()
                .position(|entry| entry.0 == key && entry.1 == kind)
            {
                let entry = entries.remove(index)?;
                let value = entry.2.clone();
                entries.push_back(entry);
                return Some(value);
            }
        }
        // Never hold the RAM lock during SQLite or JSON work. Promotion must
        // not call insert(), which would unnecessarily rewrite the disk entry.
        let json = self
            .db
            .as_ref()?
            .get_audio_analysis(key, kind.as_str(), ANALYZER_VERSION)
            .ok()??;
        let value: SegmentAnalysis = serde_json::from_str(&json).ok()?;
        if value.kind != kind {
            return None;
        }
        self.insert_ram(key.to_owned(), kind, value.clone());
        Some(value)
    }

    pub fn insert(&self, key: String, kind: SegmentKind, value: SegmentAnalysis) {
        let json = self
            .db
            .as_ref()
            .and_then(|_| serde_json::to_string(&value).ok());
        self.insert_ram(key.clone(), kind, value);
        if let (Some(db), Some(json)) = (&self.db, json) {
            let _ = db.save_audio_analysis(&key, kind.as_str(), ANALYZER_VERSION, &json);
        }
    }

    fn insert_ram(&self, key: String, kind: SegmentKind, value: SegmentAnalysis) {
        if self.capacity == 0 {
            return;
        }
        let mut entries = self.entries.lock();
        if let Some(index) = entries
            .iter()
            .position(|entry| entry.0 == key && entry.1 == kind)
        {
            entries.remove(index);
        }
        if entries.len() >= self.capacity {
            entries.pop_front();
        }
        entries.push_back((key, kind, value));
    }

    pub fn clear(&self) {
        self.entries.lock().clear();
        if let Some(db) = &self.db {
            let _ = db.clear_audio_analysis_cache();
        }
    }
}

impl Default for AnalysisCache {
    fn default() -> Self {
        Self::new(MAX_CACHE_ENTRIES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Seek, SeekFrom};

    fn tone(seconds: f64, rate: u32, frequency: f64, amplitude: f32) -> Vec<f32> {
        (0..(seconds * f64::from(rate)) as usize)
            .map(|index| {
                amplitude
                    * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin()
                        as f32
            })
            .collect()
    }

    fn analyze(pcm: &[f32], kind: SegmentKind, offset: f64) -> SegmentAnalysis {
        analyze_pcm_segment(
            pcm,
            ANALYSIS_SAMPLE_RATE,
            kind,
            offset,
            offset + pcm.len() as f64 / f64::from(ANALYSIS_SAMPLE_RATE),
            &AtomicBool::new(false),
        )
        .expect("synthetic segment should be analyzable")
    }

    // Original test signal: short decaying low-frequency kicks plus a percussive
    // mid-band pulse. Every fourth beat has a louder kick, not just a louder click.
    fn click_track(bpm: f64) -> Vec<f32> {
        let rate = f64::from(ANALYSIS_SAMPLE_RATE);
        let mut pcm = vec![0.0; (20.0 * rate) as usize];
        let mut beat = 0;
        while (beat as f64 * 60.0 / bpm) < 20.0 {
            let start = (beat as f64 * 60.0 / bpm * rate).round() as usize;
            for sample in 0..(0.085 * rate) as usize {
                if start + sample >= pcm.len() {
                    break;
                }
                let time = sample as f64 / rate;
                let kick_amp = if beat % 4 == 0 { 0.85 } else { 0.30 };
                let kick =
                    kick_amp * (-time * 55.0).exp() * (std::f64::consts::TAU * 85.0 * time).sin();
                let tick =
                    0.13 * (-time * 160.0).exp() * (std::f64::consts::TAU * 1800.0 * time).sin();
                pcm[start + sample] = (kick + tick) as f32;
            }
            beat += 1;
        }
        pcm
    }

    fn repeating_instrumental_outro() -> Vec<f32> {
        let mut pcm = click_track(120.0);
        let fundamental = tone(20.0, ANALYSIS_SAMPLE_RATE, 110.0, 0.18);
        let harmonic = tone(20.0, ANALYSIS_SAMPLE_RATE, 220.0, 0.08);
        for ((sample, fundamental), harmonic) in pcm.iter_mut().zip(fundamental).zip(harmonic) {
            *sample = 0.45 * *sample + fundamental + harmonic;
        }
        pcm
    }

    fn assert_finite(analysis: &SegmentAnalysis) {
        for value in [
            analysis.window_offset_sec,
            analysis.window_duration_sec,
            analysis.track_duration_sec,
            analysis.effective_boundary_sec,
            analysis.energy_transition_sec,
            analysis.vocal_boundary_sec,
        ] {
            assert!(value.is_finite(), "non-finite timestamp: {analysis:?}");
        }
        for value in [
            analysis.median_rms_db,
            analysis.integrated_lufs,
            analysis.active_rms_db,
            analysis.peak_linear,
            analysis.boundary_energy_rel_db,
            analysis.bpm,
            analysis.bpm_confidence,
            analysis.low_band_rms_db,
        ] {
            assert!(value.is_finite(), "non-finite feature: {analysis:?}");
        }
        assert!(analysis.beats_sec.iter().all(|value| value.is_finite()));
        assert!(analysis.chroma.iter().all(|value| value.is_finite()));
        assert!(analysis
            .energy_curve_10hz
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
        assert!(!analysis.energy_curve_db_10hz.is_empty());
        assert!(analysis
            .energy_curve_db_10hz
            .iter()
            .all(|value| value.is_finite() && (-90.0..=0.0).contains(value)));
        for curve in [
            &analysis.drum_activity_10hz,
            &analysis.bass_activity_10hz,
            &analysis.vocal_activity_10hz,
        ] {
            assert_eq!(curve.len(), analysis.energy_curve_db_10hz.len());
            assert!(curve
                .iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
        }
        assert!((-70.0..=0.0).contains(&analysis.low_band_rms_db));
        for &(time, chroma) in &analysis.bar_chromas {
            assert!(time.is_finite() && time >= analysis.window_offset_sec);
            assert!(time < analysis.window_offset_sec + analysis.window_duration_sec);
            assert!(chroma
                .iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value)));
            let norm = chroma.iter().map(|value| value * value).sum::<f32>().sqrt();
            assert!(norm == 0.0 || (norm - 1.0).abs() < 1e-5, "bar norm={norm}");
        }
        assert!(analysis
            .bar_chromas
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0));
        assert!(analysis.phrase_boundaries_sec.iter().all(|time| {
            time.is_finite()
                && *time > analysis.window_offset_sec
                && *time < analysis.window_offset_sec + analysis.window_duration_sec
        }));
        assert!(analysis
            .phrase_boundaries_sec
            .windows(2)
            .all(|pair| pair[0] < pair[1]));
        assert!(analysis.loop_units.len() <= 4);
        for unit in &analysis.loop_units {
            assert!(unit.start_sec.is_finite() && unit.end_sec.is_finite());
            assert!(unit.start_sec >= analysis.window_offset_sec);
            assert!(
                unit.start_sec < unit.end_sec && unit.end_sec <= analysis.effective_boundary_sec
            );
            assert!(matches!(unit.beats, 4 | 8));
            assert!((1.2..=5.5).contains(&(unit.end_sec - unit.start_sec)));
            assert!(unit.confidence.is_finite() && (0.45..=1.0).contains(&unit.confidence));
            assert!(analysis
                .vocal_spans
                .iter()
                .all(|&(start, end)| { unit.end_sec <= start || unit.start_sec >= end }));
        }
        assert!(analysis
            .loop_units
            .windows(2)
            .all(|pair| pair[0].end_sec <= pair[1].start_sec));
        assert!((-70.0..=0.0).contains(&analysis.integrated_lufs));
        assert!((-70.0..=0.0).contains(&analysis.active_rms_db));
        assert!((0.0..=1.0).contains(&analysis.peak_linear));
        for &(start, end) in &analysis.vocal_spans {
            assert!(start.is_finite() && end.is_finite() && end > start);
            assert!(start >= analysis.window_offset_sec);
            assert!(end <= analysis.window_offset_sec + analysis.window_duration_sec);
        }
        assert!(analysis.vocal_spans.len() <= MAX_VOCAL_SPANS);
        if let Some((start, end)) = analysis.tempo_steady_span {
            assert!(start.is_finite() && end.is_finite() && end > start);
            assert!(analysis.beats_sec.contains(&start) && analysis.beats_sec.contains(&end));
        }
        if analysis.kind == SegmentKind::Intro {
            assert_eq!(analysis.ending_kind, MixEndingKind::Unknown);
            assert!(analysis.loop_units.is_empty());
        }
        assert!((0.0..=1.0).contains(&analysis.bpm_confidence));
        assert!(analysis.downbeat_phase < 4);
    }

    #[test]
    fn absolute_energy_curve_retains_silence_and_rms_dbfs() {
        for rate in [ANALYSIS_SAMPLE_RATE, 48_000] {
            let mut pcm = vec![0.0; rate as usize];
            // A sine's sample peak must be sqrt(2) above its target RMS.
            let amplitude = 2.0_f32.sqrt() * 10.0_f32.powf(-12.0 / 20.0);
            pcm.extend(tone(1.0, rate, 1000.0, amplitude));
            let analysis = analyze_pcm_segment(
                &pcm,
                rate,
                SegmentKind::Intro,
                0.0,
                2.0,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(analysis.energy_curve_db_10hz.len(), 20);
            assert_eq!(
                analysis.energy_curve_db_10hz.len(),
                analysis.energy_curve_10hz.len()
            );
            assert!(analysis.energy_curve_db_10hz[..10]
                .iter()
                .all(|&db| db == -90.0));
            for &db in &analysis.energy_curve_db_10hz[10..] {
                assert!((db + 12.0).abs() < 0.001, "rate={rate} dBFS={db}");
                assert!((db - analysis.active_rms_db).abs() < 0.001);
                assert!((db - analysis.median_rms_db).abs() < 0.001);
            }
            assert_finite(&analysis);
        }
    }

    #[test]
    fn absolute_energy_curve_preserves_antiphase_and_channel_power() {
        let decode = |right_gain| {
            decode_audio_window(
                Box::new(Cursor::new(wav_stereo_tone(
                    1, 48_000, 1000.0, 8192.0, right_gain,
                ))),
                Some("wav"),
                SegmentKind::Intro,
                None,
                &Arc::new(AtomicBool::new(false)),
            )
            .unwrap()
        };
        let same = decode(1.0);
        let opposite = decode(-1.0);
        let left_only = decode(0.0);
        assert_eq!(same.energy_curve_db_10hz.len(), 10);
        assert_eq!(same.energy_curve_db_10hz, opposite.energy_curve_db_10hz);
        assert!(opposite.energy_curve_10hz.iter().all(|&value| value == 0.0));
        for (&db, &left_db) in same
            .energy_curve_db_10hz
            .iter()
            .zip(&left_only.energy_curve_db_10hz)
        {
            assert!((db + 12.0412).abs() < 0.01, "dBFS={db}");
            assert!((db - same.active_rms_db).abs() < 0.001);
            assert!((db - left_db - 3.0103).abs() < 0.001);
        }
        assert_finite(&opposite);
    }

    #[test]
    fn absolute_energy_curve_includes_partial_hop_and_clamps_dbfs() {
        let rate = 48_000;
        let mut pcm = vec![0.5; rate as usize];
        pcm.extend(vec![0.25; rate as usize / 20]);
        let analysis = analyze_pcm_segment(
            &pcm,
            rate,
            SegmentKind::Intro,
            0.0,
            1.05,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(analysis.energy_curve_db_10hz.len(), 11);
        assert!(analysis.energy_curve_db_10hz[..10]
            .iter()
            .all(|&db| (db + 6.0206).abs() < 0.001));
        assert!((analysis.energy_curve_db_10hz[10] + 12.0412).abs() < 0.001);
        assert_finite(&analysis);

        let mut meter = LoudnessMeter::new(rate, 4);
        meter.push_frame([1.0, -1.0, f32::MAX, f32::NAN].into_iter());
        let metrics = meter.finish(&AtomicBool::new(false)).unwrap();
        assert_eq!(metrics.energy_curve_db_10hz, vec![0.0]);
    }

    #[test]
    fn gated_lufs_ranks_louder_signal_higher_and_gates_silence() {
        let cancel = AtomicBool::new(false);
        let loud = tone(
            4.0,
            ANALYSIS_SAMPLE_RATE,
            1000.0,
            10.0_f32.powf(-6.0 / 20.0),
        );
        let quiet = tone(
            4.0,
            ANALYSIS_SAMPLE_RATE,
            1000.0,
            10.0_f32.powf(-18.0 / 20.0),
        );
        let (loud_lufs, loud_rms, loud_peak) = compute_gated_loudness(&loud, &cancel).unwrap();
        let (quiet_lufs, quiet_rms, quiet_peak) = compute_gated_loudness(&quiet, &cancel).unwrap();
        assert!((loud_lufs - quiet_lufs - 12.0).abs() < 1.5);
        assert!((loud_lufs + 9.0).abs() < 0.5, "LUFS={loud_lufs}");
        assert!((loud_rms + 9.0103).abs() < 0.05, "RMS={loud_rms}");
        assert!((loud_rms - quiet_rms - 12.0).abs() < 0.05);
        assert!((loud_peak - 10.0_f32.powf(-6.0 / 20.0)).abs() < 1e-4);
        assert!(loud_peak > quiet_peak);
        let mut padded = vec![0.0; 2 * ANALYSIS_SAMPLE_RATE as usize];
        padded.extend_from_slice(&loud);
        padded.resize(padded.len() + 2 * ANALYSIS_SAMPLE_RATE as usize, 0.0);
        let (gated_lufs, gated_rms, _) = compute_gated_loudness(&padded, &cancel).unwrap();
        assert!(
            (gated_lufs - loud_lufs).abs() < 0.5,
            "padded={gated_lufs} loud={loud_lufs}"
        );
        assert!((gated_rms - loud_rms).abs() < 0.05);
        let mut quiet_tail = loud.clone();
        quiet_tail.extend(tone(4.0, ANALYSIS_SAMPLE_RATE, 1000.0, 0.005));
        let (relative_gated_lufs, _, _) = compute_gated_loudness(&quiet_tail, &cancel).unwrap();
        assert!(
            (relative_gated_lufs - loud_lufs).abs() < 0.5,
            "relative gate={relative_gated_lufs} loud={loud_lufs}"
        );
        assert_eq!(
            compute_gated_loudness(&vec![0.0; 2 * ANALYSIS_SAMPLE_RATE as usize], &cancel),
            Some((-70.0, -70.0, 0.0))
        );
        let inaudible = tone(1.0, ANALYSIS_SAMPLE_RATE, 1000.0, 0.0001);
        let (lufs, rms, _) = compute_gated_loudness(&inaudible, &cancel).unwrap();
        assert_eq!((lufs, rms), (-70.0, -70.0));
        assert!(compute_gated_loudness(&loud, &AtomicBool::new(true)).is_none());
    }

    #[test]
    fn k_weighting_attenuates_sub_bass_and_boosts_the_high_band() {
        let cancel = AtomicBool::new(false);
        let lufs = |frequency| {
            compute_gated_loudness(&tone(2.0, ANALYSIS_SAMPLE_RATE, frequency, 0.5), &cancel)
                .unwrap()
                .0
        };
        let mid = lufs(1000.0);
        assert!(mid - lufs(40.0) > 5.0);
        assert!(lufs(8000.0) - mid > 2.0);
    }

    #[test]
    fn stereo_loudness_and_peak_preserve_antiphase_and_channel_power() {
        let decode = |right_gain| {
            decode_audio_window(
                Box::new(Cursor::new(wav_stereo_tone(
                    4, 48_000, 1000.0, 16_384.0, right_gain,
                ))),
                Some("wav"),
                SegmentKind::Intro,
                None,
                &Arc::new(AtomicBool::new(false)),
            )
            .expect("stereo tone")
        };
        let same = decode(1.0);
        let opposite = decode(-1.0);
        let left_only = decode(0.0);
        // A 1kHz sine with a 0.5 sample peak is about -9.05 LUFS per channel.
        assert!((same.integrated_lufs + 6.05).abs() < 0.15, "{same:?}");
        assert!((same.peak_linear - 0.5).abs() <= 1.0 / 32_768.0);
        assert_eq!(same.peak_linear, opposite.peak_linear);
        assert_eq!(same.peak_linear, left_only.peak_linear);
        assert!((same.integrated_lufs - opposite.integrated_lufs).abs() < 1e-5);
        assert!((same.active_rms_db - opposite.active_rms_db).abs() < 1e-5);
        assert!((same.median_rms_db - opposite.median_rms_db).abs() < 1e-5);
        assert!((same.active_rms_db + 6.0206).abs() < 0.01);
        assert!((same.median_rms_db + 6.0206).abs() < 0.01);
        assert!((same.integrated_lufs - left_only.integrated_lufs - 3.0103).abs() < 0.01);
        assert!((same.active_rms_db - left_only.active_rms_db - 3.0103).abs() < 0.01);
        assert!((same.median_rms_db - left_only.median_rms_db - 3.0103).abs() < 0.01);
        assert_finite(&opposite);
    }

    #[test]
    fn multichannel_loudness_sums_independent_channel_powers() {
        let cancel = AtomicBool::new(false);
        let pcm = tone(2.0, 48_000, 1000.0, 0.2);
        let mono = measure_mono_loudness(&pcm, 48_000, &cancel).unwrap();
        let mut meter = LoudnessMeter::new(48_000, 4);
        for sample in pcm {
            meter.push_frame([sample, -sample, sample, 0.0].into_iter());
        }
        let multi = meter.finish(&cancel).unwrap();
        let three_channels_db = 10.0 * 3.0_f32.log10();
        assert!((multi.integrated_lufs - mono.integrated_lufs - three_channels_db).abs() < 1e-4);
        assert!((multi.active_rms_db - mono.active_rms_db - three_channels_db).abs() < 1e-4);
        assert!((multi.median_rms_db - mono.median_rms_db - three_channels_db).abs() < 1e-4);
        assert_eq!(multi.peak_linear, mono.peak_linear);
    }

    #[test]
    fn original_rate_loudness_and_peak_survive_proxy_downsampling() {
        let pcm = tone(2.0, 48_000, 18_000.0, 0.8);
        let analysis = analyze_pcm_segment(
            &pcm,
            48_000,
            SegmentKind::Intro,
            0.0,
            2.0,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!((analysis.peak_linear - 0.8).abs() < 1e-6);
        assert!((analysis.active_rms_db + 4.9485).abs() < 0.01);
        assert!((analysis.median_rms_db + 4.9485).abs() < 0.01);
        assert!(analysis.integrated_lufs > -3.0, "{analysis:?}");
        let sanitized =
            measure_mono_loudness(&[f32::MAX, f32::NAN, -2.0], 48_000, &AtomicBool::new(false))
                .unwrap();
        assert_eq!(sanitized.peak_linear, 1.0);
    }

    #[test]
    fn ending_classification_distinguishes_hard_ringout_and_fadeout() {
        let pcm = tone(20.0, ANALYSIS_SAMPLE_RATE, 440.0, 0.7);
        let hard = analyze(&pcm, SegmentKind::Outro, 80.0);
        assert_eq!(hard.ending_kind, MixEndingKind::Hard, "{hard:?}");
        let mut abrupt_with_silence = pcm.clone();
        abrupt_with_silence.resize(pcm.len() + 2 * ANALYSIS_SAMPLE_RATE as usize, 0.0);
        assert_eq!(
            analyze(&abrupt_with_silence, SegmentKind::Outro, 80.0).ending_kind,
            MixEndingKind::Hard
        );
        for (decay_sec, expected) in [(2.5, MixEndingKind::RingOut), (7.0, MixEndingKind::FadeOut)]
        {
            let mut faded = pcm.clone();
            for (index, sample) in faded.iter_mut().enumerate() {
                let time = index as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
                *sample *= ((20.0 - time) / decay_sec).clamp(0.0, 1.0) as f32;
            }
            let analysis = analyze(&faded, SegmentKind::Outro, 80.0);
            assert_eq!(
                analysis.ending_kind, expected,
                "decay={decay_sec}: {analysis:?}"
            );
        }
        assert_eq!(
            analyze(
                &pcm[..ANALYSIS_SAMPLE_RATE as usize],
                SegmentKind::Intro,
                0.0
            )
            .ending_kind,
            MixEndingKind::Unknown
        );
    }

    #[test]
    fn tempo_steady_span_finds_steady_region_and_rejects_drifting_beats() {
        let mut beats = vec![0.0, 0.38, 0.99, 1.31, 1.95];
        beats.extend(
            (0..18)
                .filter(|&index| index != 9)
                .map(|index| 10.0 + index as f64 * 0.5),
        );
        beats.extend([19.23, 19.9]);
        assert_eq!(find_tempo_steady_span(&beats, 120.0), Some((10.0, 18.5)));
        let mut drifting = vec![0.0];
        for index in 0..20 {
            let bpm = 100.0 + 40.0 * index as f64 / 19.0;
            drifting.push(drifting.last().copied().unwrap() + 60.0 / bpm);
        }
        assert_eq!(find_tempo_steady_span(&drifting, 120.0), None);
        let twice_missed: Vec<_> = (0..20)
            .filter(|index| ![3, 12].contains(index))
            .map(|index| index as f64 * 0.5)
            .collect();
        assert_eq!(
            find_tempo_steady_span(&twice_missed, 120.0),
            Some((2.0, 9.5))
        );
        assert_eq!(find_tempo_steady_span(&beats[..7], 120.0), None);
        assert_eq!(find_tempo_steady_span(&beats, 0.0), None);
        assert_eq!(find_tempo_steady_span(&beats, f32::NAN), None);
        assert_eq!(find_tempo_steady_span(&[f64::NAN; 8], 120.0), None);
        assert_eq!(find_tempo_steady_span(&[0.0; 8], 120.0), None);
    }

    #[test]
    fn merge_vocal_spans_prefers_sanitized_lyric_spans_over_audio_proxy() {
        let audio = [(0.0, 100.0)];
        let lyrics = [
            (8.0, 9.0),
            (5.0, 6.0),
            (5.9, 6.2),
            (6.65, 7.0),
            (f64::NAN, 4.0),
            (1.0, f64::INFINITY),
            (4.0, 3.0),
            (4.0, 4.0),
        ];
        assert_eq!(
            merge_vocal_spans(&audio, &lyrics),
            vec![(5.0, 7.0), (8.0, 9.0)]
        );
        assert_eq!(
            merge_vocal_spans(&[(5.0, 6.0), (1.0, 2.0), (2.4, 3.0), (0.0, f64::NAN)], &[]),
            vec![(1.0, 3.0), (5.0, 6.0)]
        );
        assert!(merge_vocal_spans(&audio, &[(f64::NAN, 1.0)]).is_empty());
        // Valid short lyric syllables are not dropped by the audio blip filter.
        assert_eq!(merge_vocal_spans(&audio, &[(2.0, 2.1)]), vec![(2.0, 2.1)]);
    }

    #[test]
    fn vocal_spans_merge_short_gaps_drop_blips_and_gate_quiet_frames() {
        let frame_sec = HOP_SIZE as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
        let count = (8.0 / frame_sec).ceil() as usize;
        let mut vocal = vec![0.0; count];
        let mut rms = vec![-12.0; count];
        for index in 0..count {
            let time = index as f64 * frame_sec;
            if (1.0..1.1).contains(&time)
                || (2.0..2.6).contains(&time)
                || (2.9..3.5).contains(&time)
                || (5.0..5.7).contains(&time)
                || time >= 7.0
            {
                vocal[index] = 0.9;
            }
            if (5.0..5.7).contains(&time) {
                rms[index] = -42.0;
            }
        }
        let spans = extract_vocal_spans(&vocal, &rms, 0.5, 80.0, 8.0);
        assert_eq!(spans.len(), 2, "{spans:?}");
        assert!((spans[0].0 - 82.0).abs() < frame_sec);
        assert!((spans[0].1 - 83.5).abs() < frame_sec);
        assert!((spans[1].0 - 87.0).abs() < frame_sec);
        assert_eq!(spans[1].1, 88.0);
        let vocal: Vec<_> = (0..(60.0 / frame_sec).ceil() as usize)
            .map(|index| {
                if (index as f64 * frame_sec).fract() < 0.5 {
                    0.9
                } else {
                    0.0
                }
            })
            .collect();
        assert_eq!(
            extract_vocal_spans(&vocal, &vec![-12.0; vocal.len()], 0.5, 0.0, 60.0).len(),
            MAX_VOCAL_SPANS
        );
    }

    #[test]
    fn analysis_cache_persists_across_reopen_and_invalidates_v6() {
        assert_eq!(ANALYZER_VERSION, 7);
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("lx_analysis_cache_{}_{unique}", std::process::id()));
        let path = dir.join("analysis.db");
        let value = analyze(
            &tone(1.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.5),
            SegmentKind::Intro,
            0.0,
        );
        assert!(!value.energy_curve_db_10hz.is_empty());
        let mut v6_value = serde_json::to_value(&value).unwrap();
        assert!(v6_value
            .as_object_mut()
            .unwrap()
            .remove("loopUnits")
            .is_some());
        let v6_json = serde_json::to_string(&v6_value).unwrap();
        let v6 = serde_json::from_str::<SegmentAnalysis>(&v6_json).unwrap();
        assert!(v6.loop_units.is_empty());
        assert_eq!(v6, value);
        let mut legacy_value = serde_json::to_value(&value).unwrap();
        for field in [
            "barChromas",
            "drumActivity10hz",
            "bassActivity10hz",
            "vocalActivity10hz",
            "lowBandRmsDb",
            "phraseBoundariesSec",
            "loopUnits",
        ] {
            assert!(legacy_value
                .as_object_mut()
                .unwrap()
                .remove(field)
                .is_some());
        }
        let legacy_json = serde_json::to_string(&legacy_value).unwrap();
        let legacy = serde_json::from_str::<SegmentAnalysis>(&legacy_json).unwrap();
        assert_eq!(legacy.energy_curve_db_10hz, value.energy_curve_db_10hz);
        assert!(legacy.bar_chromas.is_empty());
        assert!(legacy.drum_activity_10hz.is_empty());
        assert!(legacy.bass_activity_10hz.is_empty());
        assert!(legacy.vocal_activity_10hz.is_empty());
        assert_eq!(legacy.low_band_rms_db, -70.0);
        assert!(legacy.phrase_boundaries_sec.is_empty());
        assert!(legacy.loop_units.is_empty());
        {
            let db = Arc::new(SqliteDb::open(&path).unwrap());
            db.save_audio_analysis("old", "intro", 5, &legacy_json)
                .unwrap();
            db.save_audio_analysis("v6", "intro", 6, &v6_json).unwrap();
            db.save_audio_analysis("corrupt", "intro", ANALYZER_VERSION, "not-json")
                .unwrap();
            let cache = AnalysisCache::with_db(1, db);
            cache.insert("track".into(), SegmentKind::Intro, value.clone());
            cache.insert("evict".into(), SegmentKind::Intro, value.clone());
            assert_eq!(cache.get("track", SegmentKind::Intro), Some(value.clone()));
        }
        {
            let db = Arc::new(SqliteDb::open(&path).unwrap());
            let cache = AnalysisCache::with_db(1, Arc::clone(&db));
            assert!(cache.entries.lock().is_empty());
            assert_eq!(cache.get("track", SegmentKind::Intro), Some(value.clone()));
            assert!(cache.get("track", SegmentKind::Outro).is_none());
            assert!(cache.get("old", SegmentKind::Intro).is_none());
            assert!(cache.get("v6", SegmentKind::Intro).is_none());
            assert!(cache.get("corrupt", SegmentKind::Intro).is_none());
            assert_eq!(cache.entries.lock().len(), 1);
            db.clear_audio_analysis_cache().unwrap();
            // A disk hit was promoted, and is still available without the row.
            assert_eq!(cache.get("track", SegmentKind::Intro), Some(value.clone()));
            cache.clear();
            assert!(cache.get("track", SegmentKind::Intro).is_none());
            let disk_only = AnalysisCache::with_db(0, Arc::clone(&db));
            disk_only.insert("disk-only".into(), SegmentKind::Intro, value.clone());
            assert_eq!(
                disk_only.get("disk-only", SegmentKind::Intro),
                Some(value.clone())
            );
            assert!(disk_only.entries.lock().is_empty());
            disk_only.clear();
            assert!(disk_only.get("disk-only", SegmentKind::Intro).is_none());
            // Persistence errors must not prevent a RAM insert or become panics.
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch("DROP TABLE audio_analysis_cache")
                .unwrap();
            cache.insert("ram-only".into(), SegmentKind::Intro, value.clone());
            assert_eq!(cache.get("ram-only", SegmentKind::Intro), Some(value));
            assert!(cache.get("absent", SegmentKind::Intro).is_none());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_120_bpm_and_downbeats_from_synthetic_click_track() {
        let analysis = analyze(&click_track(120.0), SegmentKind::Outro, 80.0);
        assert!(
            (analysis.bpm - 120.0).abs() < 2.0,
            "bpm={} confidence={}",
            analysis.bpm,
            analysis.bpm_confidence
        );
        assert!(
            analysis.bpm_confidence > 0.5,
            "confidence={}",
            analysis.bpm_confidence
        );
        assert!(
            analysis.beats_sec.len() >= 35,
            "beats={:?}",
            analysis.beats_sec
        );
        for pair in analysis.beats_sec.windows(2) {
            assert!(
                ((pair[1] - pair[0]) - 0.5).abs() < 0.05,
                "beats={:?}",
                analysis.beats_sec
            );
        }
        for (index, &time) in analysis.beats_sec.iter().enumerate() {
            let beat = ((time - 80.0) / 0.5).round() as usize;
            assert!((time - (80.0 + beat as f64 * 0.5)).abs() < 0.07);
            assert_eq!(
                index % 4 == analysis.downbeat_phase,
                beat % 4 == 0,
                "phase={} beats={:?}",
                analysis.downbeat_phase,
                analysis.beats_sec
            );
        }
        assert_finite(&analysis);
    }

    #[test]
    fn detects_128_bpm_click_track() {
        let analysis = analyze(&click_track(128.0), SegmentKind::Intro, 0.0);
        assert!(
            (analysis.bpm - 128.0).abs() < 2.0,
            "bpm={} confidence={}",
            analysis.bpm,
            analysis.bpm_confidence
        );
        assert!(
            analysis.bpm_confidence > 0.5,
            "confidence={}",
            analysis.bpm_confidence
        );
        assert!(analysis.beats_sec.len() >= 38);
        for pair in analysis.beats_sec.windows(2) {
            assert!(((pair[1] - pair[0]) - 60.0 / 128.0).abs() < 0.05);
        }
        assert_finite(&analysis);
    }

    #[test]
    fn detects_leading_and_trailing_silence_boundaries() {
        let mut intro = vec![0.0; (3.5 * f64::from(ANALYSIS_SAMPLE_RATE)) as usize];
        intro.extend(tone(10.0, ANALYSIS_SAMPLE_RATE, 440.0, 0.5));
        let analysis = analyze(&intro, SegmentKind::Intro, 0.0);
        assert!(
            (3.3..3.8).contains(&analysis.effective_boundary_sec),
            "boundary={}",
            analysis.effective_boundary_sec
        );
        let mut outro = tone(10.0, ANALYSIS_SAMPLE_RATE, 440.0, 0.5);
        outro.extend(vec![0.0; 4 * ANALYSIS_SAMPLE_RATE as usize]);
        let analysis = analyze(&outro, SegmentKind::Outro, 120.0);
        assert!(
            (129.7..130.3).contains(&analysis.effective_boundary_sec),
            "boundary={}",
            analysis.effective_boundary_sec
        );
    }

    #[test]
    fn distinguishes_abrupt_outro_vs_natural_fadeout() {
        let pcm = tone(20.0, ANALYSIS_SAMPLE_RATE, 440.0, 0.9);
        let abrupt = analyze(&pcm, SegmentKind::Outro, 100.0);
        assert!(
            abrupt.boundary_energy_rel_db > -3.5,
            "abrupt={}",
            abrupt.boundary_energy_rel_db
        );
        let mut faded = pcm;
        for (index, value) in faded.iter_mut().enumerate() {
            let time = index as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
            *value *= ((20.0 - time) / 8.0).clamp(0.0, 1.0) as f32;
        }
        let fade = analyze(&faded, SegmentKind::Outro, 100.0);
        assert!(
            fade.boundary_energy_rel_db < -6.0,
            "fade={}",
            fade.boundary_energy_rel_db
        );
        assert!(
            fade.energy_transition_sec < fade.effective_boundary_sec - 2.0,
            "transition={} boundary={}",
            fade.energy_transition_sec,
            fade.effective_boundary_sec
        );
    }

    fn triad(frequencies: &[f64]) -> Vec<f32> {
        (0..8 * ANALYSIS_SAMPLE_RATE as usize)
            .map(|index| {
                let time = index as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
                frequencies
                    .iter()
                    .map(|frequency| {
                        0.18 * (std::f64::consts::TAU * frequency * time).sin()
                            + 0.09 * (std::f64::consts::TAU * frequency * 2.0 * time).sin()
                            + 0.03 * (std::f64::consts::TAU * frequency * 3.0 * time).sin()
                    })
                    .sum::<f64>() as f32
            })
            .collect()
    }

    fn mean_activity(values: &[f32]) -> f32 {
        values.iter().sum::<f32>() / values.len().max(1) as f32
    }

    #[test]
    fn loop_units_find_clean_120_bpm_instrumental_outro() {
        let pcm = repeating_instrumental_outro();
        let analysis = analyze(&pcm, SegmentKind::Outro, 80.0);
        assert!((analysis.bpm - 120.0).abs() < 2.0, "bpm={}", analysis.bpm);
        assert!(analysis.beats_sec.len() >= 8 && analysis.bpm_confidence >= 0.45);
        assert!(
            analysis.vocal_spans.is_empty(),
            "{:?}",
            analysis.vocal_spans
        );
        assert!(!analysis.loop_units.is_empty());
        for unit in &analysis.loop_units {
            assert!(unit.confidence > 0.75, "{unit:?}");
            assert!(((unit.end_sec - unit.start_sec) - f64::from(unit.beats) * 0.5).abs() < 0.12);
            assert!(analysis.beats_sec.contains(&unit.start_sec));
            assert!(analysis.beats_sec.contains(&unit.end_sec));
        }
        let features = spectral_features(&pcm, &AtomicBool::new(false)).unwrap();
        // Exercise both musical lengths before the non-overlap selector picks
        // its best four; a selected two-bar unit can cover a one-bar candidate.
        for beats in [4, 8] {
            let unit = (0..analysis.beats_sec.len())
                .find_map(|index| loop_unit_candidate(&analysis, &features, index, beats))
                .expect("clean repeated bass and drums should support one and two bars");
            assert_eq!(usize::from(unit.beats), beats);
            assert!(unit.confidence > 0.75, "{unit:?}");
            assert!(((unit.end_sec - unit.start_sec) - beats as f64 * 0.5).abs() < 0.12);
        }
        assert_finite(&analysis);
    }

    #[test]
    fn loop_units_exclude_vocal_outros() {
        let mut pcm = click_track(120.0);
        for (index, sample) in pcm.iter_mut().enumerate() {
            let t = index as f64 / f64::from(ANALYSIS_SAMPLE_RATE);
            *sample = 0.75 * *sample
                + (0.14 * (std::f64::consts::TAU * 110.0 * t).sin()
                    + 0.22 * (std::f64::consts::TAU * 700.0 * t).sin()
                    + 0.09 * (std::f64::consts::TAU * 1400.0 * t).sin()) as f32;
        }
        let analysis = analyze(&pcm, SegmentKind::Outro, 80.0);
        assert!(
            analysis.beats_sec.len() >= 8 && analysis.bpm_confidence >= 0.45,
            "beats={} conf={}",
            analysis.beats_sec.len(),
            analysis.bpm_confidence
        );
        assert!(!analysis.vocal_spans.is_empty());
        assert!(analysis.loop_units.is_empty(), "{:?}", analysis.loop_units);
        assert_finite(&analysis);
    }

    #[test]
    fn loop_units_reject_any_vocal_overlap_and_strict_activity_energy_thresholds() {
        let pcm = repeating_instrumental_outro();
        let cancel = AtomicBool::new(false);
        let features = spectral_features(&pcm, &cancel).unwrap();
        let mut analysis = analyze(&pcm, SegmentKind::Outro, 80.0);
        let (index, unit) = (0..analysis.beats_sec.len())
            .find_map(|index| {
                loop_unit_candidate(&analysis, &features, index, 4).map(|unit| (index, unit))
            })
            .unwrap();
        // Even a brief lyric interval strictly inside the window disqualifies it.
        let middle = (unit.start_sec + unit.end_sec) * 0.5;
        analysis.vocal_spans = vec![(middle, middle + 0.005)];
        assert!(loop_unit_candidate(&analysis, &features, index, 4).is_none());
        analysis.vocal_spans.clear();
        analysis.vocal_activity_10hz.fill(0.35);
        assert!(loop_unit_candidate(&analysis, &features, index, 4).is_none());
        analysis.vocal_activity_10hz.fill(0.0);
        let first_bin = ((unit.start_sec - analysis.window_offset_sec) * 10.0).floor() as usize;
        analysis.vocal_activity_10hz[first_bin] = 0.55;
        assert!(loop_unit_candidate(&analysis, &features, index, 4).is_none());
        analysis.vocal_activity_10hz.fill(0.0);
        analysis.energy_curve_db_10hz.fill(-36.0);
        assert!(detect_loop_units(&analysis, &features, &cancel)
            .unwrap()
            .is_empty());
        analysis.energy_curve_db_10hz.fill(-90.0);
        assert!(detect_loop_units(&analysis, &features, &cancel)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn loop_units_ignore_intro_silence_and_faded_outros() {
        let pcm = repeating_instrumental_outro();
        let intro = analyze(&pcm, SegmentKind::Intro, 0.0);
        assert!(intro.beats_sec.len() >= 8 && intro.bpm_confidence >= 0.45);
        assert!(intro.loop_units.is_empty());
        let silence = analyze(&vec![0.0; pcm.len()], SegmentKind::Outro, 80.0);
        assert!(silence.loop_units.is_empty());
        let mut faded = pcm;
        let length = faded.len() as f32;
        for (index, sample) in faded.iter_mut().enumerate() {
            *sample *= 0.001 * (1.0 - index as f32 / length);
        }
        let faded = analyze(&faded, SegmentKind::Outro, 80.0);
        assert!(faded
            .energy_curve_db_10hz
            .iter()
            .all(|&level| level < -36.0));
        assert!(faded.loop_units.is_empty());
        for analysis in [&intro, &silence, &faded] {
            assert_finite(analysis);
        }
    }

    #[test]
    fn loop_units_require_reliable_beats_and_honor_cancellation() {
        let pcm = repeating_instrumental_outro();
        let cancel = AtomicBool::new(false);
        let features = spectral_features(&pcm, &cancel).unwrap();
        let mut analysis = analyze(&pcm, SegmentKind::Outro, 80.0);
        assert!(!analysis.loop_units.is_empty());
        assert!(detect_loop_units(&analysis, &features, &AtomicBool::new(true)).is_none());
        for confidence in [0.449, f32::NAN] {
            analysis.bpm_confidence = confidence;
            assert!(detect_loop_units(&analysis, &features, &cancel)
                .unwrap()
                .is_empty());
        }
        analysis.bpm_confidence = 1.0;
        analysis.beats_sec.truncate(7);
        assert!(detect_loop_units(&analysis, &features, &cancel)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn bar_chromas_distinguish_chord_changes() {
        let mut pcm = triad(&[523.251131, 659.255114, 783.990872]);
        pcm.extend(triad(&[554.365262, 739.988845, 932.327523]));
        let analysis = analyze(&pcm, SegmentKind::Outro, 100.0);
        let first = analysis
            .bar_chromas
            .iter()
            .find(|(time, _)| (101.0..106.0).contains(time))
            .unwrap()
            .1;
        let second = analysis
            .bar_chromas
            .iter()
            .find(|(time, _)| (110.0..114.0).contains(time))
            .unwrap()
            .1;
        let similarity = first
            .iter()
            .zip(second)
            .map(|(left, right)| left * right)
            .sum::<f32>();
        assert!(similarity < 0.6, "chroma similarity={similarity}");
        let chord_strength = |chroma: &[f32; 12], pitches: [usize; 3]| {
            pitches.into_iter().map(|pitch| chroma[pitch]).sum::<f32>()
        };
        assert!(chord_strength(&first, [0, 4, 7]) > chord_strength(&second, [0, 4, 7]) + 0.5);
        assert!(chord_strength(&second, [1, 6, 10]) > chord_strength(&first, [1, 6, 10]) + 0.5);
        assert_finite(&analysis);
    }

    #[test]
    fn bar_chromas_use_downbeat_phase_and_two_second_fallback() {
        let cancel = AtomicBool::new(false);
        let features =
            spectral_features(&vec![0.0; 10 * ANALYSIS_SAMPLE_RATE as usize], &cancel).unwrap();
        let beats: Vec<f64> = (0..20).map(|index| 40.25 + index as f64 * 0.5).collect();
        let blocks = bar_features(&features, &beats, 0.35, 2, 40.0, 10.0, &cancel).unwrap();
        let starts: Vec<f64> = blocks.iter().map(|block| block.start_sec).collect();
        assert_eq!(starts, vec![40.0, 41.25, 43.25, 45.25, 47.25, 49.25]);
        assert!(blocks.iter().all(|block| block.chroma == [0.0; 12]));
        assert!(blocks[1].is_four_bar_start && blocks[5].is_four_bar_start);
        for (grid, confidence) in [(&beats[..], 0.349), (&beats[..3], 1.0)] {
            let fallback =
                bar_features(&features, grid, confidence, 2, 40.0, 10.0, &cancel).unwrap();
            assert_eq!(
                fallback
                    .iter()
                    .map(|block| block.start_sec)
                    .collect::<Vec<_>>(),
                vec![40.0, 42.0, 44.0, 46.0, 48.0]
            );
        }
        assert!(bar_features(
            &features,
            &beats,
            1.0,
            2,
            40.0,
            10.0,
            &AtomicBool::new(true)
        )
        .is_none());
    }

    #[test]
    fn drum_activity_separates_percussion_from_sustained_chords() {
        let drums = analyze(&click_track(120.0), SegmentKind::Intro, 0.0);
        let pad = analyze(
            &triad(&[261.625565, 329.627557, 391.995436]),
            SegmentKind::Intro,
            0.0,
        );
        let drum_mean = mean_activity(&drums.drum_activity_10hz);
        let pad_mean = mean_activity(&pad.drum_activity_10hz);
        assert!(
            drum_mean > pad_mean + 0.05,
            "drums={drum_mean}, pad={pad_mean}"
        );
        assert!(pad_mean < 0.04, "pad={pad_mean}");
        assert!(
            drums
                .drum_activity_10hz
                .iter()
                .filter(|&&value| value > 0.25)
                .count()
                >= 25
        );
        assert_finite(&drums);
        assert_finite(&pad);
    }

    #[test]
    fn bass_activity_and_low_band_rms_separate_bands_and_gate_silence() {
        let cancel = AtomicBool::new(false);
        let measure = |pcm: &[f32]| {
            analyze_pcm_segment(pcm, 48_000, SegmentKind::Intro, 30.0, 34.0, &cancel).unwrap()
        };
        let low_pcm = tone(4.0, 48_000, 90.0, 0.5);
        let low = measure(&low_pcm);
        let high = measure(&tone(4.0, 48_000, 4000.0, 0.5));
        let quiet = measure(&tone(4.0, 48_000, 90.0, 0.00001));
        let silence = measure(&vec![0.0; 4 * 48_000]);
        assert!(mean_activity(&low.bass_activity_10hz) > 0.8);
        assert!(mean_activity(&high.bass_activity_10hz) < 0.05);
        assert!(
            (low.low_band_rms_db + 9.2).abs() < 0.3,
            "low RMS={}",
            low.low_band_rms_db
        );
        assert!(low.low_band_rms_db > high.low_band_rms_db + 25.0);
        assert_eq!(quiet.low_band_rms_db, -70.0);
        assert_eq!(silence.low_band_rms_db, -70.0);
        assert!(quiet
            .bass_activity_10hz
            .iter()
            .chain(&silence.bass_activity_10hz)
            .all(|&value| value == 0.0));
        let mut padded = vec![0.0; 2 * 48_000];
        padded.extend(&low_pcm);
        padded.extend(vec![0.0; 2 * 48_000]);
        let gated = measure(&padded);
        assert!((gated.low_band_rms_db - low.low_band_rms_db).abs() < 0.3);
        for analysis in [&low, &high, &quiet, &silence, &gated] {
            assert_finite(analysis);
        }
    }

    #[test]
    fn low_band_rms_preserves_antiphase_stereo_and_channel_power() {
        let decode = |right_gain| {
            decode_audio_window(
                Box::new(Cursor::new(wav_stereo_tone(
                    4, 48_000, 80.0, 16_384.0, right_gain,
                ))),
                Some("wav"),
                SegmentKind::Intro,
                None,
                &Arc::new(AtomicBool::new(false)),
            )
            .unwrap()
        };
        let same = decode(1.0);
        let opposite = decode(-1.0);
        let left_only = decode(0.0);
        assert!((same.low_band_rms_db + 6.13).abs() < 0.1);
        assert!((same.low_band_rms_db - opposite.low_band_rms_db).abs() < 1e-6);
        assert!((same.low_band_rms_db - left_only.low_band_rms_db - 3.0103).abs() < 0.001);
        assert!(opposite.energy_curve_10hz.iter().all(|&value| value == 0.0));
        for analysis in [&same, &opposite, &left_only] {
            assert_finite(analysis);
        }
    }

    #[test]
    fn vocal_activity_tracks_mid_band_tonality_and_signal_strength() {
        let mut pcm = vec![0.0; 2 * ANALYSIS_SAMPLE_RATE as usize];
        pcm.extend(tone(2.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.012));
        pcm.extend(tone(2.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.4));
        pcm.extend(tone(2.0, ANALYSIS_SAMPLE_RATE, 6000.0, 0.4));
        let analysis = analyze(&pcm, SegmentKind::Intro, 0.0);
        let curve = &analysis.vocal_activity_10hz;
        let silent = mean_activity(&curve[2..18]);
        let quiet = mean_activity(&curve[24..36]);
        let strong = mean_activity(&curve[44..56]);
        let high = mean_activity(&curve[64..76]);
        assert_eq!(silent, 0.0);
        assert!((0.2..0.7).contains(&quiet), "quiet vocal={quiet}");
        assert!(
            strong > 0.9 && strong > quiet + 0.3,
            "strong={strong}, quiet={quiet}"
        );
        assert!(high < 0.03, "high-band vocal={high}");
        assert_finite(&analysis);
    }

    #[test]
    fn phrase_boundaries_find_harmonic_sections_and_unmetered_energy_changes() {
        let mut chords = triad(&[523.251131, 659.255114, 783.990872]);
        chords.extend(triad(&[554.365262, 739.988845, 932.327523]));
        let harmonic = analyze(&chords, SegmentKind::Outro, 100.0);
        assert!(
            harmonic
                .phrase_boundaries_sec
                .iter()
                .any(|&time| (time - 108.0).abs() < 0.25),
            "harmonic boundaries={:?}",
            harmonic.phrase_boundaries_sec
        );
        let mut pcm = tone(16.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.5);
        for sample in &mut pcm[..(9.3 * f64::from(ANALYSIS_SAMPLE_RATE)) as usize] {
            *sample *= 0.12;
        }
        let energy = analyze(&pcm, SegmentKind::Outro, 100.0);
        assert!(energy.bpm_confidence < 0.35);
        assert!(
            energy
                .phrase_boundaries_sec
                .iter()
                .any(|&time| (time - 109.3).abs() < 0.25),
            "energy boundaries={:?}",
            energy.phrase_boundaries_sec
        );
        assert_finite(&harmonic);
        assert_finite(&energy);
    }

    #[test]
    fn phrase_boundaries_snap_to_downbeats_and_four_bar_grid() {
        let cancel = AtomicBool::new(false);
        let mut pcm = triad(&[523.251131, 659.255114, 783.990872]);
        pcm.extend(triad(&[554.365262, 739.988845, 932.327523]));
        let features = spectral_features(&pcm, &cancel).unwrap();
        let beats: Vec<f64> = (0..32).map(|index| 100.25 + index as f64 * 0.5).collect();
        let blocks = bar_features(&features, &beats, 0.9, 0, 100.0, 16.0, &cancel).unwrap();
        let boundaries =
            detect_phrase_boundaries(&features, &blocks, true, 100.0, 16.0, &cancel).unwrap();
        assert!(
            boundaries.iter().any(|&time| (time - 108.25).abs() < 1e-9),
            "boundaries={boundaries:?}"
        );
        assert!(boundaries.iter().all(|time| beats
            .iter()
            .step_by(4)
            .any(|beat| (time - beat).abs() < 1e-9)));
        assert!(detect_phrase_boundaries(
            &features,
            &blocks,
            true,
            100.0,
            16.0,
            &AtomicBool::new(true)
        )
        .is_none());
    }

    #[test]
    fn stationary_tones_do_not_create_phrase_boundaries_at_window_edges() {
        let pcm = tone(16.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.5);
        let analysis = analyze(&pcm, SegmentKind::Outro, 100.0);
        assert!(
            analysis.phrase_boundaries_sec.is_empty(),
            "{:?}",
            analysis.phrase_boundaries_sec
        );
        let cancel = AtomicBool::new(false);
        let features = spectral_features(&pcm, &cancel).unwrap();
        let beats: Vec<f64> = (0..32).map(|index| 100.25 + index as f64 * 0.5).collect();
        let blocks = bar_features(&features, &beats, 0.9, 0, 100.0, 16.0, &cancel).unwrap();
        let boundaries =
            detect_phrase_boundaries(&features, &blocks, true, 100.0, 16.0, &cancel).unwrap();
        assert!(boundaries.is_empty(), "{boundaries:?}");
    }

    #[test]
    fn activity_curves_align_with_original_rate_partial_hops() {
        for rate in [8000, 11_025, ANALYSIS_SAMPLE_RATE, 48_000, 96_000] {
            let pcm = tone(1.05, rate, 90.0, 0.5);
            let analysis = analyze_pcm_segment(
                &pcm,
                rate,
                SegmentKind::Outro,
                15.0,
                16.05,
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(
                analysis.energy_curve_db_10hz.len(),
                pcm.len().div_ceil(rate as usize / 10)
            );
            assert_eq!(analysis.drum_activity_10hz.len(), 11);
            assert_finite(&analysis);
        }
    }

    #[test]
    fn detects_c_major_and_a_minor_camelot_keys() {
        let major = analyze(
            &triad(&[261.625565, 329.627557, 391.995436]),
            SegmentKind::Intro,
            0.0,
        );
        assert_eq!(
            major.camelot_key,
            Some(CamelotKey {
                number: 8,
                is_major: true
            }),
            "chroma={:?}",
            major.chroma
        );
        let minor = analyze(
            &triad(&[220.0, 261.625565, 329.627557]),
            SegmentKind::Intro,
            0.0,
        );
        assert_eq!(
            minor.camelot_key,
            Some(CamelotKey {
                number: 8,
                is_major: false
            }),
            "chroma={:?}",
            minor.chroma
        );
        for analysis in [&major, &minor] {
            let norm = analysis
                .chroma
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                .sqrt();
            assert!((norm - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn silent_or_pure_sine_returns_low_bpm_confidence_and_no_nan() {
        for pcm in [
            vec![0.0; 4 * ANALYSIS_SAMPLE_RATE as usize],
            vec![0.5; 4 * ANALYSIS_SAMPLE_RATE as usize],
            tone(20.0, ANALYSIS_SAMPLE_RATE, 440.0, 0.5),
        ] {
            let analysis = analyze(&pcm, SegmentKind::Intro, 0.0);
            assert!(
                analysis.bpm_confidence < 0.35,
                "bpm={} confidence={}",
                analysis.bpm,
                analysis.bpm_confidence
            );
            assert!(analysis.beats_sec.is_empty());
            assert_finite(&analysis);
        }
        let silence = analyze(
            &vec![0.0; ANALYSIS_SAMPLE_RATE as usize],
            SegmentKind::Outro,
            20.0,
        );
        assert_eq!(silence.median_rms_db, -60.0);
        assert_eq!(silence.integrated_lufs, -70.0);
        assert_eq!(silence.active_rms_db, -70.0);
        assert_eq!(silence.peak_linear, 0.0);
        assert_eq!(silence.ending_kind, MixEndingKind::Unknown);
        assert!(silence.vocal_spans.is_empty());
        assert_eq!(silence.tempo_steady_span, None);
        assert_eq!(silence.camelot_key, None);
        assert!(silence.energy_curve_10hz.iter().all(|&value| value == 0.0));
        assert_eq!(silence.effective_boundary_sec, 21.0);
    }

    #[test]
    fn cancel_flag_aborts_cleanly() {
        let cancel = Arc::new(AtomicBool::new(true));
        assert!(analyze_pcm_segment(
            &vec![0.0; ANALYSIS_SAMPLE_RATE as usize],
            ANALYSIS_SAMPLE_RATE,
            SegmentKind::Intro,
            0.0,
            1.0,
            &cancel
        )
        .is_none());
        assert_eq!(
            decode_audio_window(
                Box::new(Cursor::new(Vec::<u8>::new())),
                None,
                SegmentKind::Intro,
                None,
                &cancel
            )
            .expect_err("cancel"),
            CANCELLED
        );
    }

    #[test]
    fn analysis_cache_evicts_lru_at_capacity() {
        let cache = AnalysisCache::new(2);
        let value = analyze(
            &vec![0.0; ANALYSIS_SAMPLE_RATE as usize],
            SegmentKind::Intro,
            0.0,
        );
        cache.insert("one".into(), SegmentKind::Intro, value.clone());
        cache.insert("two".into(), SegmentKind::Intro, value.clone());
        assert_eq!(cache.get("one", SegmentKind::Intro), Some(value.clone()));
        cache.insert("three".into(), SegmentKind::Intro, value.clone());
        assert!(cache.get("two", SegmentKind::Intro).is_none());
        assert!(cache.get("one", SegmentKind::Intro).is_some());
        assert!(cache.get("three", SegmentKind::Intro).is_some());
        cache.insert("one".into(), SegmentKind::Outro, value.clone());
        assert!(cache.get("one", SegmentKind::Intro).is_none());
        assert!(cache.get("one", SegmentKind::Outro).is_some());
        cache.insert("one".into(), SegmentKind::Outro, value);
        assert_eq!(cache.entries.lock().len(), 2);
        cache.clear();
        assert!(cache.get("one", SegmentKind::Outro).is_none());
    }

    #[test]
    fn cache_caps_capacity_and_returns_independent_snapshots() {
        let cache = AnalysisCache::new(usize::MAX);
        let value = analyze(
            &vec![0.0; ANALYSIS_SAMPLE_RATE as usize],
            SegmentKind::Intro,
            0.0,
        );
        for index in 0..65 {
            cache.insert(index.to_string(), SegmentKind::Intro, value.clone());
        }
        assert_eq!(cache.entries.lock().len(), 64);
        assert!(cache.get("0", SegmentKind::Intro).is_none());
        let mut copy = cache.get("1", SegmentKind::Intro).expect("cached");
        copy.energy_curve_10hz[0] = 1.0;
        assert_eq!(cache.get("1", SegmentKind::Intro), Some(value.clone()));
        let disabled = AnalysisCache::new(0);
        disabled.insert("none".into(), SegmentKind::Intro, value);
        assert!(disabled.get("none", SegmentKind::Intro).is_none());
    }

    #[test]
    fn resamples_and_rejects_short_or_invalid_inputs() {
        let cancel = AtomicBool::new(false);
        let pcm = tone(2.0, 48_000, 440.0, 0.5);
        let analysis = analyze_pcm_segment(&pcm, 48_000, SegmentKind::Intro, 5.0, 7.0, &cancel)
            .expect("resampled");
        assert_eq!(analysis.sample_rate, ANALYSIS_SAMPLE_RATE);
        assert!((analysis.window_duration_sec - 2.0).abs() < 1e-6);
        assert!((analysis.median_rms_db + 9.03).abs() < 0.2);
        assert_eq!(analysis.energy_curve_10hz.len(), 20);
        assert_finite(&analysis);
        let upsampled = analyze_pcm_segment(
            &tone(1.0, 8000, 440.0, 0.5),
            8000,
            SegmentKind::Intro,
            0.0,
            1.0,
            &cancel,
        )
        .expect("upsampled");
        assert_eq!(upsampled.window_duration_sec, 1.0);
        for (samples, rate) in [
            (&[][..], 0),
            (&[][..], ANALYSIS_SAMPLE_RATE),
            (&pcm[..100], 48_000),
        ] {
            assert!(
                analyze_pcm_segment(samples, rate, SegmentKind::Intro, 0.0, 0.0, &cancel).is_none()
            );
        }
        let invalid = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX]
            .into_iter()
            .cycle()
            .take(ANALYSIS_SAMPLE_RATE as usize)
            .collect::<Vec<_>>();
        let analysis = analyze_pcm_segment(
            &invalid,
            ANALYSIS_SAMPLE_RATE,
            SegmentKind::Outro,
            f64::NAN,
            f64::INFINITY,
            &cancel,
        )
        .expect("sanitized");
        assert_finite(&analysis);
    }

    #[test]
    fn box_prefilter_reduces_aliasing() {
        let cancel = AtomicBool::new(false);
        let pcm = tone(1.0, 44_100, 15_000.0, 0.8);
        let filtered = resample_mono(&pcm, 44_100, &cancel).expect("resampled");
        let power = filtered
            .iter()
            .map(|&value| f64::from(value).powi(2))
            .sum::<f64>()
            / filtered.len() as f64;
        assert!(power.sqrt() < 0.2, "aliased RMS={}", power.sqrt());
    }

    #[test]
    fn vocal_activity_requires_a_sustained_intro_and_finds_outro() {
        let rate = ANALYSIS_SAMPLE_RATE as usize;
        let mut pcm = vec![0.0; 6 * rate];
        let brief = tone(0.1, ANALYSIS_SAMPLE_RATE, 700.0, 0.5);
        pcm[rate..rate + brief.len()].copy_from_slice(&brief);
        let vocal = tone(2.0, ANALYSIS_SAMPLE_RATE, 700.0, 0.5);
        pcm[3 * rate..5 * rate].copy_from_slice(&vocal);
        let intro = analyze(&pcm, SegmentKind::Intro, 20.0);
        let outro = analyze(&pcm, SegmentKind::Outro, 20.0);
        assert!(
            (22.7..23.4).contains(&intro.vocal_boundary_sec),
            "vocal={}",
            intro.vocal_boundary_sec
        );
        assert_eq!(intro.vocal_spans.len(), 1, "{:?}", intro.vocal_spans);
        assert_eq!(outro.vocal_spans.len(), 1, "{:?}", outro.vocal_spans);
        assert!(
            (24.6..25.3).contains(&outro.vocal_boundary_sec),
            "vocal={}",
            outro.vocal_boundary_sec
        );
    }

    fn wav_stereo(seconds: usize) -> Vec<u8> {
        wav_stereo_tone(seconds, 8000, 440.0, 12_000.0, 1.0)
    }

    fn wav_stereo_tone(
        seconds: usize,
        rate: u32,
        frequency: f64,
        amplitude: f64,
        right_gain: f64,
    ) -> Vec<u8> {
        let data_len = seconds as u32 * rate * 4;
        let mut bytes = Vec::with_capacity(data_len as usize + 44);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for index in 0..seconds * rate as usize {
            let sample = (amplitude
                * (std::f64::consts::TAU * frequency * index as f64 / f64::from(rate)).sin())
                as i16;
            bytes.extend_from_slice(&sample.to_le_bytes());
            bytes.extend_from_slice(&((f64::from(sample) * right_gain) as i16).to_le_bytes());
        }
        bytes
    }

    #[test]
    fn decoder_seeks_outro_and_bounds_intro_window() {
        let wav = wav_stereo(56);
        for (kind, offset) in [(SegmentKind::Intro, 0.0), (SegmentKind::Outro, 8.0)] {
            let result = decode_audio_window(
                Box::new(Cursor::new(wav.clone())),
                Some("wav"),
                kind,
                Some(999.0),
                &Arc::new(AtomicBool::new(false)),
            )
            .expect("decode window");
            assert!(
                (result.window_offset_sec - offset).abs() < 1.0 / 8000.0,
                "offset={}",
                result.window_offset_sec
            );
            assert!(
                (result.window_duration_sec - 48.0).abs() < 0.02,
                "duration={}",
                result.window_duration_sec
            );
            assert_eq!(result.track_duration_sec, 56.0);
            assert_eq!(result.energy_curve_10hz.len(), 480);
            assert!(
                (result.median_rms_db + 8.72).abs() < 0.3,
                "RMS={}",
                result.median_rms_db
            );
            assert_finite(&result);
        }
    }

    // Virtual multi-gigabyte stream: tests can prove that demuxer scans stop
    // without allocating or reading an entire long audio file. MPEG payloads
    // are synthetic zero data; only frame headers are needed for seek tests.
    struct LongMediaSource {
        pattern: Vec<u8>,
        position: u64,
        len: u64,
        bytes_read: Arc<AtomicUsize>,
        seek_calls: Arc<AtomicUsize>,
        cancel_after: Arc<AtomicUsize>,
        cancel: Arc<AtomicBool>,
    }

    impl LongMediaSource {
        fn new(pattern: Vec<u8>, cancel: Arc<AtomicBool>) -> Self {
            Self {
                len: pattern.len() as u64 * 10_000_000,
                pattern,
                position: 0,
                bytes_read: Arc::new(AtomicUsize::new(0)),
                seek_calls: Arc::new(AtomicUsize::new(0)),
                cancel_after: Arc::new(AtomicUsize::new(usize::MAX)),
                cancel,
            }
        }

        fn mp3(cancel: Arc<AtomicBool>) -> Self {
            // MPEG-1 Layer III, 128 kbps, 44.1 kHz, stereo, 417-byte frames.
            let mut frame = vec![0; 417];
            frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
            Self::new(frame, cancel)
        }
    }

    impl Read for LongMediaSource {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let count = output
                .len()
                .min(self.len.saturating_sub(self.position) as usize);
            for (offset, byte) in output[..count].iter_mut().enumerate() {
                *byte = self.pattern[(self.position as usize + offset) % self.pattern.len()];
            }
            self.position += count as u64;
            let total = self.bytes_read.fetch_add(count, Ordering::Relaxed) + count;
            if total >= self.cancel_after.load(Ordering::Relaxed) {
                self.cancel.store(true, Ordering::Release);
            }
            Ok(count)
        }
    }

    impl Seek for LongMediaSource {
        fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
            let position = match from {
                SeekFrom::Start(offset) => i128::from(offset),
                SeekFrom::Current(offset) => i128::from(self.position) + i128::from(offset),
                SeekFrom::End(offset) => i128::from(self.len) + i128::from(offset),
            };
            if !(0..=i128::from(u64::MAX)).contains(&position) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid seek"));
            }
            self.seek_calls.fetch_add(1, Ordering::Relaxed);
            self.position = position as u64;
            Ok(self.position)
        }
    }

    impl MediaSource for LongMediaSource {
        fn is_seekable(&self) -> bool {
            true
        }

        fn byte_len(&self) -> Option<u64> {
            Some(self.len)
        }
    }

    #[test]
    fn bounded_media_source_enforces_probe_read_budget() {
        let cancel = Arc::new(AtomicBool::new(false));
        let source = LongMediaSource::new(vec![0], Arc::clone(&cancel));
        let bytes_read = Arc::clone(&source.bytes_read);
        let bounded = BoundedMediaSource::new(Box::new(source), cancel, 4096);
        let budget = Arc::clone(&bounded.budget);
        let result = symphonia::default::get_probe().format(
            &Hint::new(),
            MediaSourceStream::new(Box::new(bounded), Default::default()),
            &FormatOptions::default(),
            &MetadataOptions::default(),
        );
        assert!(result.is_err());
        assert_eq!(
            budget.check().unwrap_err().to_string(),
            READ_BUDGET_EXCEEDED
        );
        assert_eq!(bytes_read.load(Ordering::Relaxed), 4096);
    }

    #[test]
    fn bounded_media_source_enforces_linear_mp3_seek_budget() {
        let cancel = Arc::new(AtomicBool::new(false));
        let source = LongMediaSource::mp3(Arc::clone(&cancel));
        let bytes_read = Arc::clone(&source.bytes_read);
        let bounded = BoundedMediaSource::new(Box::new(source), cancel, 512 * 1024);
        let budget = Arc::clone(&bounded.budget);
        let mut format = symphonia::default::get_probe()
            .format(
                Hint::new().with_extension("mp3"),
                MediaSourceStream::new(Box::new(bounded), Default::default()),
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .expect("probe synthetic MPEG frames")
            .format;
        assert!(bytes_read.load(Ordering::Relaxed) < 512 * 1024);
        // Exercise Symphonia's real linear scan even though production only
        // requests Coarse. A demuxer must not be able to bypass the I/O limit.
        assert!(format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: Time::from(3600.0),
                    track_id: None,
                },
            )
            .is_err());
        assert_eq!(
            budget.check().unwrap_err().to_string(),
            READ_BUDGET_EXCEEDED
        );
        assert_eq!(bytes_read.load(Ordering::Relaxed), 512 * 1024);
    }

    #[test]
    fn bounded_media_source_cancels_probe_and_linear_mp3_seek() {
        for probing in [true, false] {
            let cancel = Arc::new(AtomicBool::new(false));
            let source = LongMediaSource::mp3(Arc::clone(&cancel));
            let bytes_read = Arc::clone(&source.bytes_read);
            let cancel_after = Arc::clone(&source.cancel_after);
            if probing {
                cancel_after.store(1, Ordering::Relaxed);
            }
            let bounded = BoundedMediaSource::new(Box::new(source), cancel, 512 * 1024);
            let budget = Arc::clone(&bounded.budget);
            let result = symphonia::default::get_probe().format(
                Hint::new().with_extension("mp3"),
                MediaSourceStream::new(Box::new(bounded), Default::default()),
                &FormatOptions::default(),
                &MetadataOptions::default(),
            );
            if probing {
                assert!(result.is_err());
            } else {
                let mut format = result.expect("probe MPEG before cancellation").format;
                cancel_after.store(bytes_read.load(Ordering::Relaxed) + 1, Ordering::Relaxed);
                assert!(format
                    .seek(
                        SeekMode::Accurate,
                        SeekTo::Time {
                            time: Time::from(3600.0),
                            track_id: None,
                        },
                    )
                    .is_err());
            }
            assert_eq!(budget.check().unwrap_err().to_string(), CANCELLED);
            assert!(bytes_read.load(Ordering::Relaxed) < 512 * 1024);
        }
    }

    #[test]
    fn bounded_media_source_preserves_range_seeks_and_cumulative_budget() {
        let cancel = Arc::new(AtomicBool::new(false));
        let source = LongMediaSource::mp3(Arc::clone(&cancel));
        let len = source.len;
        let bytes_read = Arc::clone(&source.bytes_read);
        let seek_calls = Arc::clone(&source.seek_calls);
        let mut bounded = BoundedMediaSource::new(Box::new(source), Arc::clone(&cancel), 1024);
        assert!(bounded.is_seekable());
        assert_eq!(bounded.byte_len(), Some(len));
        assert_eq!(bounded.seek(SeekFrom::End(-500)).unwrap(), len - 500);
        assert_eq!(bounded.read(&mut [0; 500]).unwrap(), 500);
        assert_eq!(bounded.seek(SeekFrom::Start(0)).unwrap(), 0);
        assert_eq!(bounded.read(&mut [0; 1024]).unwrap(), 524);
        let calls = seek_calls.load(Ordering::Relaxed);
        assert_eq!(
            bounded.read(&mut [0]).unwrap_err().to_string(),
            READ_BUDGET_EXCEEDED
        );
        assert!(bounded.seek(SeekFrom::Start(0)).is_err());
        assert_eq!(bytes_read.load(Ordering::Relaxed), 1024);
        assert_eq!(seek_calls.load(Ordering::Relaxed), calls);
        cancel.store(true, Ordering::Release);
        assert_eq!(
            bounded.seek(SeekFrom::Start(0)).unwrap_err().to_string(),
            CANCELLED
        );
        assert_eq!(
            bounded.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::ConnectionAborted
        );
        assert_eq!(seek_calls.load(Ordering::Relaxed), calls);
    }

    struct NonSeekable(Cursor<Vec<u8>>);

    impl Read for NonSeekable {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(output)
        }
    }

    impl Seek for NonSeekable {
        fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "not seekable",
            ))
        }
    }

    impl MediaSource for NonSeekable {
        fn is_seekable(&self) -> bool {
            false
        }
        fn byte_len(&self) -> Option<u64> {
            Some(self.0.get_ref().len() as u64)
        }
    }

    #[test]
    fn decoder_rejects_nonseekable_long_outro_and_empty_audio() {
        let error = decode_audio_window(
            Box::new(NonSeekable(Cursor::new(wav_stereo(56)))),
            Some("wav"),
            SegmentKind::Outro,
            None,
            &Arc::new(AtomicBool::new(false)),
        )
        .expect_err("nonseekable outro");
        assert_eq!(error, "non-seekable source for outro analysis");
        assert!(decode_audio_window(
            Box::new(Cursor::new(wav_stereo(0))),
            Some("wav"),
            SegmentKind::Intro,
            None,
            &Arc::new(AtomicBool::new(false))
        )
        .is_err());
    }
}
