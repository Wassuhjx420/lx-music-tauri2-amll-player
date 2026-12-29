use std::f32::consts::PI;
use std::sync::Arc;

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
    Async, FixedAsync, Resampler, SincInterpolationParameters, SincInterpolationType,
    WindowFunction,
};
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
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
        ReplayGainMode::Track => (info.track_gain_db.or(info.album_gain_db), info.track_peak.or(info.album_peak)),
        ReplayGainMode::Album => (info.album_gain_db.or(info.track_gain_db), info.album_peak.or(info.track_peak)),
    };
    let Some(gain_db) = gain_db.filter(|g| g.is_finite()) else {
        return 1.0;
    };
    let pre_amp_db = if pre_amp_db.is_nan() { 0.0 } else { pre_amp_db.clamp(-12.0, 12.0) };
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
    limited.min(f32::from_bits(1.0_f32.to_bits() - 1)).copysign(x)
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
                    resampled[ch].push((ir_ch[ch][i0] * (1.0 - frac) + ir_ch[ch][i1] * frac) * norm);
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
            let db = if s > 1e-12 {
                20.0 * s.log10()
            } else {
                MIN_DB
            };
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

/// Lightweight stereo WSOLA (Waveform Similarity Overlap-Add) time-scaler.
/// Converts input stereo stream by `speed_factor` (> 1.0 plays faster, < 1.0 slower)
/// while preserving original pitch. Bypassed cleanly when `speed_factor == 1.0`.
pub struct WsolaTimeScaler {
    window_frames: usize,
    overlap_frames: usize,
    search_frames: usize,
    hann: Vec<f32>,
    in_buf: Vec<f32>, // interleaved stereo frames
    out_buf: Vec<f32>,
    overlap_tail: Vec<f32>, // interleaved stereo (`overlap_frames * 2`)
    has_tail: bool,
    input_pos: f64,
    speed_factor: f64,
}

impl WsolaTimeScaler {
    pub fn new(sample_rate: u32) -> Self {
        let win = ((sample_rate as f32 * 0.045).round() as usize).max(512);
        let win = win + (win % 2);
        let overlap = win / 2;
        let search = ((sample_rate as f32 * 0.012).round() as usize).max(64);
        let mut hann = vec![0.0_f32; win];
        for (i, h) in hann.iter_mut().enumerate() {
            // Periodic Hann for perfect 50% overlap unity sum: sin^2(pi*i/win) when paired with complementary overlap
            *h = 0.5 * (1.0 - (2.0 * PI * i as f32 / win as f32).cos());
        }
        Self {
            window_frames: win,
            overlap_frames: overlap,
            search_frames: search,
            hann,
            in_buf: Vec::new(),
            out_buf: Vec::new(),
            overlap_tail: vec![0.0; overlap * 2],
            has_tail: false,
            input_pos: 0.0,
            speed_factor: 1.0,
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed_factor = if speed.is_finite() {
            speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
    }

    pub fn reset(&mut self) {
        self.in_buf.clear();
        self.out_buf.clear();
        self.overlap_tail.fill(0.0);
        self.has_tail = false;
        self.input_pos = 0.0;
    }

    #[inline]
    pub fn is_bypass(&self) -> bool {
        (self.speed_factor - 1.0).abs() < 0.005
    }

    pub fn process_interleaved(&mut self, input: &[f32], flush: bool) -> Vec<f32> {
        if self.is_bypass() && self.in_buf.is_empty() && !self.has_tail {
            return input.to_vec();
        }
        self.in_buf.extend_from_slice(input);

        let ha = self.overlap_frames;
        let win = self.window_frames;
        let hop_in = (ha as f64) * self.speed_factor;

        loop {
            let in_frames = self.in_buf.len() / 2;
            let center = self.input_pos.round() as usize;
            let need = center + win + self.search_frames;
            if in_frames < need {
                if flush && in_frames >= win {
                    // process remaining without further lookahead
                } else {
                    break;
                }
            }
            if in_frames < center + win {
                break;
            }

            if !self.has_tail {
                self.out_buf
                    .extend_from_slice(&self.in_buf[center * 2..(center + ha) * 2]);
                for i in 0..ha {
                    let s_idx = (center + ha + i) * 2;
                    let w = 1.0 - (i as f32 / ha as f32);
                    self.overlap_tail[i * 2] = self.in_buf[s_idx] * w;
                    self.overlap_tail[i * 2 + 1] = self.in_buf[s_idx + 1] * w;
                }
                self.has_tail = true;
                self.input_pos += hop_in;
                continue;
            }

            // Cross-correlate first `ha` frames of candidate segment against `overlap_tail`
            let search_end = (center + self.search_frames).min(in_frames.saturating_sub(win));
            let search_start = center.saturating_sub(self.search_frames / 2);
            let mut best_off = center.min(in_frames.saturating_sub(win));
            let mut best_corr = f32::NEG_INFINITY;

            for cand in search_start..=search_end {
                let mut corr = 0.0_f32;
                // Stride 2 for fast WSOLA similarity search
                for i in (0..ha).step_by(2) {
                    let tail_l = self.overlap_tail[i * 2];
                    let cand_l = self.in_buf[(cand + i) * 2];
                    corr += tail_l * cand_l;
                }
                if corr > best_corr {
                    best_corr = corr;
                    best_off = cand;
                }
            }

            // Cross-fade first half + save linear-faded second half as next tail
            for i in 0..ha {
                let fade_in = i as f32 / ha as f32;
                let s_idx = (best_off + i) * 2;
                self.out_buf
                    .push(self.overlap_tail[i * 2] + self.in_buf[s_idx] * fade_in);
                self.out_buf
                    .push(self.overlap_tail[i * 2 + 1] + self.in_buf[s_idx + 1] * fade_in);
            }
            for i in 0..ha {
                let fade_out = 1.0 - (i as f32 / ha as f32);
                let s_idx = (best_off + ha + i) * 2;
                self.overlap_tail[i * 2] = self.in_buf[s_idx] * fade_out;
                self.overlap_tail[i * 2 + 1] = self.in_buf[s_idx + 1] * fade_out;
            }
            self.input_pos += hop_in;
        }

        // Discard already consumed prefix while preserving search margin
        let discard_frames = (self.input_pos.floor() as usize).saturating_sub(self.search_frames);
        if discard_frames > 1024 {
            let max_discard = (self.in_buf.len() / 2).saturating_sub(win + self.search_frames);
            let actual = discard_frames.min(max_discard);
            if actual > 0 {
                self.in_buf.drain(..actual * 2);
                self.input_pos -= actual as f64;
            }
        }

        if flush && !self.in_buf.is_empty() {
            if self.has_tail {
                self.out_buf.extend_from_slice(&self.overlap_tail);
                self.has_tail = false;
            }
            self.in_buf.clear();
        }

        let _ = &self.hann; // kept if needed for alternative windowing
        std::mem::take(&mut self.out_buf)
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
        self.resampler = Async::<f32>::new_sinc(ratio, 4.0, &params, 512, 2, FixedAsync::Input).ok();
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
            ((self.in_queue.len() as f64) * ((self.out_sr as f64) / (self.in_sr as f64 * self.speed_ratio)))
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
                            let ratio = (self.out_sr as f64)
                                / ((self.in_sr as f64) * self.speed_ratio);
                            let keep_f = (((avail_frames as f64) * ratio).ceil() as usize + 64)
                                .min(out_f);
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
                if let Ok((_in_f, out_f)) =
                    resampler.process_into_buffer(&in_ad, &mut out_ad, None)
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
        assert!((actual - expected).abs() < 1e-5, "actual={actual}, expected={expected}");
    }

    #[test]
    fn replay_gain_modes_parse_case_insensitively_and_unknown_is_off() {
        for (text, mode) in [(" track ", ReplayGainMode::Track), ("ALBUM", ReplayGainMode::Album), ("Off", ReplayGainMode::Off), ("", ReplayGainMode::Off), ("invalid", ReplayGainMode::Off)] {
            assert_eq!(ReplayGainMode::parse(text), mode);
        }
    }

    #[test]
    fn replay_gain_modes_select_gains_and_peaks_with_fallback() {
        use crate::local_meta::ReplayGainInfo;
        let info = ReplayGainInfo { track_gain_db: Some(6.0), track_peak: Some(0.8), album_gain_db: Some(-6.0), album_peak: Some(0.9) };
        assert_eq!(compute_replay_gain_linear(ReplayGainMode::Off, Some(&info), 12.0, true), 1.0);
        assert_eq!(compute_replay_gain_linear(ReplayGainMode::Track, None, 12.0, true), 1.0);
        assert_gain(compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), 0.0, false), 10.0_f32.powf(6.0 / 20.0));
        assert_gain(compute_replay_gain_linear(ReplayGainMode::Album, Some(&info), 0.0, false), 10.0_f32.powf(-6.0 / 20.0));
        let track_only = ReplayGainInfo { album_gain_db: None, album_peak: None, ..info.clone() };
        let album_only = ReplayGainInfo { track_gain_db: None, track_peak: None, ..info };
        assert_gain(compute_replay_gain_linear(ReplayGainMode::Album, Some(&track_only), 0.0, true), 1.25);
        assert_gain(compute_replay_gain_linear(ReplayGainMode::Track, Some(&album_only), 0.0, true), 10.0_f32.powf(-6.0 / 20.0));
        let mixed = ReplayGainInfo { track_gain_db: Some(6.0), album_peak: Some(2.0), ..ReplayGainInfo::default() };
        assert_gain(compute_replay_gain_linear(ReplayGainMode::Track, Some(&mixed), 0.0, true), 0.5);
    }

    #[test]
    fn replay_gain_preamp_and_total_gain_are_bounded() {
        use crate::local_meta::ReplayGainInfo;
        for (gain, preamp, expected_db) in [(0.0, 6.0, 6.0), (-6.0, -6.0, -12.0), (0.0, 99.0, 12.0), (0.0, -99.0, -12.0), (20.0, 12.0, 24.0), (-20.0, -12.0, -24.0)] {
            let info = ReplayGainInfo { track_gain_db: Some(gain), ..ReplayGainInfo::default() };
            assert_gain(compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), preamp, false), 10.0_f32.powf(expected_db / 20.0));
        }
    }

    #[test]
    fn replay_gain_clipping_prevention_never_increases_gain() {
        use crate::local_meta::ReplayGainInfo;
        for mode in [ReplayGainMode::Track, ReplayGainMode::Album] {
            for (gain, peak, expected) in [(6.0, 1.0, 1.0), (0.0, 2.0, 0.5), (-6.0, 0.5, 10.0_f32.powf(-6.0 / 20.0)), (6.0, 0.25, 10.0_f32.powf(6.0 / 20.0))] {
                let info = ReplayGainInfo { track_gain_db: Some(gain), track_peak: Some(peak), ..ReplayGainInfo::default() };
                assert_gain(compute_replay_gain_linear(mode, Some(&info), 0.0, true), expected);
            }
        }
    }

    #[test]
    fn replay_gain_invalid_values_cannot_poison_audio() {
        use crate::local_meta::ReplayGainInfo;
        for gain in [None, Some(f32::NAN), Some(f32::INFINITY), Some(f32::NEG_INFINITY)] {
            let info = ReplayGainInfo { track_gain_db: gain, ..ReplayGainInfo::default() };
            assert_eq!(compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), 6.0, true), 1.0);
        }
        let nonfinite_preferred = ReplayGainInfo { track_gain_db: Some(f32::NAN), album_gain_db: Some(6.0), ..ReplayGainInfo::default() };
        assert_eq!(compute_replay_gain_linear(ReplayGainMode::Track, Some(&nonfinite_preferred), 0.0, false), 1.0);
        for peak in [None, Some(f32::NAN), Some(f32::INFINITY), Some(f32::NEG_INFINITY), Some(0.0), Some(-1.0)] {
            let info = ReplayGainInfo { track_gain_db: Some(6.0), track_peak: peak, ..ReplayGainInfo::default() };
            assert_gain(compute_replay_gain_linear(ReplayGainMode::Track, Some(&info), f32::NAN, true), 10.0_f32.powf(6.0 / 20.0));
            for preamp in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
                assert!(compute_replay_gain_linear(ReplayGainMode::Album, Some(&info), preamp, true).is_finite());
            }
        }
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
        let slope = (soft_limit_sample(0.98 + epsilon) - soft_limit_sample(0.98 - epsilon)) / (2.0 * epsilon);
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

    #[test]
    fn wsola_time_scaler_preserves_length_proportion() {
        let mut wsola = WsolaTimeScaler::new(48000);
        wsola.set_speed(1.5);
        let mut src = Vec::with_capacity(48000 * 2);
        for i in 0..48000 {
            let s = (2.0 * PI * 440.0 * (i as f32) / 48000.0).sin() * 0.3;
            src.push(s);
            src.push(s);
        }
        let out = wsola.process_interleaved(&src, true);
        let out_frames = out.len() / 2;
        assert!(out_frames > 28000 && out_frames < 36000);
    }

    fn assert_wsola_boundary_speed(speed: f64) {
        const SAMPLE_RATE: u32 = 8000;
        const INPUT_FRAMES: usize = SAMPLE_RATE as usize * 4;
        let input: Vec<f32> = (0..INPUT_FRAMES)
            .flat_map(|i| {
                let sample = (2.0 * PI * 220.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.3;
                [sample, -sample]
            })
            .collect();

        // Exercise both a single flush and packetized streaming with a final drain.
        for chunk_frames in [INPUT_FRAMES, 257] {
            let mut wsola = WsolaTimeScaler::new(SAMPLE_RATE);
            wsola.set_speed(speed);
            assert_eq!(wsola.speed_factor, speed);
            let mut output = Vec::new();
            for chunk in input.chunks(chunk_frames * 2) {
                output.extend(wsola.process_interleaved(chunk, false));
            }
            output.extend(wsola.process_interleaved(&[], true));
            assert_eq!(output.len() % 2, 0);
            assert!(output.iter().all(|sample| sample.is_finite()));
            assert!(output.iter().any(|sample| sample.abs() > 0.01));

            let output_frames = output.len() / 2;
            let expected_frames = INPUT_FRAMES as f64 / speed;
            let relative_error = (output_frames as f64 / expected_frames - 1.0).abs();
            assert!(
                relative_error < 0.05,
                "speed={speed}, chunk_frames={chunk_frames}, output_frames={output_frames}, expected={expected_frames}"
            );
        }
    }

    #[test]
    fn wsola_time_scaler_handles_maximum_rate_pitch_ratio() {
        assert_wsola_boundary_speed(4.0);
    }

    #[test]
    fn wsola_time_scaler_handles_minimum_rate_pitch_ratio() {
        assert_wsola_boundary_speed(0.5 / 1.5);
        assert_wsola_boundary_speed(0.333);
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
        assert!(out_frames > 23800 && out_frames < 24300, "out_frames={out_frames}");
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
            let l = if i == 0 { 16000 } else { ((i as i32 * 373) % 700) as i16 };
            let r = if i == 0 { 15000 } else { ((i as i32 * 197) % 500) as i16 };
            pcm.push(l);
            pcm.push(r);
        }
        let wav_44k = build_wav_pcm16(44100, 2, &pcm);
        let mut conv = FftConvolver::new();
        conv.load_wav_ir(&wav_44k, 48000).expect("valid WAV IR should load");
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
        conv.load_wav_ir(&wav_44k, 48000).expect("reload after shrink");
        assert!(conv.active);
    }

    #[test]
    fn wsola_time_scaler_sanitizes_speed_and_handles_empty_and_odd_input() {
        let mut wsola = WsolaTimeScaler::new(48000);
        wsola.set_speed(f64::NAN);
        assert!(wsola.is_bypass());
        wsola.set_speed(f64::INFINITY);
        assert!(wsola.is_bypass());
        wsola.set_speed(0.0);
        assert!((wsola.speed_factor - 0.25).abs() < 1e-9);
        wsola.set_speed(99.0);
        assert!((wsola.speed_factor - 4.0).abs() < 1e-9);
        wsola.set_speed(f64::NAN);
        assert!(wsola.process_interleaved(&[], true).is_empty());

        let mut wsola2 = WsolaTimeScaler::new(48000);
        wsola2.set_speed(1.5);
        let src: Vec<f32> = (0..2048)
            .flat_map(|i| {
                let s = (i as f32 * 0.01).sin() * 0.3;
                [s, -s]
            })
            .collect();
        let out = wsola2.process_interleaved(&src, true);
        assert!(out.iter().all(|v| v.is_finite()));
        let odd = wsola2.process_interleaved(&[0.1, 0.2, 0.3], true);
        assert!(odd.iter().all(|v| v.is_finite()));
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
