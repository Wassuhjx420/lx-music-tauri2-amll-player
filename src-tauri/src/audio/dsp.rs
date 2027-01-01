use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use signalsmith_stretch_rust::{Config, Stretcher};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayGainMode {
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "track" => Self::Track,
            "album" => Self::Album,
            _ => Self::Off,
        }
    }
}

/// Computes tag-based loudness normalization without modifying the decoded PCM.
/// Missing/invalid gain tags intentionally bypass both normalization and preamp.
pub fn compute_replay_gain_linear(
    mode: ReplayGainMode,
    info: Option<&crate::local_meta::ReplayGainInfo>,
    pre_amp_db: f32,
    prevent_clipping: bool,
) -> f32 {
    let Some(info) = info else {
        return 1.0;
    };
    let (gain_db, peak) = match mode {
        ReplayGainMode::Off => return 1.0,
        ReplayGainMode::Track => (
            info.track_gain_db.or(info.album_gain_db),
            info.track_peak.or(info.album_peak),
        ),
        ReplayGainMode::Album => (
            info.album_gain_db.or(info.track_gain_db),
            info.album_peak.or(info.track_peak),
        ),
    };
    let Some(gain_db) = gain_db.filter(|g| g.is_finite()) else {
        return 1.0;
    };
    let pre_amp_db = if pre_amp_db.is_nan() {
        0.0
    } else {
        pre_amp_db.clamp(-12.0, 12.0)
    };
    let db = (gain_db + pre_amp_db).clamp(-24.0, 24.0);
    let mut lin = 10.0_f32.powf(db / 20.0);
    if prevent_clipping {
        if let Some(p) = peak.filter(|p| p.is_finite() && *p > 0.0) {
            if lin * p > 1.0 {
                lin = (1.0 / p).min(lin);
            }
        }
    }
    lin
}

/// Unity-slope tanh knee above -0.175 dBFS; transparent below it.
#[inline]
pub fn soft_limit_sample(x: f32) -> f32 {
    const KNEE: f32 = 0.98;
    const HEADROOM: f32 = 1.0 - KNEE;
    if !x.is_finite() {
        return 0.0;
    }
    if x.abs() <= KNEE {
        return x;
    }
    let limited = KNEE + HEADROOM * ((x.abs() - KNEE) / HEADROOM).tanh();
    // tanh rounds to 1 for large inputs; keep the f32 result below full scale.
    limited
        .min(f32::from_bits(1.0_f32.to_bits() - 1))
        .copysign(x)
}

/// Stereo-linked peak limiter with a 3 ms delay and box-smoothed lookahead.
/// Construct off the render thread; processing and reset never allocate.
pub struct LookaheadPeakLimiter {
    delay: Vec<[f32; 2]>,
    position: usize,
    ceiling: f32,
    release_coeff: f32,
    // Fixed-capacity monotonic deque of (frame index, target gain).
    minimum: Vec<(u64, f32)>,
    minimum_head: usize,
    minimum_len: usize,
    frame_index: u64,
    gain_history: Vec<f32>,
    gain_sum: f64,
    gain: f64,
}

impl LookaheadPeakLimiter {
    pub fn new(sample_rate: u32) -> Self {
        let lookahead_frames = (sample_rate as f32 * 0.003).round().clamp(16.0, 512.0) as usize;
        Self {
            delay: vec![[0.0; 2]; lookahead_frames],
            position: 0,
            ceiling: 0.977,
            release_coeff: (-1.0 / (0.020 * sample_rate.max(1) as f32)).exp(),
            minimum: vec![(0, 1.0); lookahead_frames],
            minimum_head: 0,
            minimum_len: 0,
            frame_index: 0,
            gain_history: vec![1.0; lookahead_frames],
            gain_sum: lookahead_frames as f64,
            gain: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.delay.fill([0.0; 2]);
        self.position = 0;
        self.minimum.fill((0, 1.0));
        self.minimum_head = 0;
        self.minimum_len = 0;
        self.frame_index = 0;
        self.gain_history.fill(1.0);
        self.gain_sum = self.delay.len() as f64;
        self.gain = 1.0;
    }

    pub fn latency_frames(&self) -> usize {
        self.delay.len()
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        let input = [
            if l.is_finite() { l } else { 0.0 },
            if r.is_finite() { r } else { 0.0 },
        ];
        let delayed = self.delay[self.position];
        self.delay[self.position] = input;
        let peak = input[0].abs().max(input[1].abs());
        let target = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let window = self.delay.len();
        while self.minimum_len > 0
            && self
                .frame_index
                .wrapping_sub(self.minimum[self.minimum_head].0)
                >= window as u64
        {
            self.minimum_head = (self.minimum_head + 1) % window;
            self.minimum_len -= 1;
        }
        while self.minimum_len > 0 {
            let back = (self.minimum_head + self.minimum_len - 1) % window;
            if self.minimum[back].1 < target {
                break;
            }
            self.minimum_len -= 1;
        }
        let back = (self.minimum_head + self.minimum_len) % window;
        self.minimum[back] = (self.frame_index, target);
        self.minimum_len += 1;
        self.frame_index = self.frame_index.wrapping_add(1);

        let minimum = self.minimum[self.minimum_head].1;
        self.gain_sum += minimum as f64 - self.gain_history[self.position] as f64;
        self.gain_history[self.position] = minimum;
        let smoothed = (self.gain_sum / window as f64).clamp(0.0, 1.0);
        // Use the preceding envelope value: its N averaged minima ALL include
        // the sample now leaving the N-frame delay. Using the newly computed
        // value instead would release one frame early on an isolated transient.
        let output_gain = self.gain as f32;
        self.gain = if smoothed < self.gain {
            smoothed
        } else {
            smoothed + self.release_coeff as f64 * (self.gain - smoothed)
        };
        self.position += 1;
        if self.position == window {
            self.position = 0;
        }

        let safety = |sample: f32| {
            if !sample.is_finite() || sample.abs() > 0.999 {
                soft_limit_sample(sample)
            } else {
                sample
            }
        };
        (
            safety(delayed[0] * output_gain),
            safety(delayed[1] * output_gain),
        )
    }

    /// Process complete stereo frames; discard an unmatched trailing sample.
    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        let mut frames = samples.chunks_exact_mut(2);
        for frame in frames.by_ref() {
            let (l, r) = self.process_frame(frame[0], frame[1]);
            frame[0] = l;
            frame[1] = r;
        }
        frames.into_remainder().fill(0.0);
    }
}

pub const EQ_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const EQ_Q: f32 = 1.4;

#[derive(Clone, Copy, Default)]
struct BiquadBand {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: [f32; 2],
    z2: [f32; 2],
    active: bool,
}

impl BiquadBand {
    fn configure(&mut self, sample_rate: f32, freq: f32, gain_db: f32) {
        if !gain_db.is_finite() || gain_db.abs() < 0.01 || freq >= sample_rate * 0.49 {
            self.active = false;
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq / sample_rate.max(1.0));
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * EQ_Q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        let inv_a0 = 1.0 / a0;
        self.b0 = b0 * inv_a0;
        self.b1 = b1 * inv_a0;
        self.b2 = b2 * inv_a0;
        self.a1 = a1 * inv_a0;
        self.a2 = a2 * inv_a0;
        self.active = true;
    }

    #[inline]
    fn process_sample(&mut self, ch: usize, x: f32) -> f32 {
        let y = self.b0 * x + self.z1[ch];
        self.z1[ch] = self.b1 * x - self.a1 * y + self.z2[ch];
        self.z2[ch] = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = [0.0; 2];
        self.z2 = [0.0; 2];
    }
}

pub struct BiquadEq {
    sample_rate: u32,
    gains_db: [f32; 10],
    bands: [BiquadBand; 10],
    any_active: bool,
}

impl BiquadEq {
    pub fn new(sample_rate: u32) -> Self {
        let mut eq = Self {
            sample_rate: sample_rate.max(8000),
            gains_db: [0.0; 10],
            bands: [BiquadBand::default(); 10],
            any_active: false,
        };
        eq.recompute();
        eq
    }

    pub fn set_sample_rate(&mut self, sr: u32) {
        let sr = sr.max(8000);
        if self.sample_rate != sr {
            self.sample_rate = sr;
            self.recompute();
            self.reset();
        }
    }

    pub fn set_gains(&mut self, gains: [f32; 10]) {
        for (dst, src) in self.gains_db.iter_mut().zip(gains) {
            *dst = if src.is_finite() {
                src.clamp(-24.0, 24.0)
            } else {
                0.0
            };
        }
        self.recompute();
    }

    fn recompute(&mut self) {
        let mut any = false;
        let sr = self.sample_rate as f32;
        for (i, band) in self.bands.iter_mut().enumerate() {
            band.configure(sr, EQ_FREQS[i], self.gains_db[i]);
            if band.active {
                any = true;
            }
        }
        self.any_active = any;
    }

    pub fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if !self.any_active {
            return;
        }
        for frame in samples.chunks_exact_mut(2) {
            let mut l = frame[0];
            let mut r = frame[1];
            for band in &mut self.bands {
                if band.active {
                    l = band.process_sample(0, l);
                    r = band.process_sample(1, r);
                }
            }
            frame[0] = l;
            frame[1] = r;
        }
    }
}

pub struct StereoPanner {
    pub enabled: bool,
    pub sound_r: f32,
    pub speed: f32,
    phase_rad: f32,
    sample_rate: f32,
}

impl StereoPanner {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            enabled: false,
            sound_r: 0.5,
            speed: 5.0,
            phase_rad: 0.0,
            sample_rate: sample_rate.max(8000) as f32,
        }
    }

    pub fn set_sample_rate(&mut self, sr: u32) {
        self.sample_rate = sr.max(8000) as f32;
    }

    pub fn set_params(&mut self, enabled: bool, sound_r: f32, speed: f32) {
        self.enabled = enabled;
        self.sound_r = if sound_r.is_finite() {
            sound_r.clamp(0.05, 3.5)
        } else {
            0.5
        };
        self.speed = if speed.is_finite() {
            speed.clamp(0.1, 12.0)
        } else {
            5.0
        };
        if !enabled {
            self.phase_rad = 0.0;
        }
    }

    pub fn reset(&mut self) {
        self.phase_rad = 0.0;
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if !self.enabled {
            return;
        }
        // Original JS incremented by 1 degree every `speed * 10` ms -> full 360 deg in `3.6 * speed` sec
        let cycle_sec = (3.6 * self.speed).max(0.2);
        let step_rad = (2.0 * PI) / (cycle_sec * self.sample_rate);
        let depth = (self.sound_r / 2.0).clamp(0.15, 0.95);

        for frame in samples.chunks_exact_mut(2) {
            let pan = self.phase_rad.sin() * depth;
            // Constant-power L/R pan with subtle distance attenuation when behind
            let angle = (pan * 0.5 + 0.5) * (PI * 0.5);
            let gain_l = angle.cos() * 1.4142;
            let gain_r = angle.sin() * 1.4142;
            frame[0] *= gain_l;
            frame[1] *= gain_r;
            self.phase_rad += step_rad;
            if self.phase_rad >= 2.0 * PI {
                self.phase_rad -= 2.0 * PI;
            }
        }
    }
}

const CONV_BLOCK: usize = 1024;
const CONV_FFT: usize = CONV_BLOCK * 2;
const MAX_IR_SECONDS: usize = 8;

pub struct FftConvolver {
    fft_fwd: Arc<dyn Fft<f32>>,
    fft_inv: Arc<dyn Fft<f32>>,
    ir_spectra: [Vec<Vec<Complex32>>; 2],
    fdl: [Vec<Vec<Complex32>>; 2],
    fdl_head: usize,
    in_buf: [Vec<f32>; 2],
    overlap: [Vec<f32>; 2],
    in_fill: usize,
    time_scratch: Vec<Complex32>,
    accum_scratch: Vec<Complex32>,
    out_queue: Vec<f32>,
    pub main_gain: f32,
    pub send_gain: f32,
    pub active: bool,
}

impl FftConvolver {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(CONV_FFT);
        let fft_inv = planner.plan_fft_inverse(CONV_FFT);
        Self {
            fft_fwd,
            fft_inv,
            ir_spectra: [Vec::new(), Vec::new()],
            fdl: [Vec::new(), Vec::new()],
            fdl_head: 0,
            in_buf: [vec![0.0; CONV_BLOCK], vec![0.0; CONV_BLOCK]],
            overlap: [vec![0.0; CONV_BLOCK], vec![0.0; CONV_BLOCK]],
            in_fill: 0,
            time_scratch: vec![Complex32::new(0.0, 0.0); CONV_FFT],
            accum_scratch: vec![Complex32::new(0.0, 0.0); CONV_FFT],
            out_queue: Vec::new(),
            main_gain: 1.0,
            send_gain: 0.0,
            active: false,
        }
    }

    pub fn clear_ir(&mut self) {
        self.active = false;
        self.ir_spectra = [Vec::new(), Vec::new()];
        self.fdl = [Vec::new(), Vec::new()];
        self.out_queue = Vec::new();
        self.out_queue.shrink_to_fit();
        self.reset();
        self.shrink_unused_buffers();
    }

    /// Releases large convolution buffers when the convolver is inactive.
    /// Safe to call at any time; active convolution data is left untouched so
    /// audio quality and latency are unaffected.
    pub fn shrink_unused_buffers(&mut self) {
        if self.active {
            return;
        }
        self.ir_spectra = [Vec::new(), Vec::new()];
        self.fdl = [Vec::new(), Vec::new()];
        self.out_queue = Vec::new();
        self.out_queue.shrink_to_fit();
        for ch in 0..2 {
            self.in_buf[ch] = Vec::new();
            self.overlap[ch] = Vec::new();
        }
        self.time_scratch = Vec::new();
        self.accum_scratch = Vec::new();
        self.in_fill = 0;
        self.fdl_head = 0;
    }

    /// Re-allocates the fixed-size work buffers that `shrink_unused_buffers`
    /// releases while inactive.
    fn ensure_buffers(&mut self) {
        for ch in 0..2 {
            if self.in_buf[ch].len() != CONV_BLOCK {
                self.in_buf[ch] = vec![0.0; CONV_BLOCK];
            }
            if self.overlap[ch].len() != CONV_BLOCK {
                self.overlap[ch] = vec![0.0; CONV_BLOCK];
            }
        }
        if self.time_scratch.len() != CONV_FFT {
            self.time_scratch = vec![Complex32::new(0.0, 0.0); CONV_FFT];
        }
        if self.accum_scratch.len() != CONV_FFT {
            self.accum_scratch = vec![Complex32::new(0.0, 0.0); CONV_FFT];
        }
    }

    pub fn set_gains(&mut self, main_gain: f32, send_gain: f32) {
        self.main_gain = if main_gain.is_finite() {
            main_gain.clamp(0.0, 8.0)
        } else {
            1.0
        };
        self.send_gain = if send_gain.is_finite() {
            send_gain.clamp(0.0, 8.0)
        } else {
            0.0
        };
    }

    pub fn reset(&mut self) {
        for ch in 0..2 {
            self.in_buf[ch].fill(0.0);
            self.overlap[ch].fill(0.0);
            for slot in &mut self.fdl[ch] {
                slot.fill(Complex32::new(0.0, 0.0));
            }
        }
        self.in_fill = 0;
        self.fdl_head = 0;
        self.out_queue.clear();
    }

    pub fn load_wav_ir(&mut self, wav_bytes: &[u8], target_sr: u32) -> Result<(), String> {
        let target_sr = target_sr.max(1);
        let cursor = std::io::Cursor::new(wav_bytes.to_vec());
        let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("wav");
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("IR probe err: {e}"))?;
        let mut format = probed.format;
        let track = format
            .default_track()
            .ok_or_else(|| "IR missing audio track".to_string())?;
        let ir_sr = track.codec_params.sample_rate.unwrap_or(target_sr);
        let ir_channels = track
            .codec_params
            .channels
            .map(|c| c.count())
            .unwrap_or(2)
            .max(1);
        let track_id = track.id;
        let mut decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| format!("IR decoder err: {e}"))?;

        let max_ir_frames = ir_sr as usize * MAX_IR_SECONDS;
        let mut ir_ch: [Vec<f32>; 2] = [Vec::new(), Vec::new()];

        loop {
            let packet = match format.next_packet() {
                Ok(p) => p,
                Err(_) => break,
            };
            if packet.track_id() != track_id {
                continue;
            }
            if let Ok(decoded) = decoder.decode(&packet) {
                let spec = *decoded.spec();
                let mut sb = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sb.copy_interleaved_ref(decoded);
                let raw = sb.samples();
                for frame in raw.chunks_exact(ir_channels) {
                    if ir_ch[0].len() >= max_ir_frames {
                        break;
                    }
                    let l = frame[0];
                    let r = if ir_channels > 1 { frame[1] } else { l };
                    ir_ch[0].push(l);
                    ir_ch[1].push(r);
                }
            }
            if ir_ch[0].len() >= max_ir_frames {
                break;
            }
        }

        if ir_ch[0].is_empty() {
            return Err("IR audio was empty".to_string());
        }

        // Normalize IR energy roughly similar to WebAudio ConvolverNode equal-power scaling
        let mut sq_sum = 0.0_f64;
        for s in ir_ch[0].iter().chain(ir_ch[1].iter()) {
            sq_sum += (*s as f64) * (*s as f64);
        }
        let rms_gain = (sq_sum / 2.0).sqrt();
        let norm = if rms_gain > 1e-6 {
            (0.45 / rms_gain) as f32
        } else {
            1.0
        };

        // Linear resample IR if IR sample rate differs from target playback rate
        if ir_sr != target_sr && ir_sr > 0 {
            let ratio = ir_sr as f64 / target_sr as f64;
            let new_len = ((ir_ch[0].len() as f64) / ratio).round().max(1.0) as usize;
            let mut resampled = [Vec::with_capacity(new_len), Vec::with_capacity(new_len)];
            for ch in 0..2 {
                for n in 0..new_len {
                    let pos = n as f64 * ratio;
                    let i0 = (pos.floor() as usize).min(ir_ch[ch].len() - 1);
                    let i1 = (i0 + 1).min(ir_ch[ch].len() - 1);
                    let frac = (pos - i0 as f64) as f32;
                    resampled[ch]
                        .push((ir_ch[ch][i0] * (1.0 - frac) + ir_ch[ch][i1] * frac) * norm);
                }
            }
            ir_ch = resampled;
        } else {
            for ch in 0..2 {
                for s in &mut ir_ch[ch] {
                    *s *= norm;
                }
            }
        }

        let num_parts = ir_ch[0].len().div_ceil(CONV_BLOCK).max(1);
        let scale = 1.0 / (CONV_FFT as f32);
        self.ensure_buffers();
        for ch in 0..2 {
            self.ir_spectra[ch].clear();
            self.fdl[ch].clear();
            for p in 0..num_parts {
                let start = p * CONV_BLOCK;
                let end = (start + CONV_BLOCK).min(ir_ch[ch].len());
                self.time_scratch.fill(Complex32::new(0.0, 0.0));
                for (i, &v) in ir_ch[ch][start..end].iter().enumerate() {
                    self.time_scratch[i] = Complex32::new(v * scale, 0.0);
                }
                self.fft_fwd.process(&mut self.time_scratch);
                self.ir_spectra[ch].push(self.time_scratch.clone());
                self.fdl[ch].push(vec![Complex32::new(0.0, 0.0); CONV_FFT]);
            }
            // Release capacity left over from a previously longer IR.
            self.ir_spectra[ch].shrink_to_fit();
            self.fdl[ch].shrink_to_fit();
        }
        self.reset();
        self.active = true;
        Ok(())
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if !self.active || self.ir_spectra[0].is_empty() {
            return;
        }
        let main_g = self.main_gain;
        let send_g = self.send_gain;
        if send_g <= 0.0001 {
            if (main_g - 1.0).abs() > 0.001 {
                for s in samples.iter_mut() {
                    *s *= main_g;
                }
            }
            return;
        }

        let num_parts = self.ir_spectra[0].len();
        for frame in samples.chunks_exact_mut(2) {
            let dry_l = frame[0];
            let dry_r = frame[1];
            self.in_buf[0][self.in_fill] = dry_l;
            self.in_buf[1][self.in_fill] = dry_r;
            self.in_fill += 1;

            let wet_idx = (self.in_fill - 1) * 2;
            let (wet_l, wet_r) = if wet_idx + 1 < self.out_queue.len() {
                (self.out_queue[wet_idx], self.out_queue[wet_idx + 1])
            } else {
                (0.0, 0.0)
            };
            frame[0] = dry_l * main_g + wet_l * send_g;
            frame[1] = dry_r * main_g + wet_r * send_g;

            if self.in_fill == CONV_BLOCK {
                self.in_fill = 0;
                self.out_queue.resize(CONV_BLOCK * 2, 0.0);
                let head = self.fdl_head;

                for ch in 0..2 {
                    for i in 0..CONV_BLOCK {
                        self.time_scratch[i] = Complex32::new(self.in_buf[ch][i], 0.0);
                        self.time_scratch[CONV_BLOCK + i] = Complex32::new(0.0, 0.0);
                    }
                    self.fft_fwd.process(&mut self.time_scratch);
                    self.fdl[ch][head].copy_from_slice(&self.time_scratch);

                    self.accum_scratch.fill(Complex32::new(0.0, 0.0));
                    for p in 0..num_parts {
                        let fdl_idx = (head + num_parts - p) % num_parts;
                        let x_spec = &self.fdl[ch][fdl_idx];
                        let h_spec = &self.ir_spectra[ch][p];
                        for k in 0..CONV_FFT {
                            self.accum_scratch[k] += x_spec[k] * h_spec[k];
                        }
                    }
                    self.fft_inv.process(&mut self.accum_scratch);
                    for i in 0..CONV_BLOCK {
                        let y = self.accum_scratch[i].re + self.overlap[ch][i];
                        self.overlap[ch][i] = self.accum_scratch[CONV_BLOCK + i].re;
                        self.out_queue[i * 2 + ch] = y;
                    }
                }
                self.fdl_head = (head + 1) % num_parts;
            }
        }
    }
}

pub const ANALYSER_FFT_SIZE: usize = 256;
pub const ANALYSER_BINS: usize = ANALYSER_FFT_SIZE / 2;

pub struct SpectrumAnalyser {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; ANALYSER_FFT_SIZE],
    ring: [f32; ANALYSER_FFT_SIZE],
    ring_pos: usize,
    scratch: Vec<Complex32>,
    smoothed_mag: [f32; ANALYSER_BINS],
    pub latest_bins: [u8; ANALYSER_BINS],
    pub latest_low_freq: f32,
}

impl SpectrumAnalyser {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(ANALYSER_FFT_SIZE);
        let mut window = [0.0_f32; ANALYSER_FFT_SIZE];
        let n = ANALYSER_FFT_SIZE as f32;
        for (i, w) in window.iter_mut().enumerate() {
            let phase = (2.0 * PI * i as f32) / n;
            // Web Audio Blackman window
            *w = 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos();
        }
        Self {
            fft,
            window,
            ring: [0.0; ANALYSER_FFT_SIZE],
            ring_pos: 0,
            scratch: vec![Complex32::new(0.0, 0.0); ANALYSER_FFT_SIZE],
            smoothed_mag: [0.0; ANALYSER_BINS],
            latest_bins: [0; ANALYSER_BINS],
            latest_low_freq: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.smoothed_mag.fill(0.0);
        self.latest_bins.fill(0);
        self.latest_low_freq = 0.0;
    }

    pub fn push_interleaved(&mut self, samples: &[f32]) {
        for frame in samples.chunks_exact(2) {
            self.ring[self.ring_pos] = 0.5 * (frame[0] + frame[1]);
            self.ring_pos = (self.ring_pos + 1) % ANALYSER_FFT_SIZE;
        }
    }

    pub fn compute_snapshot(&mut self) {
        let inv_n = 1.0 / ANALYSER_FFT_SIZE as f32;
        for i in 0..ANALYSER_FFT_SIZE {
            let idx = (self.ring_pos + i) % ANALYSER_FFT_SIZE;
            self.scratch[i] = Complex32::new(self.ring[idx] * self.window[i], 0.0);
        }
        self.fft.process(&mut self.scratch);

        const SMOOTHING: f32 = 0.8;
        const MIN_DB: f32 = -100.0;
        const MAX_DB: f32 = -30.0;
        const INV_DB_RANGE: f32 = 1.0 / (MAX_DB - MIN_DB);

        for k in 0..ANALYSER_BINS {
            let mag = (self.scratch[k].re * self.scratch[k].re
                + self.scratch[k].im * self.scratch[k].im)
                .sqrt()
                * inv_n;
            let s = SMOOTHING * self.smoothed_mag[k] + (1.0 - SMOOTHING) * mag;
            self.smoothed_mag[k] = s;
            let db = if s > 1e-12 { 20.0 * s.log10() } else { MIN_DB };
            let norm = ((db - MIN_DB) * INV_DB_RANGE).clamp(0.0, 1.0);
            self.latest_bins[k] = (norm * 255.0).round() as u8;
        }

        // Exact match to AmllBackground.vue sampleLowFreq()
        let end_index = 7.min(self.latest_bins.len());
        let mut weighted_total = 0.0_f32;
        let mut weight_total = 0.0_f32;
        for index in 1..end_index {
            let w = 1.0 / (index as f32);
            weighted_total += (self.latest_bins[index] as f32) * w;
            weight_total += w;
        }
        let normalized = if weight_total > 0.0 {
            weighted_total / weight_total / 255.0
        } else {
            0.0
        };
        self.latest_low_freq = ((normalized - 0.06) / 0.54).clamp(0.0, 1.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScalerMode {
    Bypass,
    Active,
    Exiting,
}

/// Stereo spectral time/pitch scaling, with compensated startup latency and a finite
/// wet-to-dry bridge. Construct on the decode thread, not the render callback.
pub struct SpectralTimeScaler {
    stretcher: Stretcher,
    mode: ScalerMode,
    speed_factor: f64,
    transpose_semitones: f32,
    input_latency: usize,
    output_latency: usize,
    total_latency: usize,
    crossfade_frames: usize,
    history_samples: usize,
    batch_frames: usize,
    dry_history: VecDeque<f32>,
    dry_tail: VecDeque<f32>,
    pending_in: VecDeque<f32>,
    in_l: Vec<f32>,
    in_r: Vec<f32>,
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    frac_out_frames: f64,
    buffered_output_frames: usize,
    processed_input_frames: usize,
    prime_remaining_frames: usize,
    warmup_discard_frames: usize,
    entry_dry: VecDeque<f32>,
    entry_capture_frames: usize,
    entry_fade_position: usize,
    entry_dry_gain: f32,
    exit_drain_frames: usize,
    exit_fade_position: usize,
}

impl SpectralTimeScaler {
    pub fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(8000);
        let stretcher = Stretcher::new(Config::from_default_preset(2, sample_rate));
        let input_latency = stretcher.input_latency();
        let output_latency = stretcher.output_latency();
        let total_latency = input_latency + output_latency;
        let batch_frames = stretcher.interval_samples();
        let history_samples = (stretcher.block_samples() + batch_frames + total_latency) * 2;
        let crossfade_frames = ((sample_rate as f32 * 0.012).round() as usize).clamp(64, 512);
        Self {
            stretcher,
            mode: ScalerMode::Bypass,
            speed_factor: 1.0,
            transpose_semitones: 0.0,
            input_latency,
            output_latency,
            total_latency,
            crossfade_frames,
            history_samples,
            batch_frames,
            dry_history: VecDeque::with_capacity(history_samples),
            dry_tail: VecDeque::with_capacity(total_latency * 2),
            pending_in: VecDeque::with_capacity(batch_frames * 2),
            in_l: Vec::with_capacity(history_samples / 2),
            in_r: Vec::with_capacity(history_samples / 2),
            out_l: Vec::with_capacity(batch_frames * 4 + output_latency),
            out_r: Vec::with_capacity(batch_frames * 4 + output_latency),
            frac_out_frames: 0.0,
            buffered_output_frames: 0,
            processed_input_frames: 0,
            prime_remaining_frames: 0,
            warmup_discard_frames: 0,
            entry_dry: VecDeque::with_capacity(crossfade_frames * 2),
            entry_capture_frames: 0,
            entry_fade_position: crossfade_frames,
            entry_dry_gain: 1.0,
            exit_drain_frames: 0,
            exit_fade_position: 0,
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed_factor = if speed.is_finite() {
            speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        self.resume_active_if_needed();
    }

    pub fn set_transpose_semitones(&mut self, semitones: f32) {
        self.transpose_semitones = if semitones.is_finite() {
            semitones.clamp(-2.0, 2.0)
        } else {
            0.0
        };
        self.resume_active_if_needed();
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn transpose_semitones(&self) -> f32 {
        self.transpose_semitones
    }

    fn resume_active_if_needed(&mut self) {
        if self.mode == ScalerMode::Exiting && !self.unity_speed() {
            // A renewed tempo/pitch glide must retain the spectral state and unread
            // lookahead, including a partially completed dry crossfade.
            if self.exit_fade_position > 0 {
                self.entry_dry.clear();
                self.entry_dry.extend(
                    self.dry_tail
                        .iter()
                        .take(self.crossfade_frames * 2)
                        .copied(),
                );
                self.entry_capture_frames = 0;
                self.entry_fade_position = 0;
                self.entry_dry_gain = self.fade_weight(self.exit_fade_position - 1);
            }
            self.mode = ScalerMode::Active;
            self.exit_drain_frames = 0;
            self.exit_fade_position = 0;
        }
    }

    fn unity_speed(&self) -> bool {
        (self.speed_factor - 1.0).abs() < 1e-4 && self.transpose_semitones.abs() < 1e-3
    }

    fn apply_transpose(&mut self) {
        self.stretcher
            .set_transpose_semitones(self.transpose_semitones, 0.0);
        self.stretcher.set_formant_processing(1.0, true);
    }

    fn clear_active_state(&mut self) {
        self.stretcher.reset();
        self.apply_transpose();
        self.mode = ScalerMode::Bypass;
        self.dry_tail.clear();
        self.entry_dry.clear();
        self.in_l.clear();
        self.in_r.clear();
        self.out_l.clear();
        self.out_r.clear();
        self.frac_out_frames = 0.0;
        self.buffered_output_frames = 0;
        self.processed_input_frames = 0;
        self.prime_remaining_frames = 0;
        self.warmup_discard_frames = 0;
        self.entry_capture_frames = 0;
        self.entry_fade_position = self.crossfade_frames;
        self.entry_dry_gain = 1.0;
        self.exit_drain_frames = 0;
        self.exit_fade_position = 0;
    }

    pub fn reset(&mut self) {
        self.clear_active_state();
        self.pending_in.clear();
        self.dry_history.clear();
    }

    #[inline]
    pub fn is_bypass(&self) -> bool {
        self.mode == ScalerMode::Bypass && self.unity_speed() && self.pending_in.is_empty()
    }

    fn push_bounded(queue: &mut VecDeque<f32>, frame: [f32; 2], capacity: usize) {
        while queue.len() + 2 > capacity {
            queue.pop_front();
            queue.pop_front();
        }
        queue.extend(frame);
    }

    fn begin_active(&mut self) {
        self.stretcher.reset();
        self.apply_transpose();
        self.mode = ScalerMode::Active;
        self.prime_remaining_frames = self.input_latency;
        self.warmup_discard_frames = self.total_latency;
        if !self.dry_history.is_empty() {
            self.in_l.clear();
            self.in_r.clear();
            for (index, &sample) in self.dry_history.iter().enumerate() {
                if index & 1 == 0 {
                    self.in_l.push(sample);
                } else {
                    self.in_r.push(sample);
                }
            }
            // Prime the phase at UNITY: priming at the requested rate would
            // already shift the phase of the previously emitted dry waveform.
            self.stretcher
                .seek_with_rate(&[&self.in_l, &self.in_r], 1.0);
            self.dry_tail.extend(
                self.dry_history
                    .iter()
                    .rev()
                    .take(self.total_latency * 2)
                    .copied()
                    .rev(),
            );
            self.entry_capture_frames = self.crossfade_frames;
            self.entry_fade_position = 0;
        }
        self.dry_history.clear();
    }

    fn fade_weight(&self, position: usize) -> f32 {
        let t = position.min(self.crossfade_frames - 1) as f32 / (self.crossfade_frames - 1) as f32;
        0.5 - 0.5 * (PI * t).cos()
    }

    fn emit_wet_frame(&mut self, index: usize, output: &mut Vec<f32>) {
        if self.warmup_discard_frames > 0 {
            self.warmup_discard_frames -= 1;
            return;
        }
        let mut frame = [self.out_l[index], self.out_r[index]];
        if self.entry_fade_position < self.crossfade_frames && self.entry_dry.len() >= 2 {
            let dry_gain = self.entry_dry_gain * (1.0 - self.fade_weight(self.entry_fade_position));
            for sample in &mut frame {
                let dry = self.entry_dry.pop_front().unwrap_or(0.0);
                *sample = dry * dry_gain + *sample * (1.0 - dry_gain);
            }
            self.entry_fade_position += 1;
        }
        output.extend(frame.map(|sample| if sample.is_finite() { sample } else { 0.0 }));
        self.buffered_output_frames = self.buffered_output_frames.saturating_sub(1);
    }

    fn finish_exit(&mut self, output: &mut Vec<f32>) {
        // The front of this queue follows the final dry crossfade sample. Do
        // not throw it away: it bridges all the way to the newest raw input.
        while let (Some(l), Some(r)) = (self.dry_tail.pop_front(), self.dry_tail.pop_front()) {
            output.extend([l, r]);
            Self::push_bounded(&mut self.dry_history, [l, r], self.history_samples);
        }
        self.clear_active_state();
    }

    fn process_pending(&mut self, flush: bool, output: &mut Vec<f32>) {
        while !self.pending_in.is_empty() {
            if self.mode == ScalerMode::Bypass {
                if self.unity_speed() {
                    while let (Some(l), Some(r)) =
                        (self.pending_in.pop_front(), self.pending_in.pop_front())
                    {
                        output.extend([l, r]);
                        Self::push_bounded(&mut self.dry_history, [l, r], self.history_samples);
                    }
                    break;
                }
                self.begin_active();
            }
            if self.mode == ScalerMode::Active && self.unity_speed() && !flush {
                self.mode = ScalerMode::Exiting;
                self.exit_drain_frames = self.output_latency;
                self.exit_fade_position = 0;
            }
            let mut in_frames = (self.pending_in.len() / 2).min(self.batch_frames);
            let priming = self.prime_remaining_frames > 0;
            if priming {
                in_frames = in_frames.min(self.prime_remaining_frames);
            } else if self.mode == ScalerMode::Exiting {
                // Never run the processor past the end of the unity bridge;
                // the remainder of this packet must be exact dry passthrough.
                let remaining = if self.warmup_discard_frames > 0 {
                    self.warmup_discard_frames
                } else if self.exit_drain_frames > 0 {
                    self.exit_drain_frames
                } else {
                    self.crossfade_frames - self.exit_fade_position
                };
                in_frames = in_frames.min(remaining);
            }
            // Pitch changes only the spectrum, never the input/output frame ratio.
            let speed = if (self.speed_factor - 1.0).abs() < 1e-4 {
                1.0
            } else {
                self.speed_factor
            };
            let exact = in_frames as f64 / speed + self.frac_out_frames;
            let scaled_frames = exact.floor() as usize;
            if scaled_frames == 0 && !priming && !flush {
                break; // Do not advance the fraction until this input is consumed.
            }
            self.frac_out_frames = exact - scaled_frames as f64;
            self.buffered_output_frames += scaled_frames;
            self.processed_input_frames = self.processed_input_frames.saturating_add(in_frames);
            self.in_l.clear();
            self.in_r.clear();
            for _ in 0..in_frames {
                let l = self.pending_in.pop_front().unwrap_or(0.0);
                let r = self.pending_in.pop_front().unwrap_or(0.0);
                self.in_l.push(l);
                self.in_r.push(r);
                if self.entry_capture_frames > 0 {
                    self.entry_dry.extend([l, r]);
                    self.entry_capture_frames -= 1;
                }
                if self.mode != ScalerMode::Exiting {
                    Self::push_bounded(&mut self.dry_tail, [l, r], self.total_latency * 2);
                }
            }
            // Consume the first input-latency frames at 1:1, discarding their
            // output. This makes the remaining synthesis delay output_latency
            // at EVERY rate, rather than input_latency / rate + output_latency.
            // Consequently discarding total_latency aligns even 0.25x/4x and
            // tiny clips, instead of trimming real audio at high playback rates.
            let out_frames = if priming { in_frames } else { scaled_frames };
            self.prime_remaining_frames = self.prime_remaining_frames.saturating_sub(in_frames);
            self.out_l.resize(out_frames, 0.0);
            self.out_r.resize(out_frames, 0.0);
            self.apply_transpose();
            self.stretcher.process(
                &[&self.in_l, &self.in_r],
                &mut [&mut self.out_l, &mut self.out_r],
            );
            for index in 0..out_frames {
                if self.mode != ScalerMode::Exiting {
                    self.emit_wet_frame(index, output);
                    continue;
                }
                let dry = [
                    self.dry_tail.front().copied().unwrap_or(self.in_l[index]),
                    self.dry_tail.get(1).copied().unwrap_or(self.in_r[index]),
                ];
                Self::push_bounded(
                    &mut self.dry_tail,
                    [self.in_l[index], self.in_r[index]],
                    self.total_latency * 2,
                );
                if self.warmup_discard_frames > 0 {
                    self.warmup_discard_frames -= 1;
                } else if self.exit_drain_frames > 0 {
                    self.emit_wet_frame(index, output);
                    self.exit_drain_frames -= 1;
                } else {
                    let gain = self.fade_weight(self.exit_fade_position);
                    output.extend(
                        [
                            self.out_l[index] * (1.0 - gain) + dry[0] * gain,
                            self.out_r[index] * (1.0 - gain) + dry[1] * gain,
                        ]
                        .map(|sample| if sample.is_finite() { sample } else { 0.0 }),
                    );
                    self.buffered_output_frames = self.buffered_output_frames.saturating_sub(1);
                    self.exit_fade_position += 1;
                }
            }
            if self.mode == ScalerMode::Exiting && self.exit_fade_position == self.crossfade_frames
            {
                self.finish_exit(output);
            }
        }
    }

    fn flush_active(&mut self, output: &mut Vec<f32>) {
        // EOF is not a tempo exit: supply the missing analysis lookahead before
        // flush(), which only drains spectra already synthesized by the crate.
        self.mode = ScalerMode::Active;
        if self.prime_remaining_frames > 0 {
            let frames = self.prime_remaining_frames;
            self.in_l.resize(frames, 0.0);
            self.in_r.resize(frames, 0.0);
            self.in_l.fill(0.0);
            self.in_r.fill(0.0);
            self.out_l.resize(frames, 0.0);
            self.out_r.resize(frames, 0.0);
            self.apply_transpose();
            self.stretcher.process(
                &[&self.in_l, &self.in_r],
                &mut [&mut self.out_l, &mut self.out_r],
            );
            self.warmup_discard_frames = self.warmup_discard_frames.saturating_sub(frames);
            self.prime_remaining_frames = 0;
        }
        let pad_out = (self.buffered_output_frames + self.warmup_discard_frames)
            .saturating_sub(self.output_latency);
        if pad_out > 0 {
            let pad_in = self.input_latency.min(self.processed_input_frames);
            self.in_l.resize(pad_in, 0.0);
            self.in_r.resize(pad_in, 0.0);
            self.in_l.fill(0.0);
            self.in_r.fill(0.0);
            self.out_l.resize(pad_out, 0.0);
            self.out_r.resize(pad_out, 0.0);
            self.apply_transpose();
            self.stretcher.process(
                &[&self.in_l, &self.in_r],
                &mut [&mut self.out_l, &mut self.out_r],
            );
            for index in 0..pad_out {
                self.emit_wet_frame(index, output);
            }
        }
        let tail_frames = self.buffered_output_frames + self.warmup_discard_frames;
        self.out_l.resize(tail_frames, 0.0);
        self.out_r.resize(tail_frames, 0.0);
        self.apply_transpose();
        self.stretcher
            .flush(&mut [&mut self.out_l, &mut self.out_r]);
        for index in 0..tail_frames {
            self.emit_wet_frame(index, output);
        }
    }

    /// Processes complete stereo frames; ignores an unmatched trailing sample.
    /// At unity speed and zero transpose, finite PCM passes through bit-for-bit.
    pub fn process_interleaved(&mut self, input: &[f32], flush: bool) -> Vec<f32> {
        let input = &input[..input.len() & !1];
        let mut output = Vec::with_capacity(input.len());
        if self.is_bypass() {
            // Keep the common unity path out of the input queue, but retain
            // sanitized dry history for a later phase-continuous spectral entry.
            for frame in input.chunks_exact(2) {
                let frame = [frame[0], frame[1]]
                    .map(|sample| if sample.is_finite() { sample } else { 0.0 });
                output.extend(frame);
                Self::push_bounded(&mut self.dry_history, frame, self.history_samples);
            }
            if flush {
                self.reset();
            }
            return output;
        }
        self.pending_in.extend(
            input
                .iter()
                .map(|&sample| if sample.is_finite() { sample } else { 0.0 }),
        );
        self.process_pending(flush, &mut output);
        if flush {
            if self.mode != ScalerMode::Bypass {
                self.flush_active(&mut output);
            }
            self.reset();
        }
        output
    }
}

pub struct ResampleStage {
    in_sr: u32,
    out_sr: u32,
    speed_ratio: f64,
    resampler: Option<Async<f32>>,
    in_queue: Vec<f32>,
    out_scratch: Vec<f32>,
}

impl ResampleStage {
    pub fn new(in_sr: u32, out_sr: u32) -> Self {
        let mut s = Self {
            in_sr: in_sr.max(8000),
            out_sr: out_sr.max(8000),
            speed_ratio: 1.0,
            resampler: None,
            in_queue: Vec::with_capacity(4096),
            out_scratch: Vec::with_capacity(4096),
        };
        s.rebuild_if_needed();
        s
    }

    pub fn set_rates(&mut self, in_sr: u32, out_sr: u32, speed_ratio: f64) {
        let in_sr = in_sr.max(8000);
        let out_sr = out_sr.max(8000);
        let speed_ratio = if speed_ratio.is_finite() {
            speed_ratio.clamp(0.35, 3.0)
        } else {
            1.0
        };
        if in_sr != self.in_sr || out_sr != self.out_sr {
            self.in_sr = in_sr;
            self.out_sr = out_sr;
            self.speed_ratio = speed_ratio;
            self.in_queue.clear();
            self.rebuild_if_needed();
        } else if (speed_ratio - self.speed_ratio).abs() > 1e-4 {
            self.speed_ratio = speed_ratio;
            let next_ratio = (self.out_sr as f64) / ((self.in_sr as f64) * self.speed_ratio);
            if (next_ratio - 1.0).abs() < 1e-4 && self.resampler.is_none() {
                return;
            }
            if let Some(r) = self.resampler.as_mut() {
                if let Some(adj) = r.as_adjustable() {
                    if adj.set_resample_ratio(next_ratio, true).is_ok() {
                        return;
                    }
                }
            }
            self.rebuild_if_needed();
        }
    }

    fn rebuild_if_needed(&mut self) {
        let ratio = (self.out_sr as f64) / ((self.in_sr as f64) * self.speed_ratio);
        if (ratio - 1.0).abs() < 1e-4 {
            self.resampler = None;
            return;
        }
        let params = SincInterpolationParameters::new(64, WindowFunction::BlackmanHarris2)
            .interpolation(SincInterpolationType::Linear);
        self.resampler =
            Async::<f32>::new_sinc(ratio, 4.0, &params, 512, 2, FixedAsync::Input).ok();
        if let Some(r) = self.resampler.as_ref() {
            self.out_scratch.resize(r.output_frames_max() * 2, 0.0);
        }
    }

    pub fn reset(&mut self) {
        self.in_queue.clear();
        if let Some(r) = self.resampler.as_mut() {
            r.reset();
        }
    }

    pub fn process_interleaved(&mut self, input: &[f32], flush: bool) -> Vec<f32> {
        let Some(resampler) = self.resampler.as_mut() else {
            if self.in_queue.is_empty() {
                return input.to_vec();
            }
            let mut out = std::mem::take(&mut self.in_queue);
            out.extend_from_slice(input);
            return out;
        };

        self.in_queue.extend_from_slice(input);
        let max_out_frames = resampler.output_frames_max();
        if self.out_scratch.len() < max_out_frames * 2 {
            self.out_scratch.resize(max_out_frames * 2, 0.0);
        }
        let mut out_samples = Vec::with_capacity(
            ((self.in_queue.len() as f64)
                * ((self.out_sr as f64) / (self.in_sr as f64 * self.speed_ratio)))
                .ceil() as usize
                + 64,
        );

        let mut consumed = 0usize;
        loop {
            let need_frames = resampler.input_frames_next();
            let avail_frames = (self.in_queue.len() - consumed) / 2;
            if avail_frames < need_frames {
                if flush && avail_frames > 0 {
                    let mut padded = Vec::with_capacity(need_frames * 2);
                    padded.extend_from_slice(&self.in_queue[consumed..]);
                    padded.resize(need_frames * 2, 0.0);
                    if let (Ok(in_ad), Ok(mut out_ad)) = (
                        InterleavedSlice::new(&padded, 2, need_frames),
                        InterleavedSlice::new_mut(
                            &mut self.out_scratch[..max_out_frames * 2],
                            2,
                            max_out_frames,
                        ),
                    ) {
                        let indexing = rubato::Indexing {
                            input_offset: 0,
                            output_offset: 0,
                            partial_len: Some(avail_frames),
                            active_channels_mask: None,
                        };
                        if let Ok((_in_f, out_f)) =
                            resampler.process_into_buffer(&in_ad, &mut out_ad, Some(&indexing))
                        {
                            let ratio =
                                (self.out_sr as f64) / ((self.in_sr as f64) * self.speed_ratio);
                            let keep_f =
                                (((avail_frames as f64) * ratio).ceil() as usize + 64).min(out_f);
                            out_samples.extend_from_slice(&self.out_scratch[..keep_f * 2]);
                        }
                    }
                    consumed = self.in_queue.len();
                }
                break;
            }
            let end_sample = consumed + need_frames * 2;
            if let (Ok(in_ad), Ok(mut out_ad)) = (
                InterleavedSlice::new(&self.in_queue[consumed..end_sample], 2, need_frames),
                InterleavedSlice::new_mut(
                    &mut self.out_scratch[..max_out_frames * 2],
                    2,
                    max_out_frames,
                ),
            ) {
                if let Ok((_in_f, out_f)) = resampler.process_into_buffer(&in_ad, &mut out_ad, None)
                {
                    out_samples.extend_from_slice(&self.out_scratch[..out_f * 2]);
                }
            }
            consumed = end_sample;
        }
        if consumed > 0 {
            self.in_queue.drain(..consumed);
        }
        out_samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_gain(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 1e-5,
            "actual={actual}, expected={expected}"
        );
    }

    #[test]
    fn replay_gain_modes_parse_case_insensitively_and_unknown_is_off() {
        for (text, mode) in [
            (" track ", ReplayGainMode::Track),
            ("ALBUM", ReplayGainMode::Album),
            ("Off", ReplayGainMode::Off),
            ("", ReplayGainMode::Off),
            ("invalid", ReplayGainMode::Off),
        ] {
            assert_eq!(ReplayGainMode::parse(text), mode);
        }
    }

    #[test]
    fn replay_gain_modes_select_gains_and_peaks_with_fallback() {
        use crate::local_meta::ReplayGainInfo;
        let info = ReplayGainInfo {
            track_gain_db: Some(6.0),
            track_peak: Some(0.8),
            album_gain_db: Some(-6.0),
            album_peak: Some(0.9),
        };
        assert_eq!(
            compute_replay_gain_linear(ReplayGainMode::Off, Some(&info), 12.0, true),
            1.0
        );
        assert_eq!(
            compute_replay_gain_linear(ReplayGainMode::Track, None, 12.0, true),
            1.0
        );
        assert_gain(
            compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), 0.0, false),
            10.0_f32.powf(6.0 / 20.0),
        );
        assert_gain(
            compute_replay_gain_linear(ReplayGainMode::Album, Some(&info), 0.0, false),
            10.0_f32.powf(-6.0 / 20.0),
        );
        let track_only = ReplayGainInfo {
            album_gain_db: None,
            album_peak: None,
            ..info.clone()
        };
        let album_only = ReplayGainInfo {
            track_gain_db: None,
            track_peak: None,
            ..info
        };
        assert_gain(
            compute_replay_gain_linear(ReplayGainMode::Album, Some(&track_only), 0.0, true),
            1.25,
        );
        assert_gain(
            compute_replay_gain_linear(ReplayGainMode::Track, Some(&album_only), 0.0, true),
            10.0_f32.powf(-6.0 / 20.0),
        );
        let mixed = ReplayGainInfo {
            track_gain_db: Some(6.0),
            album_peak: Some(2.0),
            ..ReplayGainInfo::default()
        };
        assert_gain(
            compute_replay_gain_linear(ReplayGainMode::Track, Some(&mixed), 0.0, true),
            0.5,
        );
    }

    #[test]
    fn replay_gain_preamp_and_total_gain_are_bounded() {
        use crate::local_meta::ReplayGainInfo;
        for (gain, preamp, expected_db) in [
            (0.0, 6.0, 6.0),
            (-6.0, -6.0, -12.0),
            (0.0, 99.0, 12.0),
            (0.0, -99.0, -12.0),
            (20.0, 12.0, 24.0),
            (-20.0, -12.0, -24.0),
        ] {
            let info = ReplayGainInfo {
                track_gain_db: Some(gain),
                ..ReplayGainInfo::default()
            };
            assert_gain(
                compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), preamp, false),
                10.0_f32.powf(expected_db / 20.0),
            );
        }
    }

    #[test]
    fn replay_gain_clipping_prevention_never_increases_gain() {
        use crate::local_meta::ReplayGainInfo;
        for mode in [ReplayGainMode::Track, ReplayGainMode::Album] {
            for (gain, peak, expected) in [
                (6.0, 1.0, 1.0),
                (0.0, 2.0, 0.5),
                (-6.0, 0.5, 10.0_f32.powf(-6.0 / 20.0)),
                (6.0, 0.25, 10.0_f32.powf(6.0 / 20.0)),
            ] {
                let info = ReplayGainInfo {
                    track_gain_db: Some(gain),
                    track_peak: Some(peak),
                    ..ReplayGainInfo::default()
                };
                assert_gain(
                    compute_replay_gain_linear(mode, Some(&info), 0.0, true),
                    expected,
                );
            }
        }
    }

    #[test]
    fn replay_gain_invalid_values_cannot_poison_audio() {
        use crate::local_meta::ReplayGainInfo;
        for gain in [
            None,
            Some(f32::NAN),
            Some(f32::INFINITY),
            Some(f32::NEG_INFINITY),
        ] {
            let info = ReplayGainInfo {
                track_gain_db: gain,
                ..ReplayGainInfo::default()
            };
            assert_eq!(
                compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), 6.0, true),
                1.0
            );
        }
        let nonfinite_preferred = ReplayGainInfo {
            track_gain_db: Some(f32::NAN),
            album_gain_db: Some(6.0),
            ..ReplayGainInfo::default()
        };
        assert_eq!(
            compute_replay_gain_linear(
                ReplayGainMode::Track,
                Some(&nonfinite_preferred),
                0.0,
                false
            ),
            1.0
        );
        for peak in [
            None,
            Some(f32::NAN),
            Some(f32::INFINITY),
            Some(f32::NEG_INFINITY),
            Some(0.0),
            Some(-1.0),
        ] {
            let info = ReplayGainInfo {
                track_gain_db: Some(6.0),
                track_peak: peak,
                ..ReplayGainInfo::default()
            };
            assert_gain(
                compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), f32::NAN, true),
                10.0_f32.powf(6.0 / 20.0),
            );
            for preamp in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
                assert!(compute_replay_gain_linear(
                    ReplayGainMode::Album,
                    Some(&info),
                    preamp,
                    true
                )
                .is_finite());
            }
        }
    }

    #[test]
    fn lookahead_limiter_transparent_below_ceiling_and_bounds_loud_transients() {
        const SAMPLE_RATE: u32 = 48000;
        let mut limiter = LookaheadPeakLimiter::new(SAMPLE_RATE);
        let latency = limiter.latency_frames();
        assert_eq!(latency, 144);
        let input: Vec<_> = (0..latency * 8)
            .map(|frame| {
                let phase = frame as f32 * 0.137;
                [0.9 * phase.sin(), 0.87 * phase.cos()]
            })
            .collect();
        for (frame, sample) in input.iter().enumerate() {
            let output = limiter.process_frame(sample[0], sample[1]);
            let expected = if frame < latency {
                [0.0; 2]
            } else {
                input[frame - latency]
            };
            assert_eq!(output.0.to_bits(), expected[0].to_bits());
            assert_eq!(output.1.to_bits(), expected[1].to_bits());
        }
        limiter.reset();
        let transient_frame = latency * 3;
        let mut previous_gain = 1.0;
        let mut attack_frames = 0;
        for frame in 0..transient_frame + latency * 3 + SAMPLE_RATE as usize / 2 {
            let input = if frame == transient_frame {
                (2.0, -1.0)
            } else {
                (0.5, -0.25)
            };
            let output = limiter.process_frame(input.0, input.1);
            assert!(output.0.is_finite() && output.1.is_finite());
            assert!(output.0.abs() <= 0.985 && output.1.abs() <= 0.985);
            if frame < latency {
                assert_eq!(output, (0.0, 0.0));
                continue;
            }
            let is_transient = frame == transient_frame + latency;
            let gain = output.0 / if is_transient { 2.0 } else { 0.5 };
            assert!((output.1 + output.0 * 0.5).abs() < 1e-7, "stereo link lost");
            assert!(
                (gain - previous_gain).abs() <= (1.0 - 0.977 / 2.0) / latency as f32 + 1e-6,
                "gain step: {previous_gain} -> {gain} at frame {frame}"
            );
            if frame > transient_frame && frame <= transient_frame + latency {
                assert!(gain < previous_gain, "lookahead attack must be progressive");
                attack_frames += 1;
            }
            if is_transient {
                assert!(
                    (output.0 - 0.977).abs() < 1e-6,
                    "late peak attack: {output:?}"
                );
            }
            if frame > transient_frame + latency {
                assert!(gain >= previous_gain, "release must be monotonic");
            }
            previous_gain = gain;
        }
        assert_eq!(attack_frames, latency);
        assert_eq!(previous_gain, 1.0, "release did not recover unity");
    }

    #[test]
    fn lookahead_limiter_handles_nan_and_inf_without_poisoning_state() {
        for sample_rate in [0, 8000, 44100, 48000, 192000] {
            let mut limiter = LookaheadPeakLimiter::new(sample_rate);
            let mut reference = LookaheadPeakLimiter::new(sample_rate);
            let latency = limiter.latency_frames();
            assert_eq!(
                latency,
                (sample_rate as f32 * 0.003).round().clamp(16.0, 512.0) as usize
            );
            let inputs = [
                (f32::NAN, 0.25),
                (f32::INFINITY, f32::NEG_INFINITY),
                (-0.5, f32::NAN),
                (f32::MAX, -f32::MAX),
                (2.0, -2.0),
            ];
            for frame in 0..latency * 4 {
                let (l, r) = inputs[frame % inputs.len()];
                let output = limiter.process_frame(l, r);
                let expected = reference.process_frame(
                    if l.is_finite() { l } else { 0.0 },
                    if r.is_finite() { r } else { 0.0 },
                );
                assert_eq!(output, expected);
                assert!(output.0.is_finite() && output.0.abs() < 1.0);
                assert!(output.1.is_finite() && output.1.abs() < 1.0);
            }
            let mut output = (0.0, 0.0);
            for _ in 0..latency * 2 + sample_rate as usize / 2 {
                output = limiter.process_frame(0.25, -0.5);
                assert!(output.0.is_finite() && output.1.is_finite());
            }
            assert_eq!(output, (0.25, -0.5), "poisoned release at {sample_rate} Hz");
            limiter.reset();
            reference.reset();
            for frame in 0..latency * 3 {
                let x = if frame == 0 { 2.0 } else { 0.25 };
                assert_eq!(limiter.process_frame(x, -x), reference.process_frame(x, -x));
            }
        }
    }

    #[test]
    fn lookahead_limiter_interleaved_matches_scalar_and_reset() {
        let input: Vec<_> = (0..16000)
            .flat_map(|frame| {
                let x = (frame as f32 * 0.173).sin();
                let peak = if frame % 179 == 0 { 4.0 } else { 1.3 };
                [x * peak, -x * peak * 0.7]
            })
            .chain([f32::NAN])
            .collect();
        let mut limiter = LookaheadPeakLimiter::new(44100);
        let mut reference = LookaheadPeakLimiter::new(44100);
        let mut output = input.clone();
        for chunk in output.chunks_mut(514) {
            limiter.process_interleaved(chunk);
        }
        for (actual, original) in output.chunks_exact(2).zip(input.chunks_exact(2)) {
            let expected = reference.process_frame(original[0], original[1]);
            assert_eq!((actual[0], actual[1]), expected);
            assert!(actual[0].abs() <= 0.977_001 && actual[1].abs() <= 0.977_001);
        }
        assert_eq!(output.last(), Some(&0.0));
        limiter.reset();
        let mut repeated = input;
        limiter.process_interleaved(&mut repeated);
        assert_eq!(output, repeated);
    }

    #[test]
    fn soft_limiter_is_bit_exact_below_knee_and_rejects_non_finite() {
        for x in [-0.98_f32, -0.5, -0.0, 0.0, f32::MIN_POSITIVE, 0.5, 0.98] {
            assert_eq!(soft_limit_sample(x).to_bits(), x.to_bits());
        }
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(soft_limit_sample(x), 0.0);
        }
    }

    #[test]
    fn soft_limiter_knee_is_continuous_symmetric_monotonic_and_bounded() {
        let epsilon = 0.00001;
        let slope = (soft_limit_sample(0.98 + epsilon) - soft_limit_sample(0.98 - epsilon))
            / (2.0 * epsilon);
        assert!((slope - 1.0).abs() < 0.01, "slope={slope}");
        assert!((soft_limit_sample(0.98 + epsilon) - 0.98).abs() < 2.0 * epsilon);
        let mut prev = 0.98;
        for x in [0.9801, 0.985, 0.99, 1.0, 1.01, 1.1, 2.0, 100.0, f32::MAX] {
            let limited = soft_limit_sample(x);
            assert!(limited >= prev && limited < 1.0);
            assert!(limited <= x);
            assert_eq!(soft_limit_sample(-x), -limited);
            prev = limited;
        }
    }

    #[test]
    fn biquad_eq_modifies_signal_and_bypasses_when_flat() {
        let mut eq = BiquadEq::new(48000);
        let orig = vec![0.25_f32, -0.25, 0.5, -0.5, 0.1, -0.1];
        let mut flat = orig.clone();
        eq.process_interleaved(&mut flat);
        assert_eq!(flat, orig);

        eq.set_gains([6.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -3.0, -6.0]);
        let mut boosted = orig.clone();
        eq.process_interleaved(&mut boosted);
        assert_ne!(boosted, orig);
    }

    #[test]
    fn spectrum_analyser_detects_low_freq_energy() {
        let mut sa = SpectrumAnalyser::new();
        let mut tone = Vec::with_capacity(ANALYSER_FFT_SIZE * 2);
        for i in 0..ANALYSER_FFT_SIZE {
            // Bin 2 ~ 375 Hz at 48kHz -> inside low freq weighted band (bins 1..7)
            let s = (2.0 * PI * 2.0 * (i as f32) / (ANALYSER_FFT_SIZE as f32)).sin() * 0.8;
            tone.push(s);
            tone.push(s);
        }
        sa.push_interleaved(&tone);
        sa.compute_snapshot();
        assert!(sa.latest_bins[2] > 180);
        assert!(sa.latest_low_freq > 0.25);
    }

    fn scaler_test_tone(sample_rate: u32, frames: usize, frequency: f64) -> Vec<f32> {
        (0..frames)
            .flat_map(|frame| {
                let x = 0.3
                    * (std::f64::consts::TAU * frequency * frame as f64 / sample_rate as f64).sin()
                        as f32;
                [x, -x]
            })
            .collect()
    }

    #[test]
    fn spectral_time_scaler_transposes_at_unity_speed_without_changing_frame_count() {
        for sample_rate in [8000, 48000] {
            let input = scaler_test_tone(sample_rate, sample_rate as usize * 3 + 13, 440.0);
            for semitones in [-1.0_f32, 1.0] {
                for chunk_frames in [137, 1024] {
                    let mut scaler = SpectralTimeScaler::new(sample_rate);
                    scaler.set_speed(1.0);
                    scaler.set_transpose_semitones(semitones);
                    assert!(!scaler.is_bypass());
                    let mut output = Vec::new();
                    for chunk in input.chunks(chunk_frames * 2) {
                        output.extend(scaler.process_interleaved(chunk, false));
                    }
                    output.extend(scaler.process_interleaved(&[], true));
                    assert_eq!(output.len(), input.len());
                    assert!(output.iter().all(|sample| sample.is_finite()));

                    // Measure the dominant spectral peak in a steady one-second
                    // region, away from startup/EOF and their compensating pads.
                    let frames = sample_rate as usize;
                    let fft_size = frames.next_power_of_two();
                    let mut spectrum = vec![Complex32::new(0.0, 0.0); fft_size];
                    for (index, bin) in spectrum.iter_mut().take(frames).enumerate() {
                        let window =
                            0.5 - 0.5 * (2.0 * PI * index as f32 / (frames - 1) as f32).cos();
                        bin.re = output[(frames + index) * 2] * window;
                    }
                    FftPlanner::<f32>::new()
                        .plan_fft_forward(fft_size)
                        .process(&mut spectrum);
                    let peak = (1..fft_size / 2)
                        .max_by(|&left, &right| {
                            spectrum[left]
                                .norm_sqr()
                                .total_cmp(&spectrum[right].norm_sqr())
                        })
                        .unwrap();
                    let frequency = peak as f64 * f64::from(sample_rate) / fft_size as f64;
                    let expected = 440.0 * 2.0_f64.powf(f64::from(semitones) / 12.0);
                    assert!((frequency - expected).abs() < 1.5,
                        "rate={sample_rate}, semitones={semitones}, chunk={chunk_frames}, frequency={frequency}, expected={expected}");
                    assert_eq!(scaler.transpose_semitones(), semitones);
                    assert!(scaler.process_interleaved(&[], true).is_empty());
                }
            }
        }
    }

    #[test]
    fn spectral_time_scaler_zero_transpose_is_bit_exact_unity_passthrough() {
        let mut input = scaler_test_tone(48000, 48013, 440.0);
        input[..4].copy_from_slice(&[0.0, -0.0, f32::MIN_POSITIVE, -f32::MIN_POSITIVE]);
        let mut scaler = SpectralTimeScaler::new(48000);
        scaler.set_speed(1.0);
        scaler.set_transpose_semitones(0.0);
        let mut output = Vec::new();
        for chunk in input.chunks(137 * 2) {
            assert!(scaler.is_bypass());
            output.extend(scaler.process_interleaved(chunk, false));
        }
        output.extend(scaler.process_interleaved(&[], true));
        assert_eq!(
            output
                .iter()
                .map(|sample| sample.to_bits())
                .collect::<Vec<_>>(),
            input
                .iter()
                .map(|sample| sample.to_bits())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn spectral_time_scaler_sanitizes_transpose_and_preserves_it_across_reset() {
        let mut scaler = SpectralTimeScaler::new(8000);
        for semitones in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            scaler.set_transpose_semitones(semitones);
            assert_eq!(scaler.transpose_semitones(), 0.0);
            assert!(scaler.is_bypass());
        }
        let input = scaler_test_tone(8000, 8013, 440.0);
        for (requested, expected) in [(-99.0, -2.0), (99.0, 2.0)] {
            scaler.set_transpose_semitones(requested);
            scaler.process_interleaved(&input, false);
            scaler.reset();
            assert_eq!(scaler.transpose_semitones(), expected);
            assert!(!scaler.is_bypass());
            let mut fresh = SpectralTimeScaler::new(8000);
            fresh.set_transpose_semitones(expected);
            let output = scaler.process_interleaved(&input, true);
            assert_eq!(output, fresh.process_interleaved(&input, true));
            assert_eq!(output.len(), input.len());
        }
        scaler.set_transpose_semitones(0.0005);
        assert!(scaler.is_bypass());
    }

    fn assert_transpose_transition_is_continuous(output: &[f32], input: &[f32], sample_rate: u32) {
        assert_eq!(
            output.len(),
            input.len(),
            "pitch must preserve the exact unity-rate frame count"
        );
        assert!(output
            .iter()
            .all(|sample| sample.is_finite() && sample.abs() < 0.7));
        let max_step = output
            .chunks_exact(2)
            .map(|frame| frame[0])
            .collect::<Vec<_>>()
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_step < 0.12,
            "rate={sample_rate}, transpose transition click={max_step}"
        );
        assert_eq!(&output[output.len() - 2048..], &input[input.len() - 2048..]);
    }

    #[test]
    fn spectral_time_scaler_transpose_returns_to_bit_exact_bypass_without_clicks() {
        for sample_rate in [8000, 48000] {
            let input = scaler_test_tone(sample_rate, sample_rate as usize * 3 + 13, 110.0);
            let mut scaler = SpectralTimeScaler::new(sample_rate);
            let mut output = Vec::new();
            let mut saw_active = false;
            let mut saw_exit = false;
            for (packet, chunk) in input.chunks(137 * 2).enumerate() {
                let time = (packet * 137) as f64 / f64::from(sample_rate);
                scaler.set_transpose_semitones(if (0.5..1.5).contains(&time) { 1.0 } else { 0.0 });
                let next = scaler.process_interleaved(chunk, false);
                saw_active |= scaler.mode == ScalerMode::Active;
                saw_exit |= scaler.mode == ScalerMode::Exiting;
                if time > 2.0 {
                    assert!(scaler.is_bypass());
                    assert_eq!(next, chunk);
                }
                output.extend(next);
            }
            output.extend(scaler.process_interleaved(&[], true));
            assert!(saw_active && saw_exit && scaler.is_bypass());
            assert_transpose_transition_is_continuous(&output, &input, sample_rate);
        }
    }

    #[test]
    fn spectral_time_scaler_transpose_reactivation_preserves_exit_crossfade_and_frame_count() {
        for sample_rate in [8000, 48000] {
            for reactivate_during_fade in [false, true] {
                let input = scaler_test_tone(sample_rate, sample_rate as usize * 4 + 13, 110.0);
                let mut scaler = SpectralTimeScaler::new(sample_rate);
                let mut cursor = sample_rate as usize / 2;
                let mut output = scaler.process_interleaved(&input[..cursor * 2], false);
                scaler.set_transpose_semitones(1.0);
                let next = cursor + sample_rate as usize;
                output.extend(scaler.process_interleaved(&input[cursor * 2..next * 2], false));
                cursor = next;
                scaler.set_transpose_semitones(0.0);
                let bridge_frames = if reactivate_during_fade {
                    scaler.output_latency + scaler.crossfade_frames / 2
                } else {
                    scaler.output_latency / 2
                };
                let next = cursor + bridge_frames;
                output.extend(scaler.process_interleaved(&input[cursor * 2..next * 2], false));
                cursor = next;
                assert_eq!(scaler.mode, ScalerMode::Exiting);
                let fade_position = scaler.exit_fade_position;
                let buffered_frames = scaler.buffered_output_frames;
                let dry_tail = scaler.dry_tail.clone();
                if reactivate_during_fade {
                    assert!(fade_position > 0 && fade_position < scaler.crossfade_frames);
                }
                scaler.set_transpose_semitones(1.0);
                assert_eq!(scaler.mode, ScalerMode::Active);
                assert_eq!(scaler.buffered_output_frames, buffered_frames);
                assert_eq!(scaler.dry_tail, dry_tail);
                if reactivate_during_fade {
                    assert_eq!(scaler.entry_dry_gain, scaler.fade_weight(fade_position - 1));
                    assert_eq!(scaler.entry_fade_position, 0);
                }
                let next = cursor + sample_rate as usize / 2;
                output.extend(scaler.process_interleaved(&input[cursor * 2..next * 2], false));
                cursor = next;
                scaler.set_transpose_semitones(0.0);
                output.extend(scaler.process_interleaved(&input[cursor * 2..], false));
                assert!(scaler.is_bypass());
                output.extend(scaler.process_interleaved(&[], true));
                assert_transpose_transition_is_continuous(&output, &input, sample_rate);
            }
        }
    }

    #[test]
    fn spectral_time_scaler_preserves_length_proportion() {
        const FRAMES: usize = 48013;
        let input = scaler_test_tone(48000, FRAMES, 220.0);
        for speed in [0.25, 0.5, 0.96, 1.04, 1.5, 2.0, 4.0, 0.333] {
            for chunk_frames in [137, 512, 1024] {
                let mut scaler = SpectralTimeScaler::new(48000);
                scaler.set_speed(speed);
                let mut output = Vec::new();
                for chunk in input.chunks(chunk_frames * 2) {
                    output.extend(scaler.process_interleaved(chunk, false));
                }
                output.extend(scaler.process_interleaved(&[], true));
                let expected = (FRAMES as f64 / speed).floor() as usize;
                assert!(
                    (output.len() / 2).abs_diff(expected) <= 1,
                    "speed={speed}, chunk={chunk_frames}, frames={}, expected={expected}",
                    output.len() / 2
                );
                assert!(output.iter().all(|sample| sample.is_finite()));
                assert!(output.iter().any(|sample| sample.abs() > 0.1));
                let (mut left_energy, mut right_energy, mut phase_error_energy) =
                    (0.0_f64, 0.0_f64, 0.0_f64);
                let mut max_phase_error = 0.0_f32;
                for frame in output.chunks_exact(2) {
                    left_energy += (frame[0] as f64).powi(2);
                    right_energy += (frame[1] as f64).powi(2);
                    phase_error_energy += (frame[0] as f64 + frame[1] as f64).powi(2);
                    max_phase_error = max_phase_error.max((frame[0] + frame[1]).abs());
                }
                assert!(
                    (left_energy / right_energy - 1.0).abs() < 0.005,
                    "stereo energy imbalance: speed={speed}, chunk={chunk_frames}"
                );
                if (0.5..=2.0).contains(&speed) {
                    // Raw Signalsmith also has small f32 phase-prediction
                    // residuals: inverse stereo is not bit-exact. Require a
                    // tightly linked waveform and >60 dB cancellation here.
                    // Beyond 2x stretch the crate uses randomized prediction;
                    // channel routing is checked against its planar API below.
                    let relative_phase_error = (phase_error_energy / left_energy).sqrt();
                    assert!(max_phase_error < 5e-4 && relative_phase_error < 1e-3,
                        "stereo phase link lost: speed={speed}, chunk={chunk_frames}, max={max_phase_error}, relative_rms={relative_phase_error}");
                }
                assert!(scaler.process_interleaved(&[], true).is_empty());
            }
        }
    }

    #[test]
    fn spectral_time_scaler_stereo_routing_matches_planar_stretcher() {
        const SAMPLE_RATE: u32 = 48000;
        let input: Vec<f32> = (0..48013)
            .flat_map(|frame| {
                let phase = std::f64::consts::TAU * frame as f64 / SAMPLE_RATE as f64;
                [
                    0.3 * (220.0 * phase).sin() as f32,
                    0.17 * (347.0 * phase + 0.4).cos() as f32,
                ]
            })
            .collect();
        for speed in [0.25, 0.333, 0.5, 0.96, 1.04, 1.5, 2.0, 4.0] {
            for chunk_frames in [137, 1440] {
                let mut scaler = SpectralTimeScaler::new(SAMPLE_RATE);
                scaler.set_speed(speed);
                let mut planar = Stretcher::new(Config::from_default_preset(2, SAMPLE_RATE));
                planar.reset();
                let mut prime = planar.input_latency();
                let mut discard = prime + planar.output_latency();
                let mut fraction = 0.0;
                let mut expected = Vec::new();
                let mut actual = Vec::new();
                for chunk in input.chunks(chunk_frames * 2) {
                    actual.extend(scaler.process_interleaved(chunk, false));
                    let mut offset = 0;
                    while offset < chunk.len() / 2 {
                        let frames = (chunk.len() / 2 - offset)
                            .min(planar.interval_samples())
                            .min(if prime > 0 { prime } else { usize::MAX });
                        let left: Vec<_> =
                            (offset..offset + frames).map(|i| chunk[i * 2]).collect();
                        let right: Vec<_> = (offset..offset + frames)
                            .map(|i| chunk[i * 2 + 1])
                            .collect();
                        let exact = frames as f64 / speed + fraction;
                        let scaled = exact.floor() as usize;
                        fraction = exact - scaled as f64;
                        let output_frames = if prime > 0 { frames } else { scaled };
                        prime = prime.saturating_sub(frames);
                        let mut out_l = vec![0.0; output_frames];
                        let mut out_r = vec![0.0; output_frames];
                        planar.process(&[&left, &right], &mut [&mut out_l, &mut out_r]);
                        let skip = discard.min(output_frames);
                        discard -= skip;
                        for index in skip..output_frames {
                            expected.extend([out_l[index], out_r[index]]);
                        }
                        offset += frames;
                    }
                }
                assert!(!actual.is_empty());
                assert_eq!(
                    actual, expected,
                    "interleaved/planar mismatch: speed={speed}, chunk={chunk_frames}"
                );
            }
        }
    }

    #[test]
    fn spectral_time_scaler_cold_entry_eliminates_initial_latency_offset() {
        const SAMPLE_RATE: u32 = 48000;
        let mut input = vec![0.0; SAMPLE_RATE as usize * 2];
        input[SAMPLE_RATE as usize] = 0.9; // Stereo impulse at exactly 0.5 s.
        input[SAMPLE_RATE as usize + 1] = -0.9;
        for chunk_frames in [137, 1024, SAMPLE_RATE as usize] {
            let mut scaler = SpectralTimeScaler::new(SAMPLE_RATE);
            scaler.set_speed(1.04);
            let mut output = Vec::new();
            for chunk in input.chunks(chunk_frames * 2) {
                output.extend(scaler.process_interleaved(chunk, false));
            }
            output.extend(scaler.process_interleaved(&[], true));
            let (peak_frame, peak) = output
                .chunks_exact(2)
                .enumerate()
                .max_by(|(_, a), (_, b)| a[0].abs().total_cmp(&b[0].abs()))
                .unwrap();
            let actual_sec = peak_frame as f64 / SAMPLE_RATE as f64;
            assert!(peak[0].abs() > 0.1, "impulse was lost");
            assert!(
                (actual_sec - 0.5 / 1.04).abs() <= 0.020,
                "chunk={chunk_frames}, peak={actual_sec}s, expected={}s",
                0.5 / 1.04
            );
        }
    }

    #[test]
    fn spectral_time_scaler_stretches_small_beatmatch_tempo_differences() {
        const SAMPLE_RATE: u32 = 8000;
        const INPUT_FRAMES: usize = SAMPLE_RATE as usize * 32;
        let input = vec![0.125; INPUT_FRAMES * 2];
        for speed in [120.0 / 120.5, 120.5 / 120.0] {
            for chunk_frames in [INPUT_FRAMES, 257] {
                let mut scaler = SpectralTimeScaler::new(SAMPLE_RATE);
                scaler.set_speed(speed);
                assert!(
                    !scaler.is_bypass(),
                    "beatmatch speed={speed} must not bypass"
                );
                let mut output = Vec::new();
                for chunk in input.chunks(chunk_frames * 2) {
                    output.extend(scaler.process_interleaved(chunk, false));
                }
                output.extend(scaler.process_interleaved(&[], true));
                let expected = (INPUT_FRAMES as f64 / speed).floor() as usize;
                assert!(
                    (output.len() / 2).abs_diff(expected) <= 1,
                    "speed={speed}, chunk={chunk_frames}, frames={}, expected={expected}",
                    output.len() / 2
                );
                assert_eq!(output.len() / 2 > INPUT_FRAMES, speed < 1.0);
                assert!(output.iter().all(|sample| sample.is_finite()));
                assert!(scaler.process_interleaved(&[], true).is_empty());
            }
        }
    }

    #[test]
    fn spectral_time_scaler_history_is_bounded_and_reset_is_cold() {
        for sample_rate in [0, 8000, 44100, 48000, 96000] {
            let mut scaler = SpectralTimeScaler::new(sample_rate);
            let input = [0.125, -0.25].repeat(scaler.history_samples);
            assert_eq!(scaler.process_interleaved(&input, false), input);
            assert_eq!(scaler.dry_history.len(), scaler.history_samples);
            scaler.set_speed(1.04);
            scaler.process_interleaved(&input, false);
            assert_eq!(scaler.dry_tail.len(), scaler.total_latency * 2);
            scaler.reset();
            assert_eq!(scaler.mode, ScalerMode::Bypass);
            assert!(
                scaler.pending_in.is_empty()
                    && scaler.dry_history.is_empty()
                    && scaler.dry_tail.is_empty()
            );
            assert_eq!(scaler.frac_out_frames, 0.0);
            assert_eq!(scaler.warmup_discard_frames, 0);
            let mut fresh = SpectralTimeScaler::new(sample_rate);
            fresh.set_speed(1.04);
            assert_eq!(
                scaler.process_interleaved(&input, true),
                fresh.process_interleaved(&input, true)
            );
        }
    }

    #[test]
    fn spectral_time_scaler_midstream_entry_and_unity_exit_have_no_clicks_or_gaps() {
        for sample_rate in [8000, 48000] {
            // Right-only and mono-cancelling stereo must be just as seamless.
            for left_gain in [0.0, 1.0] {
                let mut input = scaler_test_tone(sample_rate, sample_rate as usize * 3, 110.0);
                for frame in input.chunks_exact_mut(2) {
                    frame[0] *= left_gain;
                }
                let mut scaler = SpectralTimeScaler::new(sample_rate);
                let mut output = Vec::new();
                let mut saw_active = false;
                let mut saw_exit = false;
                let mut saw_bypass_after_exit = false;
                for (packet, chunk) in input.chunks(137 * 2).enumerate() {
                    let time = (packet * 137) as f64 / sample_rate as f64;
                    let speed = if time < 0.5 {
                        1.0
                    } else {
                        1.04 - 0.04 * (time - 1.0).clamp(0.0, 1.0)
                    };
                    scaler.set_speed(speed);
                    let bypass_before = scaler.is_bypass();
                    let next = scaler.process_interleaved(chunk, false);
                    if bypass_before {
                        assert_eq!(next, chunk, "bypass must remain bit-exact");
                    }
                    if time > 2.3 {
                        assert!(
                            scaler.is_bypass(),
                            "unity must complete its finite exit bridge"
                        );
                        assert_eq!(next, chunk);
                        saw_bypass_after_exit = true;
                    }
                    saw_active |= scaler.mode == ScalerMode::Active;
                    saw_exit |= scaler.mode == ScalerMode::Exiting;
                    assert!(scaler.dry_tail.len() <= scaler.total_latency * 2);
                    assert!(scaler.dry_history.len() <= scaler.history_samples);
                    output.extend(next);
                }
                assert!(saw_active && saw_exit && saw_bypass_after_exit);
                assert!(scaler.is_bypass());
                assert!(scaler.process_interleaved(&[], true).is_empty());
                assert!(output.iter().all(|sample| sample.is_finite()));
                let max_step = output
                    .chunks_exact(2)
                    .map(|s| s[1])
                    .collect::<Vec<_>>()
                    .windows(2)
                    .map(|s| (s[1] - s[0]).abs())
                    .fold(0.0_f32, f32::max);
                assert!(
                    max_step < 0.08,
                    "sample_rate={sample_rate}, entry/exit click: {max_step}"
                );
                // A sine naturally crosses zero; measure its 10 ms envelope,
                // not individual abs() samples, to catch real silence holes.
                for window in output.chunks_exact(sample_rate as usize / 100 * 2) {
                    let rms = (window.chunks_exact(2).map(|s| s[1] * s[1]).sum::<f32>()
                        / (window.len() / 2) as f32)
                        .sqrt();
                    assert!(
                        rms > 0.12,
                        "sample_rate={sample_rate}, silence hole: rms={rms}"
                    );
                }
                assert_eq!(&output[output.len() - 4096..], &input[input.len() - 4096..]);
                let next = [0.125, -0.25, 0.25, -0.125];
                assert_eq!(scaler.process_interleaved(&next, false), next);
            }
        }
    }

    #[test]
    fn spectral_time_scaler_unity_switch_preserves_buffered_packets_and_flush_tail() {
        let input = scaler_test_tone(8000, 2000, 110.0);
        for frames in [1, 100, 2000] {
            for speed in [0.25, 0.96, 1.04, 4.0] {
                let mut scaler = SpectralTimeScaler::new(8000);
                scaler.set_speed(speed);
                let mut output = scaler.process_interleaved(&input[..frames * 2], false);
                assert!(!scaler.is_bypass());
                scaler.set_speed(1.0);
                assert!(
                    !scaler.is_bypass(),
                    "pending PCM must prevent premature bypass"
                );
                output.extend(scaler.process_interleaved(&[], true));
                assert!(scaler.is_bypass());
                assert!(scaler.process_interleaved(&[], true).is_empty());
                let expected = (frames as f64 / speed).floor() as usize;
                assert!(
                    (output.len() / 2).abs_diff(expected) <= 1,
                    "frames={frames}, speed={speed}, actual={}, expected={expected}",
                    output.len() / 2
                );
                assert!(output.iter().all(|sample| sample.is_finite()));
            }
        }
    }

    fn assert_spectral_boundary_speed(speed: f64) {
        const SAMPLE_RATE: u32 = 8000;
        const INPUT_FRAMES: usize = SAMPLE_RATE as usize * 4;
        let input = scaler_test_tone(SAMPLE_RATE, INPUT_FRAMES, 220.0);
        for chunk_frames in [INPUT_FRAMES, 257, 1, 3] {
            let mut scaler = SpectralTimeScaler::new(SAMPLE_RATE);
            scaler.set_speed(speed);
            let mut output = Vec::new();
            for chunk in input.chunks(chunk_frames * 2) {
                output.extend(scaler.process_interleaved(chunk, false));
            }
            output.extend(scaler.process_interleaved(&[], true));
            assert_eq!(output.len() % 2, 0);
            assert!(output.iter().all(|sample| sample.is_finite()));
            let expected = (INPUT_FRAMES as f64 / speed).floor() as usize;
            assert!(
                (output.len() / 2).abs_diff(expected) <= 1,
                "speed={speed}, chunk={chunk_frames}, frames={}, expected={expected}",
                output.len() / 2
            );
            let middle: Vec<_> = output
                .chunks_exact(2)
                .map(|s| s[0])
                .skip(1000)
                .take(output.len() / 2 - 2000)
                .collect();
            let crossings = middle
                .windows(2)
                .filter(|s| s[0] <= 0.0 && s[1] > 0.0)
                .count();
            let frequency = crossings as f64 * SAMPLE_RATE as f64 / middle.len() as f64;
            assert!(
                (frequency - 220.0).abs() < 3.0,
                "pitch changed: speed={speed}, chunk={chunk_frames}, frequency={frequency}"
            );
        }
    }

    #[test]
    fn spectral_time_scaler_handles_maximum_rate_pitch_ratio() {
        assert_spectral_boundary_speed(4.0);
    }

    #[test]
    fn spectral_time_scaler_handles_minimum_rate_pitch_ratio() {
        assert_spectral_boundary_speed(0.25);
        assert_spectral_boundary_speed(0.5 / 1.5);
        assert_spectral_boundary_speed(0.333);
    }

    #[test]
    fn resample_stage_44100_to_48000_produces_smooth_sine_without_clicks() {
        let mut stage = ResampleStage::new(44100, 48000);
        let mut all_out = Vec::new();
        let mut phase = 0usize;
        let total_in_frames = 22050usize; // 0.5s
        while phase < total_in_frames {
            let pkt = 1152.min(total_in_frames - phase);
            let mut chunk = Vec::with_capacity(pkt * 2);
            for _ in 0..pkt {
                let s = (2.0 * PI * 440.0 * (phase as f32) / 44100.0).sin() * 0.6;
                chunk.push(s);
                chunk.push(s);
                phase += 1;
            }
            let flush = phase == total_in_frames;
            all_out.extend_from_slice(&stage.process_interleaved(&chunk, flush));
        }

        let out_frames = all_out.len() / 2;
        assert!(
            out_frames > 23800 && out_frames < 24300,
            "out_frames={out_frames}"
        );
        // After sinc warm-up (first 256 frames) and before final zero-pad tail (last 256 frames), adjacent sample jumps must stay smooth
        let mut max_step = 0.0_f32;
        for f in 256..(out_frames - 256) {
            let l0 = all_out[(f - 1) * 2];
            let l1 = all_out[f * 2];
            assert!(l1.is_finite());
            max_step = max_step.max((l1 - l0).abs());
        }
        assert!(max_step < 0.12, "click detected: max_step={max_step}");
    }

    #[test]
    fn resampler_and_eq_handle_dynamic_rate_change() {
        let mut eq = BiquadEq::new(24000);
        eq.set_gains([3.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.5, -3.0]);
        let mut stage = ResampleStage::new(24000, 48000);

        let mut pkt1 = vec![0.25_f32; 1024 * 2];
        eq.process_interleaved(&mut pkt1);
        let out1 = stage.process_interleaved(&pkt1, false);
        assert!(out1.iter().all(|v| v.is_finite()));

        eq.set_sample_rate(48000);
        stage.set_rates(48000, 48000, 1.0);
        let mut pkt2 = vec![-0.25_f32; 1024 * 2];
        eq.process_interleaved(&mut pkt2);
        let out2 = stage.process_interleaved(&pkt2, true);
        assert!(!out2.is_empty());
        assert!(out2.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn biquad_eq_sanitizes_non_finite_and_extreme_gains() {
        let orig = vec![0.25_f32, -0.25].repeat(256);
        let mut eq = BiquadEq::new(48000);
        eq.set_gains([
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1e30,
            -1e30,
            3.0,
            -3.0,
            0.0,
            6.0,
            -6.0,
        ]);
        let mut buf = orig.clone();
        eq.process_interleaved(&mut buf);
        assert!(buf.iter().all(|v| v.is_finite()));
        assert!(buf.iter().any(|v| v.abs() > 1e-6));

        let mut all_nan = BiquadEq::new(48000);
        all_nan.set_gains([f32::NAN; 10]);
        let mut untouched = orig.clone();
        all_nan.process_interleaved(&mut untouched);
        assert_eq!(untouched, orig);
    }

    #[test]
    fn biquad_eq_handles_odd_length_and_nyquist_bypass() {
        let mut eq = BiquadEq::new(8000);
        eq.set_gains([6.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 6.0]);
        // 16 kHz band is above Nyquist for an 8 kHz stream and must stay bypassed.
        assert!(!eq.bands[9].active);

        let mut odd = vec![0.1_f32, -0.1, 0.2, -0.2, 0.3];
        let trailing = odd[4];
        eq.process_interleaved(&mut odd);
        assert!(odd.iter().all(|v| v.is_finite()));
        assert_eq!(odd[4], trailing);

        let mut empty: Vec<f32> = Vec::new();
        eq.process_interleaved(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn stereo_panner_sanitizes_and_clamps_params() {
        let mut panner = StereoPanner::new(48000);
        panner.set_params(true, f32::NAN, f32::NAN);
        assert!((panner.sound_r - 0.5).abs() < 1e-6);
        assert!((panner.speed - 5.0).abs() < 1e-6);

        let mut buf = vec![0.5_f32, -0.5].repeat(128);
        panner.process_interleaved(&mut buf);
        assert!(buf.iter().all(|v| v.is_finite()));

        panner.set_params(true, 99.0, -50.0);
        assert!((panner.sound_r - 3.5).abs() < 1e-6);
        assert!((panner.speed - 0.1).abs() < 1e-6);

        panner.set_params(false, 0.5, 5.0);
        let orig = vec![0.25_f32, 0.75].repeat(16);
        let mut bypass = orig.clone();
        panner.process_interleaved(&mut bypass);
        assert_eq!(bypass, orig);
    }

    fn build_wav_pcm16(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let byte_rate = sample_rate * channels as u32 * 2;
        let block_align = channels * 2;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn fft_convolver_sanitizes_gains_and_handles_ir_errors() {
        let mut conv = FftConvolver::new();
        conv.set_gains(f32::NAN, f32::INFINITY);
        assert_eq!(conv.main_gain, 1.0);
        assert_eq!(conv.send_gain, 0.0);
        conv.set_gains(-5.0, 99.0);
        assert_eq!(conv.main_gain, 0.0);
        assert_eq!(conv.send_gain, 8.0);

        assert!(conv.load_wav_ir(b"not a wav", 48000).is_err());
        assert!(!conv.active);
        conv.clear_ir();
        conv.shrink_unused_buffers();

        let mut buf = vec![0.5_f32, -0.5];
        conv.process_interleaved(&mut buf);
        assert_eq!(buf, vec![0.5, -0.5]);
    }

    #[test]
    fn fft_convolver_loads_valid_ir_and_processes_finite() {
        let mut pcm = Vec::with_capacity(64 * 2);
        for i in 0..64 {
            let l = if i == 0 {
                16000
            } else {
                ((i as i32 * 373) % 700) as i16
            };
            let r = if i == 0 {
                15000
            } else {
                ((i as i32 * 197) % 500) as i16
            };
            pcm.push(l);
            pcm.push(r);
        }
        let wav_44k = build_wav_pcm16(44100, 2, &pcm);
        let mut conv = FftConvolver::new();
        conv.load_wav_ir(&wav_44k, 48000)
            .expect("valid WAV IR should load");
        assert!(conv.active);
        conv.set_gains(0.5, 0.8);

        let mut samples = Vec::with_capacity(4096 * 2);
        for i in 0..4096 {
            let s = (2.0 * PI * 220.0 * (i as f32) / 48000.0).sin() * 0.25;
            samples.push(s);
            samples.push(-s);
        }
        let dry_only: Vec<f32> = samples.iter().map(|s| s * 0.5).collect();
        conv.process_interleaved(&mut samples);
        assert!(samples.iter().all(|v| v.is_finite()));
        assert!(
            samples
                .iter()
                .zip(dry_only.iter())
                .any(|(a, b)| (a - b).abs() > 1e-3),
            "expected wet convolution contribution"
        );

        // Clear/shrink then reload must reallocate working buffers safely.
        conv.clear_ir();
        assert!(!conv.active);
        conv.shrink_unused_buffers();
        conv.load_wav_ir(&wav_44k, 48000)
            .expect("reload after shrink");
        assert!(conv.active);
    }

    #[test]
    fn spectral_time_scaler_sanitizes_speed_and_handles_empty_and_odd_input() {
        let mut scaler = SpectralTimeScaler::new(0);
        assert_eq!(
            scaler.input_latency,
            SpectralTimeScaler::new(8000).input_latency
        );
        for speed in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            scaler.set_speed(speed);
            assert!(scaler.is_bypass());
            assert!(scaler.process_interleaved(&[], false).is_empty());
            assert!(scaler.process_interleaved(&[], true).is_empty());
        }
        scaler.set_speed(0.0);
        assert_eq!(scaler.speed_factor, 0.25);
        scaler.set_speed(99.0);
        assert_eq!(scaler.speed_factor, 4.0);
        scaler.set_speed(1.0 + 0.00005);
        let raw = [0.1, -0.2, -0.0, 0.0, 0.3];
        let output = scaler.process_interleaved(&raw, false);
        assert_eq!(
            output.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
            raw[..4].iter().map(|s| s.to_bits()).collect::<Vec<_>>()
        );
        assert_eq!(
            scaler.process_interleaved(
                &[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.2, 0.3],
                true
            ),
            [0.0, 0.0, 0.0, 0.2]
        );
        for speed in [0.25, 1.04, 4.0] {
            for frames in [0, 1, 3, 100, 2048] {
                let mut scaler = SpectralTimeScaler::new(48000);
                scaler.set_speed(speed);
                let mut input = scaler_test_tone(48000, frames, 220.0);
                if !input.is_empty() {
                    input[0] = f32::NAN;
                }
                if input.len() > 1 {
                    input[1] = f32::INFINITY;
                }
                input.push(f32::NAN); // Always ignore the unmatched sample.
                let output = scaler.process_interleaved(&input, true);
                assert_eq!(output.len() % 2, 0);
                assert!((output.len() / 2).abs_diff((frames as f64 / speed).floor() as usize) <= 1);
                assert!(output.iter().all(|v| v.is_finite()));
                assert!(scaler.process_interleaved(&[], true).is_empty());
            }
        }
    }

    #[test]
    fn resample_stage_sanitizes_non_finite_speed_and_handles_small_flush_input() {
        let mut stage = ResampleStage::new(48000, 48000);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            stage.set_rates(48000, 48000, bad);
            let input = vec![0.25_f32, -0.25];
            assert_eq!(stage.process_interleaved(&input, false), input);
        }
        let mut stage2 = ResampleStage::new(44100, 48000);
        let out = stage2.process_interleaved(&[0.2, -0.2], true);
        assert!(out.iter().all(|v| v.is_finite()));
    }
}
