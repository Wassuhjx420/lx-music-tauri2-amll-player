//! Allocation-free stereo transition rendering after construction.

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use crate::audio::automix_types::{AutoMixPlan, TransitionStrategy};

pub const LOW_XOVER_HZ: f32 = 250.0;
pub const HIGH_XOVER_HZ: f32 = 3500.0;
const COEFFICIENT_RAMP_FRAMES: u32 = 64;

#[inline]
fn finite_sample(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

#[inline]
fn finite_clamp(value: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[inline]
fn unit(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

#[inline]
fn smoothstep(value: f64) -> f64 {
    let t = unit(value);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn cosine_ramp(value: f64) -> f64 {
    0.5 - 0.5 * (unit(value) * PI).cos()
}

#[inline]
fn retained_dry_gain(progress: f64, dry_end: f64) -> f32 {
    // Retain the body, share the midpoint equally, then leave room for the tail.
    let gain = if progress < 0.20 {
        1.0 - 0.02 * cosine_ramp(progress / 0.20)
    } else if progress < 0.50 {
        0.98 + (FRAC_1_SQRT_2 - 0.98) * cosine_ramp((progress - 0.20) / 0.30)
    } else {
        FRAC_1_SQRT_2 * (1.0 - cosine_ramp((progress - 0.50) / (dry_end - 0.50)))
    };
    gain as f32
}

#[inline]
fn compensated_low_shelf_db(bass_gain: f64, deck_gain: f32, minimum_db: f64) -> f32 {
    // Shelves only cut: never boost a quiet deck to chase the bass target.
    (20.0 * (bass_gain / (deck_gain as f64).max(1e-12)).log10())
        .clamp(minimum_db, 0.0) as f32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepFilterMode {
    LowPass,
    HighPass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShelfFilterMode {
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Coefficients {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Coefficients {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    fn shelf(sample_rate: f64, cutoff: f64, gain_db: f64, mode: ShelfFilterMode) -> Self {
        if gain_db == 0.0 {
            return Self::IDENTITY;
        }
        Self::shelf_continuous(sample_rate, cutoff, gain_db, mode)
    }

    fn shelf_continuous(sample_rate: f64, cutoff: f64, gain_db: f64, mode: ShelfFilterMode) -> Self {
        // RBJ second-order shelves with a monotonic, unity-slope response (S=1).
        // At 0 dB the numerator equals the denominator, but the cancelling poles
        // remain live so a returning shelf's signal histories decay continuously.
        let a = 10.0_f64.powf(gain_db / 40.0);
        let (sin, cos) = (2.0 * PI * cutoff / sample_rate).sin_cos();
        let beta = 2.0 * a.sqrt() * sin * FRAC_1_SQRT_2;
        let (b0, b1, b2, a0, a1, a2) = match mode {
            ShelfFilterMode::LowShelf => (
                a * ((a + 1.0) - (a - 1.0) * cos + beta),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - beta),
                (a + 1.0) + (a - 1.0) * cos + beta,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - beta,
            ),
            ShelfFilterMode::HighShelf => (
                a * ((a + 1.0) + (a - 1.0) * cos + beta),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                a * ((a + 1.0) + (a - 1.0) * cos - beta),
                (a + 1.0) - (a - 1.0) * cos + beta,
                2.0 * ((a - 1.0) - (a + 1.0) * cos),
                (a + 1.0) - (a - 1.0) * cos - beta,
            ),
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }

    fn butterworth(sample_rate: f64, cutoff: f64, mode: SweepFilterMode) -> Self {
        let omega = 2.0 * PI * cutoff / sample_rate;
        let (sin, cos) = omega.sin_cos();
        let alpha = sin / (2.0 * FRAC_1_SQRT_2);
        let inv_a0 = 1.0 / (1.0 + alpha);
        let (b0, b1) = match mode {
            SweepFilterMode::LowPass => ((1.0 - cos) * 0.5, 1.0 - cos),
            SweepFilterMode::HighPass => ((1.0 + cos) * 0.5, -(1.0 + cos)),
        };
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b0 * inv_a0,
            a1: -2.0 * cos * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
        }
    }

    fn all_pass(sample_rate: f64, cutoff: f64) -> Self {
        // LR4 LP + HP is the second-order all-pass with this denominator.
        let c = Self::butterworth(sample_rate, cutoff, SweepFilterMode::LowPass);
        Self {
            b0: c.a2,
            b1: c.a1,
            b2: 1.0,
            ..c
        }
    }

    #[inline]
    fn towards(self, target: Self, amount: f64) -> Self {
        Self {
            b0: self.b0 + (target.b0 - self.b0) * amount,
            b1: self.b1 + (target.b1 - self.b1) * amount,
            b2: self.b2 + (target.b2 - self.b2) * amount,
            a1: self.a1 + (target.a1 - self.a1) * amount,
            a2: self.a2 + (target.a2 - self.a2) * amount,
        }
    }
}

struct StereoBiquad {
    coefficients: Coefficients,
    x1: [f64; 2],
    x2: [f64; 2],
    y1: [f64; 2],
    y2: [f64; 2],
}

impl StereoBiquad {
    fn new(coefficients: Coefficients) -> Self {
        Self {
            coefficients,
            x1: [0.0; 2],
            x2: [0.0; 2],
            y1: [0.0; 2],
            y2: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.x1 = [0.0; 2];
        self.x2 = [0.0; 2];
        self.y1 = [0.0; 2];
        self.y2 = [0.0; 2];
    }

    #[inline]
    fn process(&mut self, input: (f64, f64)) -> (f64, f64) {
        let c = self.coefficients;
        if c == Coefficients::IDENTITY {
            // Keep DF-I histories live even at unity. Returning the input also
            // preserves tiny samples and signed zero without denormal gating.
            self.x2 = self.x1;
            self.x1 = [input.0, input.1];
            self.y2 = self.y1;
            self.y1 = self.x1;
            return input;
        }
        let mut output = [0.0; 2];
        for (ch, x) in [input.0, input.1].into_iter().enumerate() {
            // Direct form I retains signal histories during coefficient ramps.
            let y = c.b0 * x + c.b1 * self.x1[ch] + c.b2 * self.x2[ch]
                - c.a1 * self.y1[ch]
                - c.a2 * self.y2[ch];
            if y.is_finite() {
                self.x2[ch] = self.x1[ch];
                self.x1[ch] = x;
                self.y2[ch] = self.y1[ch];
                self.y1[ch] = if y.abs() < 1e-24 { 0.0 } else { y };
                output[ch] = self.y1[ch];
            } else {
                self.x1[ch] = 0.0;
                self.x2[ch] = 0.0;
                self.y1[ch] = 0.0;
                self.y2[ch] = 0.0;
            }
        }
        (output[0], output[1])
    }
}

struct Lr4Split {
    low: [StereoBiquad; 2],
    high: [StereoBiquad; 2],
}

impl Lr4Split {
    fn new(sample_rate: f64, cutoff: f64) -> Self {
        let lp = Coefficients::butterworth(sample_rate, cutoff, SweepFilterMode::LowPass);
        let hp = Coefficients::butterworth(sample_rate, cutoff, SweepFilterMode::HighPass);
        Self {
            low: [StereoBiquad::new(lp), StereoBiquad::new(lp)],
            high: [StereoBiquad::new(hp), StereoBiquad::new(hp)],
        }
    }

    fn reset(&mut self) {
        for filter in self.low.iter_mut().chain(self.high.iter_mut()) {
            filter.reset();
        }
    }

    #[inline]
    fn process(&mut self, input: (f64, f64)) -> ((f64, f64), (f64, f64)) {
        let low = self.low[0].process(input);
        let low = self.low[1].process(low);
        let high = self.high[0].process(input);
        let high = self.high[1].process(high);
        (low, high)
    }
}

/// Phase-compensated LR4 isolator. Unity gains give unity magnitude, not zero phase.
pub struct ThreeBandIsolator {
    low_split: Lr4Split,
    high_split: Lr4Split,
    low_phase: StereoBiquad,
    gains: [f64; 3],
    gain_step: f64,
}

impl ThreeBandIsolator {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(100) as f64;
        let high = (HIGH_XOVER_HZ as f64).min(sr * 0.419);
        let low = (LOW_XOVER_HZ as f64).min(high * 0.5);
        Self {
            low_split: Lr4Split::new(sr, low),
            high_split: Lr4Split::new(sr, high),
            low_phase: StereoBiquad::new(Coefficients::all_pass(sr, high)),
            gains: [1.0; 3],
            gain_step: 1.0 - (-1.0 / (0.003 * sr)).exp(),
        }
    }

    pub fn reset(&mut self) {
        self.low_split.reset();
        self.high_split.reset();
        self.low_phase.reset();
        self.gains = [1.0; 3];
    }

    #[inline]
    pub fn process_frame(
        &mut self,
        l: f32,
        r: f32,
        low_gain: f32,
        mid_gain: f32,
        high_gain: f32,
    ) -> (f32, f32) {
        for (gain, target) in self.gains.iter_mut().zip([low_gain, mid_gain, high_gain]) {
            let target = finite_clamp(target as f64, 0.0, 2.0, 0.0);
            *gain += (target - *gain) * self.gain_step;
        }
        let (low, mid_high) = self
            .low_split
            .process((finite_sample(l) as f64, finite_sample(r) as f64));
        // Without this compensation, the low band and the second split do not
        // share a phase response; simply nesting two splits is not a flat sum.
        let low = self.low_phase.process(low);
        let (mid, high) = self.high_split.process(mid_high);
        (
            finite_sample(
                (low.0 * self.gains[0] + mid.0 * self.gains[1] + high.0 * self.gains[2]) as f32,
            ),
            finite_sample(
                (low.1 * self.gains[0] + mid.1 * self.gains[1] + high.1 * self.gains[2]) as f32,
            ),
        )
    }
}

/// Butterworth sweep with a 0.5% coefficient-update deadband and 64-frame ramps.
pub struct SweepFilter {
    sample_rate: f64,
    mode: SweepFilterMode,
    cutoff_hz: f64,
    filter: StereoBiquad,
    target: Coefficients,
    ramp_remaining: u32,
}

impl SweepFilter {
    pub fn new(sample_rate: u32, mode: SweepFilterMode, cutoff_hz: f32) -> Self {
        let sr = sample_rate.max(100) as f64;
        let cutoff = finite_clamp(cutoff_hz as f64, 20.0, sr * 0.45, 20.0);
        let coefficients = Coefficients::butterworth(sr, cutoff, mode);
        Self {
            sample_rate: sr,
            mode,
            cutoff_hz: cutoff,
            filter: StereoBiquad::new(coefficients),
            target: coefficients,
            ramp_remaining: 0,
        }
    }

    pub fn set_cutoff(&mut self, cutoff_hz: f32) {
        let cutoff = finite_clamp(
            cutoff_hz as f64,
            20.0,
            self.sample_rate * 0.45,
            self.cutoff_hz,
        );
        if (cutoff - self.cutoff_hz).abs() <= self.cutoff_hz * 0.005 {
            return;
        }
        self.cutoff_hz = cutoff;
        self.target = Coefficients::butterworth(self.sample_rate, cutoff, self.mode);
        self.ramp_remaining = COEFFICIENT_RAMP_FRAMES;
    }

    pub fn reset(&mut self) {
        self.filter.reset();
        self.filter.coefficients = self.target;
        self.ramp_remaining = 0;
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.ramp_remaining > 0 {
            self.filter.coefficients = self
                .filter
                .coefficients
                .towards(self.target, 1.0 / self.ramp_remaining as f64);
            self.ramp_remaining -= 1;
        }
        let (l, r) = self
            .filter
            .process((finite_sample(l) as f64, finite_sample(r) as f64));
        (finite_sample(l as f32), finite_sample(r as f32))
    }
}

/// Phase-continuous DF-I shelf with 64-frame gain ramps.
/// A runtime 0 dB return retains cancelling poles; fresh/reset unity is bit-exact.
pub struct ShelfFilter {
    sample_rate: f64,
    mode: ShelfFilterMode,
    cutoff_hz: f64,
    current_gain_db: f64,
    gain_db: f64,
    filter: StereoBiquad,
    target: Coefficients,
    ramp_remaining: u32,
}

impl ShelfFilter {
    pub fn new(sample_rate: u32, mode: ShelfFilterMode, cutoff_hz: f32, gain_db: f32) -> Self {
        let sr = sample_rate.max(100) as f64;
        let cutoff = finite_clamp(cutoff_hz as f64, 20.0, sr * 0.45, 20.0);
        let gain = finite_clamp(gain_db as f64, -36.0, 36.0, 0.0);
        let coefficients = Coefficients::shelf(sr, cutoff, gain, mode);
        Self {
            sample_rate: sr,
            mode,
            cutoff_hz: cutoff,
            current_gain_db: gain,
            gain_db: gain,
            filter: StereoBiquad::new(coefficients),
            target: coefficients,
            ramp_remaining: 0,
        }
    }

    pub fn set_gain_db(&mut self, gain_db: f32) {
        let gain = finite_clamp(gain_db as f64, -36.0, 36.0, 0.0);
        if gain == self.gain_db {
            return;
        }
        self.gain_db = gain;
        self.target = Coefficients::shelf_continuous(self.sample_rate, self.cutoff_hz, gain, self.mode);
        self.ramp_remaining = COEFFICIENT_RAMP_FRAMES;
    }

    pub fn reset(&mut self) {
        self.filter.reset();
        self.current_gain_db = self.gain_db;
        self.target = Coefficients::shelf(self.sample_rate, self.cutoff_hz, self.gain_db, self.mode);
        self.filter.coefficients = self.target;
        self.ramp_remaining = 0;
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.ramp_remaining > 0 {
            if self.ramp_remaining == 1 {
                self.current_gain_db = self.gain_db;
                self.filter.coefficients = self.target;
            } else {
                self.current_gain_db +=
                    (self.gain_db - self.current_gain_db) / self.ramp_remaining as f64;
                self.filter.coefficients = Coefficients::shelf_continuous(
                    self.sample_rate,
                    self.cutoff_hz,
                    self.current_gain_db,
                    self.mode,
                );
            }
            self.ramp_remaining -= 1;
        }
        let (l, r) = self
            .filter
            .process((finite_sample(l) as f64, finite_sample(r) as f64));
        (finite_sample(l as f32), finite_sample(r as f32))
    }
}

/// Wet-only stereo echo. Add the returned tail to the separately faded dry deck.
pub struct DampedStereoEcho {
    buffer: Vec<[f32; 2]>,
    write_pos: usize,
    delay_frames: [usize; 2],
    damped: [f32; 2],
    damping_step: f32,
}

impl DampedStereoEcho {
    pub fn new(sample_rate: u32, delay_sec: f64) -> Self {
        let sr = sample_rate.max(100) as f64;
        let buffer_frames = sr as usize + 1;
        let delay = finite_clamp(delay_sec, 0.12, 0.75, 0.32);
        Self {
            buffer: vec![[0.0; 2]; buffer_frames],
            write_pos: 0,
            delay_frames: [
                ((delay * sr).round() as usize).clamp(1, buffer_frames - 1),
                ((delay * 1.04 * sr).round() as usize).clamp(1, buffer_frames - 1),
            ],
            damped: [0.0; 2],
            damping_step: (1.0 - (-2.0 * PI * 3500.0_f64.min(sr * 0.42) / sr).exp()) as f32,
        }
    }

    pub fn reset(&mut self) {
        self.buffer.fill([0.0; 2]);
        self.write_pos = 0;
        self.damped = [0.0; 2];
    }

    fn max_delay_frames(&self) -> usize {
        self.delay_frames[0].max(self.delay_frames[1])
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32, send: f32, wet_gain: f32) -> (f32, f32) {
        let send = finite_clamp(send as f64, 0.0, 1.0, 0.0) as f32;
        let wet_gain = finite_clamp(wet_gain as f64, 0.0, 2.0, 0.0) as f32;
        let mut wet = [0.0; 2];
        for (ch, input) in [finite_sample(l), finite_sample(r)].into_iter().enumerate() {
            let read =
                (self.write_pos + self.buffer.len() - self.delay_frames[ch]) % self.buffer.len();
            let delayed = self.buffer[read][ch];
            self.damped[ch] += self.damping_step * (delayed - self.damped[ch]);
            if self.damped[ch].abs() < 1e-20 {
                self.damped[ch] = 0.0;
            }
            self.buffer[self.write_pos][ch] = finite_sample(input * send + self.damped[ch] * 0.36);
            // Dampen the first return too, rather than only its later repeats.
            wet[ch] = finite_sample(self.damped[ch] * wet_gain);
        }
        self.write_pos += 1;
        if self.write_pos == self.buffer.len() {
            self.write_pos = 0;
        }
        (wet[0], wet[1])
    }
}

#[inline]
fn reverb_state(value: f32) -> f32 {
    if value.is_finite() && value.abs() >= 1e-20 {
        value
    } else {
        0.0
    }
}

fn reverb_prime_at_least(value: usize) -> usize {
    let mut candidate = value.max(2);
    loop {
        let mut divisor = 2;
        while divisor <= candidate / divisor && candidate % divisor != 0 {
            divisor += 1;
        }
        if divisor > candidate / divisor {
            return candidate;
        }
        candidate += 1;
    }
}

struct ReverbDelay {
    samples: Vec<f32>,
    position: usize,
}

impl ReverbDelay {
    fn new(frames: usize) -> Self {
        Self {
            samples: vec![0.0; frames],
            position: 0,
        }
    }

    fn reset(&mut self) {
        self.samples.fill(0.0);
        self.position = 0;
    }

    #[inline]
    fn read(&self) -> f32 {
        self.samples[self.position]
    }

    #[inline]
    fn write(&mut self, value: f32) {
        self.samples[self.position] = reverb_state(value);
        self.position += 1;
        if self.position == self.samples.len() {
            self.position = 0;
        }
    }
}

struct SchroederDiffuser {
    delay: [ReverbDelay; 2],
}

impl SchroederDiffuser {
    #[inline]
    fn process_frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let mut output = [0.0; 2];
        for ch in 0..2 {
            // H(z) = (z^-d - g) / (1 - g*z^-d), with g = 0.5.
            output[ch] = reverb_state(self.delay[ch].read() - input[ch] * 0.5);
            self.delay[ch].write(input[ch] + output[ch] * 0.5);
        }
        output
    }

    fn reset(&mut self) {
        for delay in &mut self.delay {
            delay.reset();
        }
    }
}

/// Wet-only, stereo-decorrelated 16-line feedback delay network.
/// All delay storage is allocated at construction, never during rendering/reset.
/// The orthogonal feedback matrix and sub-unity damped gains are contractive;
/// individual echoes can fluctuate, but the unforced network cannot build energy.
pub struct HadamardFdnReverb {
    diffusers: [SchroederDiffuser; 4],
    delays: [ReverbDelay; 16],
    damped: [f32; 16],
    decay: [f32; 16],
    damping_step: f32,
    highpass_step: f32,
    lowpass_step: f32,
    highpass_low: [f32; 2],
    lowpass: [f32; 2],
}

impl HadamardFdnReverb {
    pub fn new(sample_rate: u32) -> Self {
        const DIFFUSER_FRAMES_48K: [[usize; 2]; 4] =
            [[173, 181], [263, 277], [419, 431], [563, 571]];
        const DELAY_MS: [f64; 16] = [
            29.0, 31.7, 35.1, 38.3, 41.9, 45.7, 49.7, 53.9,
            58.3, 62.9, 67.7, 72.7, 77.9, 83.3, 89.3, 97.0,
        ];
        let sr = sample_rate.max(100) as f64;
        let mut previous = 1;
        let diffusers = std::array::from_fn(|stage| SchroederDiffuser {
            delay: std::array::from_fn(|ch| {
                let scaled = (DIFFUSER_FRAMES_48K[stage][ch] as f64 * sr / 48000.0)
                    .round() as usize;
                let frames = reverb_prime_at_least(scaled.max(previous + 1));
                previous = frames;
                ReverbDelay::new(frames)
            }),
        });
        previous = 15;
        let delays: [ReverbDelay; 16] = std::array::from_fn(|line| {
            // Rounding scaled primes alone loses coprimality at other rates.
            // Choose distinct primes after scaling, including at very low rates.
            let scaled = (DELAY_MS[line] * 0.001 * sr).round() as usize;
            let frames = reverb_prime_at_least(scaled.max(16).max(previous + 1));
            previous = frames;
            ReverbDelay::new(frames)
        });
        let decay = std::array::from_fn(|line| {
            (10.0_f64.powf(-3.0 * delays[line].samples.len() as f64 / (2.6 * sr)) as f32)
                .min(0.919_999)
        });
        let pole_step = |cutoff: f64| {
            (1.0 - (-2.0 * PI * cutoff.min(sr * 0.42) / sr).exp()) as f32
        };
        Self {
            diffusers,
            delays,
            damped: [0.0; 16],
            decay,
            damping_step: pole_step(4500.0),
            highpass_step: pole_step(180.0),
            lowpass_step: pole_step(7500.0),
            highpass_low: [0.0; 2],
            lowpass: [0.0; 2],
        }
    }

    pub fn reset(&mut self) {
        for diffuser in &mut self.diffusers {
            diffuser.reset();
        }
        for delay in &mut self.delays {
            delay.reset();
        }
        self.damped = [0.0; 16];
        self.highpass_low = [0.0; 2];
        self.lowpass = [0.0; 2];
    }

    #[inline]
    fn hadamard(values: &mut [f32; 16]) {
        let mut half = 1;
        while half < 16 {
            for start in (0..16).step_by(half * 2) {
                for offset in 0..half {
                    let a = values[start + offset];
                    let b = values[start + offset + half];
                    values[start + offset] = a + b;
                    values[start + offset + half] = a - b;
                }
            }
            half *= 2;
        }
        // Four butterfly stages, 64 adds/subtracts; H/4 is orthonormal.
        for value in values {
            *value *= 0.25;
        }
    }

    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32, send: f32, wet_gain: f32) -> (f32, f32) {
        const TAP_GAIN: f32 = 0.353_553_38; // 1 / sqrt(8) per stereo projection.
        let send = finite_clamp(send as f64, 0.0, 1.0, 0.0) as f32;
        let wet_gain = finite_clamp(wet_gain as f64, 0.0, 2.0, 0.0) as f32;
        let mut input = [finite_sample(l) * send, finite_sample(r) * send];
        for diffuser in &mut self.diffusers {
            input = diffuser.process_frame(input);
        }
        let mut feedback = [0.0; 16];
        let mut wet = [0.0; 2];
        for (line, value) in feedback.iter_mut().enumerate() {
            let delayed = self.delays[line].read();
            let sign = if line & 2 == 0 { 1.0 } else { -1.0 };
            wet[line & 1] += delayed * (sign * TAP_GAIN);
            self.damped[line] = reverb_state(
                self.damped[line] + self.damping_step * (delayed - self.damped[line]),
            );
            *value = self.damped[line] * self.decay[line];
        }
        Self::hadamard(&mut feedback);
        for (line, value) in feedback.into_iter().enumerate() {
            let sign = if line & 2 == 0 { 1.0 } else { -1.0 };
            self.delays[line].write(value + input[line & 1] * (sign * TAP_GAIN));
        }
        for (ch, value) in wet.iter_mut().enumerate() {
            self.highpass_low[ch] = reverb_state(
                self.highpass_low[ch] + self.highpass_step * (*value - self.highpass_low[ch]),
            );
            let highpassed = *value - self.highpass_low[ch];
            self.lowpass[ch] = reverb_state(
                self.lowpass[ch] + self.lowpass_step * (highpassed - self.lowpass[ch]),
            );
            *value = finite_sample(self.lowpass[ch] * wet_gain);
        }
        // Keep the network running at zero wet gain, but return exact silence.
        if wet_gain == 0.0 { (0.0, 0.0) } else { (wet[0], wet[1]) }
    }
}

enum AutoMixTailEffect {
    Reverb(HadamardFdnReverb),
    Echo(DampedStereoEcho),
}

/// Wet-only continuation of a spatial transition, added to Deck B after MixEnd.
/// The live delay lines advance without new input; rendering never allocates.
pub struct AutoMixPostTail {
    effect: AutoMixTailEffect,
    wet_gain: f32,
    silence_hold_frames: u64,
    max_frames: u64,
    rendered_frames: u64,
    silent_frames: u64,
    fade_frames: u64,
    fade_elapsed: Option<u64>,
    finished: bool,
}

impl AutoMixPostTail {
    fn new(effect: AutoMixTailEffect, sample_rate: u32, wet_gain: f32) -> Self {
        // Match the processors' minimum rate so their delay times and this
        // lifetime still use the same clock for invalid/very low input rates.
        let sample_rate = sample_rate.max(100);
        // A quiet gap between echo pulses can span the longest stereo delay.
        // Cover that whole cycle plus 100 ms before committing to the fade.
        let silence_hold_frames = u64::from(sample_rate).div_ceil(10) + match &effect {
            AutoMixTailEffect::Echo(echo) => echo.max_delay_frames() as u64,
            AutoMixTailEffect::Reverb(_) => 0,
        };
        Self {
            effect,
            wet_gain,
            silence_hold_frames,
            max_frames: (sample_rate as f64 * 2.8) as u64,
            rendered_frames: 0,
            silent_frames: 0,
            fade_frames: ((sample_rate as f64 * 0.120).round() as u64).max(2),
            fade_elapsed: None,
            finished: false,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Advance the inherited effect by one frame with a zero send.
    /// After 100 ms below -72 dBFS (plus a full longest delay for echo),
    /// or before the 2.8 s limit, a 120 ms cosine window closes the return
    /// to exact silence.
    #[inline]
    pub fn next_frame(&mut self) -> (f32, f32) {
        if self.finished {
            return (0.0, 0.0);
        }
        let wet = match &mut self.effect {
            AutoMixTailEffect::Reverb(reverb) => {
                reverb.process_frame(0.0, 0.0, 0.0, self.wet_gain)
            }
            AutoMixTailEffect::Echo(echo) => {
                echo.process_frame(0.0, 0.0, 0.0, self.wet_gain)
            }
        };
        const SILENCE_LINEAR: f32 = 0.000_251_188_64; // -72 dBFS.
        if wet.0.abs().max(wet.1.abs()) < SILENCE_LINEAR {
            self.silent_frames += 1;
        } else {
            self.silent_frames = 0;
        }
        if self.fade_elapsed.is_none()
            && (self.silent_frames >= self.silence_hold_frames
                || self.rendered_frames >= self.max_frames - self.fade_frames)
        {
            self.fade_elapsed = Some(0);
        }
        let gain = if let Some(elapsed) = self.fade_elapsed {
            self.fade_elapsed = Some(elapsed + 1);
            if elapsed + 1 == self.fade_frames {
                self.finished = true;
                0.0
            } else {
                (1.0 - cosine_ramp(elapsed as f64 / (self.fade_frames - 1) as f64)) as f32
            }
        } else {
            1.0
        };
        self.rendered_frames += 1;
        if self.finished {
            return (0.0, 0.0);
        }
        (finite_sample(wet.0 * gain), finite_sample(wet.1 * gain))
    }
}

/// Per-overlap mixer. Construct off the render thread; rendering/reset do not allocate.
pub struct AutoMixTransitionMixer {
    sample_rate: u32,
    plan: AutoMixPlan,
    deck_a_rg: f32,
    deck_b_rg: f32,
    b_level_match: f32,
    target_a_rg: f32,
    target_b_gain: f32,
    gain_step: f32,
    shelf_a: [ShelfFilter; 2],
    shelf_b: [ShelfFilter; 2],
    echo: DampedStereoEcho,
    reverb: HadamardFdnReverb,
    wet_gain: f32,
}

impl AutoMixTransitionMixer {
    pub fn new(sample_rate: u32, mut plan: AutoMixPlan, deck_a_rg: f32, deck_b_rg: f32) -> Self {
        plan.bass_swap_center = finite_clamp(plan.bass_swap_center, 0.35, 0.65, 0.5);
        plan.bass_swap_width = finite_clamp(plan.bass_swap_width, 0.04, 0.25, 0.1);
        let echo = DampedStereoEcho::new(sample_rate, plan.echo_delay_sec);
        let reverb = HadamardFdnReverb::new(sample_rate);
        let b_level_match = plan.b_level_match_linear();
        let deck_a_rg = finite_clamp(deck_a_rg as f64, 0.0, 16.0, 1.0) as f32;
        let deck_b_rg = finite_clamp(deck_b_rg as f64, 0.0, 16.0, 1.0) as f32;
        let (shelf_a, shelf_b) = Self::shelves(sample_rate, plan.strategy);
        Self {
            sample_rate,
            plan,
            deck_a_rg: finite_clamp(deck_a_rg as f64, 0.0, 16.0, 1.0) as f32,
            deck_b_rg: finite_clamp(deck_b_rg as f64, 0.0, 16.0, 1.0) as f32,
            b_level_match,
            target_a_rg: deck_a_rg,
            target_b_gain: deck_b_rg * b_level_match,
            gain_step: 1.0 - (-1.0 / (sample_rate.max(1) as f32 * 0.02)).exp(),
            shelf_a,
            shelf_b,
            echo,
            reverb,
            wet_gain: 0.0,
        }
    }

    pub fn set_replay_gains(&mut self, a: f32, b: f32, residual_level: f32) {
        self.target_a_rg = finite_clamp(a as f64, 0.0, 16.0, 1.0) as f32;
        self.target_b_gain = finite_clamp((b * residual_level) as f64, 0.0, 64.0, 1.0) as f32;
    }

    pub fn b_output_gain(&self) -> f32 { self.deck_b_rg * self.b_level_match }

    /// Move the live spatial return into a wet-only post-MixEnd channel.
    /// This allocates a fresh, silent replacement processor for the mixer.
    pub fn take_post_tail(&mut self) -> Option<AutoMixPostTail> {
        let effect = match self.plan.strategy {
            TransitionStrategy::SmartReverbFade => AutoMixTailEffect::Reverb(std::mem::replace(
                &mut self.reverb,
                HadamardFdnReverb::new(self.sample_rate),
            )),
            TransitionStrategy::SmartEchoFade => AutoMixTailEffect::Echo(std::mem::replace(
                &mut self.echo,
                DampedStereoEcho::new(self.sample_rate, self.plan.echo_delay_sec),
            )),
            _ => return None,
        };
        let wet_gain = std::mem::replace(&mut self.wet_gain, 0.0);
        Some(AutoMixPostTail::new(effect, self.sample_rate, wet_gain))
    }

    fn shelves(sample_rate: u32, strategy: TransitionStrategy) -> ([ShelfFilter; 2], [ShelfFilter; 2]) {
        use ShelfFilterMode::{HighShelf, LowShelf};
        let (a_cutoff, b_mode, b_cutoff, b_gain) = match strategy {
            TransitionStrategy::BeatmatchBassSwap => (250.0, LowShelf, 250.0, -36.0),
            TransitionStrategy::BeatmatchFilterSweep => (380.0, HighShelf, 1600.0, -16.0),
            TransitionStrategy::SmartReverbFade => (250.0, LowShelf, 250.0, -12.0),
            TransitionStrategy::SmartEchoFade => (250.0, LowShelf, 250.0, -10.0),
            TransitionStrategy::SmoothEnergyFade => (250.0, LowShelf, 250.0, -18.0),
            TransitionStrategy::Gapless => (250.0, LowShelf, 250.0, 0.0),
        };
        let b_second_gain = match strategy {
            TransitionStrategy::BeatmatchBassSwap => -36.0,
            TransitionStrategy::BeatmatchFilterSweep => -10.0,
            _ => 0.0,
        };
        (
            [
                ShelfFilter::new(sample_rate, LowShelf, a_cutoff, 0.0),
                ShelfFilter::new(sample_rate, LowShelf, 250.0, 0.0),
            ],
            [
                ShelfFilter::new(sample_rate, b_mode, b_cutoff, b_gain),
                ShelfFilter::new(sample_rate, LowShelf, 250.0, b_second_gain),
            ],
        )
    }

    pub fn reset(&mut self) {
        self.deck_a_rg = self.target_a_rg;
        self.deck_b_rg = self.target_b_gain;
        self.b_level_match = 1.0;
        (self.shelf_a, self.shelf_b) = Self::shelves(self.sample_rate, self.plan.strategy);
        self.echo.reset();
        self.reverb.reset();
        self.wet_gain = 0.0;
    }

    #[inline]
    pub fn mix_frame(
        &mut self,
        a_l: f32,
        a_r: f32,
        b_l: f32,
        b_r: f32,
        progress: f64,
    ) -> (f32, f32) {
        self.deck_a_rg += (self.target_a_rg - self.deck_a_rg) * self.gain_step;
        let b_gain = self.b_output_gain();
        self.deck_b_rg = b_gain + (self.target_b_gain - b_gain) * self.gain_step;
        self.b_level_match = 1.0;
        // RG/remaining level match precede filters and sends exactly once.
        let a = (
            finite_sample(a_l * self.deck_a_rg),
            finite_sample(a_r * self.deck_a_rg),
        );
        let b_gain = self.deck_b_rg * self.b_level_match;
        let b = (
            finite_sample(b_l * b_gain),
            finite_sample(b_r * b_gain),
        );
        let p = unit(progress);
        if self.plan.strategy == TransitionStrategy::Gapless {
            return if p < 1.0 { a } else { b };
        }
        let eq_a = (p * FRAC_PI_2).cos() as f32;
        let eq_b = (p * FRAC_PI_2).sin() as f32;
        // Easing the equal-power angle gives both decks zero-slope endpoints.
        let smooth_angle = smoothstep(p) * FRAC_PI_2;
        let s_a = smooth_angle.cos() as f32;
        let s_b = smooth_angle.sin() as f32;

        let mut wet_tail = (0.0, 0.0);
        let processed = match self.plan.strategy {
            TransitionStrategy::BeatmatchBassSwap => {
                let swap = cosine_ramp(
                    (p - (self.plan.bass_swap_center - self.plan.bass_swap_width * 0.5))
                        / self.plan.bass_swap_width,
                );
                // A 0.72 power splits the difference between amplitude and power
                // complementarity: -1.32 dB uncorrelated / +1.69 dB coherent at
                // the midpoint. Split the cut over two shelves (-72 dB total).
                let shelf_db = |bass_gain: f64, deck_gain: f32| {
                    compensated_low_shelf_db(bass_gain, deck_gain, -72.0) * 0.5
                };
                let a_db = shelf_db((1.0 - swap).powf(0.72), eq_a);
                let b_db = shelf_db(swap.powf(0.72), eq_b);
                let mut a_filtered = a;
                let mut b_filtered = b;
                for filter in &mut self.shelf_a {
                    filter.set_gain_db(a_db);
                    a_filtered = filter.process_frame(a_filtered.0, a_filtered.1);
                }
                for filter in &mut self.shelf_b {
                    filter.set_gain_db(b_db);
                    b_filtered = filter.process_frame(b_filtered.0, b_filtered.1);
                }
                (
                    a_filtered.0 * eq_a + b_filtered.0 * eq_b,
                    a_filtered.1 * eq_a + b_filtered.1 * eq_b,
                )
            }
            TransitionStrategy::BeatmatchFilterSweep => {
                // Trade the sub/body first; keep A's vocal range while B opens
                // its upper presence instead of cutting both around 800 Hz.
                self.shelf_a[0].set_gain_db((-24.0 * smoothstep((p - 0.20) / 0.80)) as f32);
                self.shelf_b[0].set_gain_db((-16.0 * (1.0 - smoothstep(p / 0.70))) as f32);
                self.shelf_b[1].set_gain_db((-10.0 * (1.0 - smoothstep(p / 0.60))) as f32);
                let a_filtered = self.shelf_a[0].process_frame(a.0, a.1);
                let b_filtered = self.shelf_b[0].process_frame(b.0, b.1);
                let b_filtered = self.shelf_b[1].process_frame(b_filtered.0, b_filtered.1);
                (
                    a_filtered.0 * eq_a + b_filtered.0 * eq_b,
                    a_filtered.1 * eq_a + b_filtered.1 * eq_b,
                )
            }
            TransitionStrategy::SmartReverbFade | TransitionStrategy::SmartEchoFade => {
                let is_reverb = self.plan.strategy == TransitionStrategy::SmartReverbFade;
                let (dry_end, max_send, max_wet, bass_cut) = if is_reverb {
                    (0.88, 0.45, 0.65, -12.0)
                } else {
                    (0.90, 0.38, 0.60, -10.0)
                };
                let a_gain = retained_dry_gain(p, dry_end);
                // Send rises as the dry body yields, then stops before A ends.
                let send = (max_send * cosine_ramp((p - 0.28) / 0.32)
                    * (1.0 - cosine_ramp((p - (dry_end - 0.20)) / 0.20))) as f32;
                // Keep the wet return open at MixEnd; only its send closes.
                self.wet_gain = (max_wet * cosine_ramp((p - 0.30) / 0.25)) as f32;
                wet_tail = if is_reverb {
                    self.reverb.process_frame(a.0, a.1, send, self.wet_gain)
                } else {
                    self.echo.process_frame(a.0, a.1, send, self.wet_gain)
                };
                self.shelf_b[0]
                    .set_gain_db((bass_cut * (1.0 - cosine_ramp((p - 0.15) / 0.45))) as f32);
                let b_filtered = self.shelf_b[0].process_frame(b.0, b.1);
                (
                    a.0 * a_gain + wet_tail.0 + b_filtered.0 * s_b,
                    a.1 * a_gain + wet_tail.1 + b_filtered.1 * s_b,
                )
            }
            TransitionStrategy::SmoothEnergyFade => {
                // One power-complementary bass handoff, rather than two
                // overlapping cuts. A owns the lows before 30%, B after 70%.
                // Double easing flattens the square-root endpoints; compensate
                // the deck fades so the midpoint shelves both return to unity.
                let bass = smoothstep(smoothstep((p - 0.30) / 0.40));
                self.shelf_a[0]
                    .set_gain_db(compensated_low_shelf_db((1.0 - bass).sqrt(), s_a, -18.0));
                self.shelf_b[0]
                    .set_gain_db(compensated_low_shelf_db(bass.sqrt(), s_b, -18.0));
                let a_filtered = self.shelf_a[0].process_frame(a.0, a.1);
                let b_filtered = self.shelf_b[0].process_frame(b.0, b.1);
                (
                    a_filtered.0 * s_a + b_filtered.0 * s_b,
                    a_filtered.1 * s_a + b_filtered.1 * s_b,
                )
            }
            TransitionStrategy::Gapless => unreachable!(),
        };

        if p == 0.0 {
            return a;
        }
        if p == 1.0 {
            return match self.plan.strategy {
                TransitionStrategy::SmartReverbFade | TransitionStrategy::SmartEchoFade => (
                    finite_sample(b.0 + wet_tail.0),
                    finite_sample(b.1 + wet_tail.1),
                ),
                _ => b,
            };
        }
        (finite_sample(processed.0), finite_sample(processed.1))
    }

    /// Render all complete output frames, treating missing input samples as silence.
    /// An unmatched final output sample is zeroed. Progress advances once per frame.
    pub fn mix_interleaved(
        &mut self,
        a: &[f32],
        b: &[f32],
        out: &mut [f32],
        start_progress: f64,
        progress_per_frame: f64,
    ) {
        let step = if progress_per_frame.is_finite() {
            progress_per_frame
        } else {
            0.0
        };
        let mut frames = out.chunks_exact_mut(2);
        for (i, frame) in frames.by_ref().enumerate() {
            let offset = i * 2;
            let (l, r) = self.mix_frame(
                a.get(offset).copied().unwrap_or(0.0),
                a.get(offset + 1).copied().unwrap_or(0.0),
                b.get(offset).copied().unwrap_or(0.0),
                b.get(offset + 1).copied().unwrap_or(0.0),
                start_progress + step * i as f64,
            );
            frame[0] = l;
            frame[1] = r;
        }
        frames.into_remainder().fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_RATE: u32 = 48000;
    const STRATEGIES: [TransitionStrategy; 6] = [
        TransitionStrategy::Gapless,
        TransitionStrategy::BeatmatchBassSwap,
        TransitionStrategy::BeatmatchFilterSweep,
        TransitionStrategy::SmartReverbFade,
        TransitionStrategy::SmartEchoFade,
        TransitionStrategy::SmoothEnergyFade,
    ];

    fn plan(strategy: TransitionStrategy) -> AutoMixPlan {
        AutoMixPlan {
            strategy,
            mix_duration_sec: 8.0,
            echo_delay_sec: 0.12,
            ..AutoMixPlan::gapless(20.0)
        }
    }

    fn tone(frame: usize, frequency: f64) -> f32 {
        (0.3 * (2.0 * PI * frequency * frame as f64 / SAMPLE_RATE as f64).sin()) as f32
    }

    fn uncorrelated_pink_band(low_hz: f64, high_hz: f64) -> Vec<(f32, f32)> {
        // Equal energy per logarithmic interval approximates pink noise. Use
        // disjoint integer-Hz bins so the decks are exactly uncorrelated over
        // the one-second measurement, without a random-test tolerance.
        let frequencies: [[f64; 8]; 2] = std::array::from_fn(|deck| {
            std::array::from_fn(|bin| {
                let fraction = (2 * bin + deck) as f64 / 16.0 + 1.0 / 32.0;
                (low_hz * (high_hz / low_hz).powf(fraction)).round()
            })
        });
        (0..SAMPLE_RATE as usize)
            .map(|frame| {
                let phase = 2.0 * PI * frame as f64 / SAMPLE_RATE as f64;
                let samples: [f32; 2] = std::array::from_fn(|deck| {
                    (frequencies[deck]
                        .iter()
                        .enumerate()
                        .map(|(bin, frequency)| {
                            (frequency * phase + 0.37 * (bin * bin + deck) as f64).sin()
                        })
                        .sum::<f64>() * (0.3 / 8.0_f64.sqrt())) as f32
                });
                (samples[0], samples[1])
            })
            .collect()
    }

    fn uncorrelated_band_gain_db(
        strategy: TransitionStrategy,
        progress: f64,
        input: &[(f32, f32)],
        low_hz: f64,
        high_hz: f64,
    ) -> f64 {
        let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 1.0, 1.0);
        let measurement_filters = || [
            StereoBiquad::new(Coefficients::butterworth(
                SAMPLE_RATE as f64, low_hz, SweepFilterMode::HighPass,
            )),
            StereoBiquad::new(Coefficients::butterworth(
                SAMPLE_RATE as f64, high_hz, SweepFilterMode::LowPass,
            )),
        ];
        let mut input_band = measurement_filters();
        let mut output_band = measurement_filters();
        let mut input_energy = 0.0;
        let mut output_energy = 0.0;
        // Let coefficient and signal histories settle for one complete cycle.
        for frame in 0..input.len() * 2 {
            let (a, b) = input[frame % input.len()];
            let output = mixer.mix_frame(a, a, b, b, progress);
            let reference = input_band[0].process((a as f64, b as f64));
            let reference = input_band[1].process(reference);
            let measured = output_band[0].process((output.0 as f64, output.1 as f64));
            let measured = output_band[1].process(measured);
            if frame >= input.len() {
                input_energy += (reference.0.powi(2) + reference.1.powi(2)) * 0.5;
                output_energy += measured.0.powi(2);
            }
        }
        10.0 * (output_energy / input_energy).log10()
    }

    #[test]
    fn smooth_energy_fade_keeps_uncorrelated_bass_full_through_the_handoff() {
        let bass = uncorrelated_pink_band(20.0, 250.0);
        let mut lowest_db = f64::INFINITY;
        for progress in [0.0, 0.2, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.65, 0.7, 0.8, 1.0] {
            let gain_db = uncorrelated_band_gain_db(
                TransitionStrategy::SmoothEnergyFade, progress, &bass, 20.0, 250.0,
            );
            lowest_db = lowest_db.min(gain_db);
            assert!((-2.0..=1.5).contains(&gain_db), "p={progress}, bass={gain_db} dB");
            if progress == 0.5 {
                eprintln!("SmoothEnergyFade midpoint 20-250 Hz: {gain_db:.3} dB");
            }
        }
        let broadband = uncorrelated_pink_band(20.0, 16000.0);
        let broadband_bass_db = uncorrelated_band_gain_db(
            TransitionStrategy::SmoothEnergyFade, 0.5, &broadband, 20.0, 250.0,
        );
        assert!((-2.5..=1.5).contains(&broadband_bass_db), "broadband bass={broadband_bass_db}");
        eprintln!("SmoothEnergyFade lowest bass: {lowest_db:.3} dB; broadband midpoint bass: {broadband_bass_db:.3} dB");
    }

    #[test]
    fn spatial_fades_retain_a_dry_body_then_leave_only_a_smooth_tail() {
        for (strategy, dry_end) in [
            (TransitionStrategy::SmartReverbFade, 0.88),
            (TransitionStrategy::SmartEchoFade, 0.90),
        ] {
            let dry_at = |progress| {
                // Empty delay lines isolate the actual dry render, not a
                // duplicate formula or a wet-contaminated RMS measurement.
                let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 1.0, 1.0);
                mixer.mix_frame(1.0, -1.0, 0.0, 0.0, progress).0
            };
            assert!(dry_at(0.20) >= 0.97, "{strategy:?}: A lost its early body");
            let midpoint_db = 20.0 * (dry_at(0.50) as f64).log10();
            assert!((-4.5..=-1.5).contains(&midpoint_db), "{strategy:?}: A={midpoint_db} dB");
            assert!(dry_at(dry_end - 0.03) > 0.005, "{strategy:?}: A ended early");
            for progress in [dry_end, 0.95, 0.99, 1.0] {
                assert_eq!(dry_at(progress), 0.0, "{strategy:?}: p={progress}");
            }
            eprintln!("{strategy:?} midpoint A dry: {midpoint_db:.3} dB; dry end: {dry_end}");

            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 1.0, 1.0);
            let frames = SAMPLE_RATE as usize * 2;
            let mut previous = 0.0;
            let mut tail_energy = 0.0;
            let mut mix_end_energy = 0.0;
            for frame in 0..=frames {
                let progress = frame as f64 / frames as f64;
                let x = tone(frame, 800.0) + tone(frame, 5000.0) * 0.5;
                let output = mixer.mix_frame(x, -x, 0.0, 0.0, progress).0;
                if progress >= dry_end && progress < 0.95 {
                    tail_energy += (output as f64).powi(2);
                }
                if progress >= 0.99 {
                    mix_end_energy += (output as f64).powi(2);
                }
                previous = output;
            }
            assert!(tail_energy > 1e-6, "{strategy:?}: no wet tail after dry fade");
            assert!(mix_end_energy > 1e-8, "{strategy:?}: wet faded before MixEnd");
            assert_ne!(previous, 0.0, "{strategy:?}: wet was cut at MixEnd");
        }
    }

    #[test]
    fn spatial_post_tails_continue_the_live_return_and_decay_smoothly() {
        for strategy in [TransitionStrategy::SmartReverbFade, TransitionStrategy::SmartEchoFade] {
            let mut plan = plan(strategy);
            plan.echo_delay_sec = 0.32;
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan.clone(), 0.7, 1.3);
            let mut reference = AutoMixTransitionMixer::new(SAMPLE_RATE, plan, 0.7, 1.3);
            let frames = SAMPLE_RATE as usize * 2;
            let mut previous = (0.0, 0.0);
            for frame in 0..=frames {
                let p = (frame as f64 / frames as f64).min(1.0 - 1e-9);
                let x = tone(frame, 440.0) + tone(frame, 1100.0) * 0.5;
                previous = mixer.mix_frame(x, -x, 0.0, 0.0, p);
                assert_eq!(previous, reference.mix_frame(x, -x, 0.0, 0.0, p));
            }
            let mut tail = mixer.take_post_tail().expect("spatial return");
            assert!(!tail.is_finished());
            let first = tail.next_frame();
            // An uninterrupted mixer is the sample-exact oracle: moving the
            // effect must neither replay the last frame nor skip the next one.
            assert_eq!(first, reference.mix_frame(0.0, 0.0, 0.0, 0.0, 1.0));
            assert!((first.0 - previous.0).abs() < 0.02, "{strategy:?}: handoff click");
            assert!((first.1 - previous.1).abs() < 0.02, "{strategy:?}: handoff click");
            previous = first;
            let mut rendered = 1;
            let mut late_energy = 0.0;
            let mut first_energy = (first.0 as f64).powi(2) + (first.1 as f64).powi(2);
            let mut penultimate = first;
            while !tail.is_finished() {
                let output = tail.next_frame();
                assert!(output.0.is_finite() && output.1.is_finite());
                let raw = reference.mix_frame(0.0, 0.0, 0.0, 0.0, 1.0);
                if rendered < SAMPLE_RATE as usize / 2 {
                    assert_eq!(output, raw, "{strategy:?}: return changed before ring-down");
                    first_energy += (output.0 as f64).powi(2) + (output.1 as f64).powi(2);
                } else {
                    late_energy += (output.0 as f64).powi(2) + (output.1 as f64).powi(2);
                }
                penultimate = previous;
                previous = output;
                rendered += 1;
                assert!(rendered <= (SAMPLE_RATE as f64 * 2.8) as usize, "{strategy:?}: tail overrun");
            }
            assert!(rendered > SAMPLE_RATE as usize / 2, "{strategy:?}: tail ended early");
            assert!(late_energy > 1e-10 && late_energy < first_energy, "{strategy:?}: non-decaying tail");
            assert!(penultimate.0.abs().max(penultimate.1.abs()) < 1e-6, "{strategy:?}: abrupt tail end");
            assert_eq!(previous, (0.0, 0.0));
            for _ in 0..4 {
                assert_eq!(tail.next_frame(), (0.0, 0.0));
                assert!(tail.is_finished());
            }
            // The moved processor has been replaced with a genuinely empty one.
            assert_eq!(mixer.mix_frame(1.0, -1.0, 0.0, 0.0, 1.0), (0.0, 0.0));
            eprintln!("{strategy:?} post tail: {:.3}s", rendered as f64 / SAMPLE_RATE as f64);
        }
    }

    #[test]
    fn echo_post_tail_preserves_sparse_returns_after_a_long_delay_mix() {
        let mut plan = plan(TransitionStrategy::SmartEchoFade);
        plan.mix_duration_sec = 4.5;
        plan.a_bpm = Some(95.0);
        plan.echo_delay_sec = 60.0 / 95.0 * 0.75;
        let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan.clone(), 1.0, 1.0);
        let mut reference = AutoMixTransitionMixer::new(SAMPLE_RATE, plan, 1.0, 1.0);
        let mix_frames = (4.5 * SAMPLE_RATE as f64) as usize;
        let burst_start = (3.32 * SAMPLE_RATE as f64) as usize;
        let burst_end = (3.34 * SAMPLE_RATE as f64) as usize;
        for frame in 0..=mix_frames {
            let input = if (burst_start..burst_end).contains(&frame) {
                (0.8 * (2.0 * PI * 800.0 * (frame - burst_start) as f64
                    / SAMPLE_RATE as f64).sin()) as f32
            } else {
                0.0
            };
            let progress = frame as f64 / mix_frames as f64;
            mixer.mix_frame(input, -input, 0.0, 0.0, progress);
            reference.mix_frame(input, -input, 0.0, 0.0, progress);
        }
        let mut tail = mixer.take_post_tail().expect("echo return");
        let mut rendered = 0;
        let mut return_peak = 0.0_f32;
        let mut late_peak = 0.0_f32;
        let mut previous = (0.0_f32, 0.0_f32);
        while !tail.is_finished() {
            let output = tail.next_frame();
            let raw = reference.mix_frame(0.0, 0.0, 0.0, 0.0, 1.0);
            let elapsed = rendered as f64 / SAMPLE_RATE as f64;
            let peak = output.0.abs().max(output.1.abs());
            assert!(output.0.is_finite() && output.1.is_finite());
            // The third repeat arrives about 242 ms after MixEnd, well past
            // the old 100 ms quiet qualification plus 120 ms terminal fade.
            if elapsed < 1.0 {
                assert_eq!(output, raw, "pending echo attenuated at {elapsed}s");
            }
            if (0.240..=0.300).contains(&elapsed) {
                return_peak = return_peak.max(peak);
            }
            if elapsed >= 2.0 {
                late_peak = late_peak.max(peak);
            }
            if tail.is_finished() {
                assert_eq!((output.0.to_bits(), output.1.to_bits()), (0, 0));
                assert!(previous.0.abs().max(previous.1.abs()) < 1e-6, "abrupt echo cutoff");
            }
            previous = output;
            rendered += 1;
            assert!(rendered <= (SAMPLE_RATE as f64 * 2.8) as usize, "echo tail overrun");
        }
        assert!(rendered > SAMPLE_RATE as usize, "echo ended between pending returns");
        assert!(return_peak > 0.01, "240-300 ms echo below -40 dBFS: {return_peak}");
        assert!(late_peak > 0.0 && late_peak < return_peak * 0.05, "echo did not decay");
        for _ in 0..4 {
            assert_eq!(tail.next_frame(), (0.0, 0.0));
            assert!(tail.is_finished());
        }
        eprintln!("95 BPM sparse echo: {:.3} dBFS at 240-300 ms; tail {:.3}s",
            20.0 * return_peak.log10(), rendered as f64 / SAMPLE_RATE as f64);
    }

    #[test]
    fn silent_post_tails_finish_early_after_a_complete_fade_window() {
        for (strategy, echo_delay_sec) in [
            (TransitionStrategy::SmartReverbFade, 0.12),
            (TransitionStrategy::SmartEchoFade, 0.12),
            (TransitionStrategy::SmartEchoFade, 60.0 / 95.0 * 0.75),
            (TransitionStrategy::SmartEchoFade, 0.75),
        ] {
            for sample_rate in [0, 1000, 44100, SAMPLE_RATE] {
                let mut plan = plan(strategy);
                plan.echo_delay_sec = echo_delay_sec;
                let mut mixer = AutoMixTransitionMixer::new(sample_rate, plan, 1.0, 1.0);
                mixer.mix_frame(0.0, 0.0, 0.0, 0.0, 1.0);
                let mut tail = mixer.take_post_tail().expect("spatial return");
                let mut rendered = 0;
                while !tail.is_finished() {
                    assert_eq!(tail.next_frame(), (0.0, 0.0));
                    rendered += 1;
                    assert!(rendered <= sample_rate.max(100));
                }
                let sr = sample_rate.max(100) as f64;
                let elapsed = rendered as f64 / sr;
                let delay_sec = if strategy == TransitionStrategy::SmartEchoFade {
                    (echo_delay_sec * 1.04 * sr).round() / sr
                } else {
                    0.0
                };
                // Echo additionally qualifies the longest (right) delay; the
                // last quiet frame is shared with the complete 120 ms fade.
                assert!((elapsed - (0.220 + delay_sec)).abs() <= 1.0 / sr + 1e-9,
                    "{strategy:?}, delay={echo_delay_sec}s: {elapsed}s");
            }
        }
    }

    #[test]
    fn post_tail_duration_limit_uses_a_full_cosine_fade_to_exact_zero() {
        let sample_rate = 1000;
        let mut echo = DampedStereoEcho::new(sample_rate, 0.75);
        let mut reference = DampedStereoEcho::new(sample_rate, 0.75);
        for _ in 0..sample_rate * 2 {
            echo.process_frame(1.0, -1.0, 1.0, 0.6);
            reference.process_frame(1.0, -1.0, 1.0, 0.6);
        }
        let mut tail = AutoMixPostTail::new(AutoMixTailEffect::Echo(echo), sample_rate, 0.6);
        let frames = (sample_rate as f64 * 2.8) as usize;
        let fade_frames = (sample_rate as f64 * 0.120) as usize;
        let mut previous = (0.0_f32, 0.0_f32);
        for frame in 0..frames {
            let raw = reference.process_frame(0.0, 0.0, 0.0, 0.6);
            let output = tail.next_frame();
            assert!(raw.0.abs() > 0.001 && raw.1.abs() > 0.001, "fixture decayed before limit");
            if frame <= frames - fade_frames {
                assert_eq!(output, raw, "fade began before the final 120 ms");
            } else if frame == frames - fade_frames / 2 {
                let ratio = output.0 / raw.0;
                assert!((0.48..0.52).contains(&ratio), "cosine midpoint: {ratio}");
            }
            if frame + 1 == frames {
                assert_eq!((output.0.to_bits(), output.1.to_bits()), (0, 0));
                assert!(previous.0.abs().max(previous.1.abs()) < 1e-5, "abrupt duration cutoff");
                assert!(tail.is_finished());
            } else {
                assert!(!tail.is_finished(), "tail ended before its duration limit");
            }
            previous = output;
        }
        assert_eq!(tail.next_frame(), (0.0, 0.0));
    }

    #[test]
    fn non_spatial_mixers_never_export_a_post_tail() {
        for strategy in [
            TransitionStrategy::BeatmatchBassSwap,
            TransitionStrategy::BeatmatchFilterSweep,
            TransitionStrategy::SmoothEnergyFade,
            TransitionStrategy::Gapless,
        ] {
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 1.0, 1.0);
            mixer.mix_frame(0.5, -0.5, 0.2, -0.2, 1.0);
            assert!(mixer.take_post_tail().is_none(), "{strategy:?}");
        }
    }

    #[test]
    fn filter_sweep_keeps_uncorrelated_midrange_and_800_hz_full() {
        let midrange = uncorrelated_pink_band(250.0, 3500.0);
        let around_800 = uncorrelated_pink_band(780.0, 820.0);
        let midrange_db = uncorrelated_band_gain_db(
            TransitionStrategy::BeatmatchFilterSweep, 0.5, &midrange, 250.0, 3500.0,
        );
        let around_800_db = uncorrelated_band_gain_db(
            TransitionStrategy::BeatmatchFilterSweep, 0.5, &around_800, 250.0, 3500.0,
        );
        assert!(midrange_db >= -2.0, "midrange={midrange_db} dB");
        assert!(around_800_db >= -2.5, "800 Hz={around_800_db} dB");
        eprintln!("BeatmatchFilterSweep midpoint 250-3500 Hz: {midrange_db:.3} dB; around 800 Hz: {around_800_db:.3} dB");
    }

    #[test]
    fn damped_echo_softens_the_first_wet_return() {
        let mut gains = [0.0; 2];
        for (index, frequency) in [800.0, 10000.0].into_iter().enumerate() {
            let mut echo = DampedStereoEcho::new(SAMPLE_RATE, 0.12);
            let first_return = echo.delay_frames[0];
            let mut input_energy = 0.0;
            let mut wet_energy = 0.0;
            for frame in 0..first_return + 4800 {
                let x = tone(frame, frequency);
                let wet = echo.process_frame(x, x, 1.0, 1.0).0;
                // Measure after the LP settles, before feedback can return.
                if frame >= first_return + 1200 {
                    input_energy += (tone(frame - first_return, frequency) as f64).powi(2);
                    wet_energy += (wet as f64).powi(2);
                }
            }
            gains[index] = 10.0 * (wet_energy / input_energy).log10();
        }
        assert!(gains[0] > -0.5, "first-return body lost: {gains:?}");
        assert!(gains[1] < -7.0, "first-return treble was not damped: {gains:?}");
        eprintln!("Echo first return: 800 Hz {:.3} dB; 10 kHz {:.3} dB", gains[0], gains[1]);
    }

    #[test]
    fn three_band_isolator_unity_gains_preserves_signal_energy() {
        // Include the crossovers themselves: nested splits without low-band
        // phase compensation can pass far-away tones but fail this flat-sum test.
        for frequency in [80.0, 250.0, 1000.0, 3500.0, 8000.0] {
            let mut unity = ThreeBandIsolator::new(SAMPLE_RATE);
            let mut no_bass = ThreeBandIsolator::new(SAMPLE_RATE);
            let mut input_energy = 0.0;
            let mut unity_energy = [0.0; 2];
            let mut cut_energy = 0.0;
            for frame in 0..SAMPLE_RATE as usize {
                let x = tone(frame, frequency);
                let output = unity.process_frame(x, -x * 0.6, 1.0, 1.0, 1.0);
                let cut = no_bass.process_frame(x, x, 0.0, 1.0, 1.0);
                assert!(
                    output.0.is_finite()
                        && output.1.is_finite()
                        && cut.0.is_finite()
                        && cut.1.is_finite()
                );
                if frame > SAMPLE_RATE as usize / 4 {
                    input_energy += (x as f64).powi(2);
                    unity_energy[0] += (output.0 as f64).powi(2);
                    unity_energy[1] += (output.1 as f64 / 0.6).powi(2);
                    cut_energy += (cut.0 as f64).powi(2);
                }
            }
            for energy in unity_energy {
                let gain_db = 10.0 * (energy / input_energy).log10();
                assert!(
                    gain_db.abs() < 0.5,
                    "frequency={frequency}, gain_db={gain_db}"
                );
            }
            let cut_db = 10.0 * (cut_energy / input_energy).log10();
            if frequency == 80.0 {
                assert!(cut_db < -20.0, "bass cut={cut_db} dB");
            } else if frequency >= 1000.0 {
                assert!(cut_db.abs() < 0.5, "frequency={frequency}, cut_db={cut_db}");
            }
        }
    }

    #[test]
    fn three_band_isolator_reset_restores_unity_state() {
        let mut isolator = ThreeBandIsolator::new(SAMPLE_RATE);
        let reference: Vec<_> = (0..1024)
            .map(|frame| {
                let x = tone(frame, 80.0) + tone(frame, 3500.0);
                isolator.process_frame(x, -x, 1.0, 1.0, 1.0)
            })
            .collect();
        for frame in 0..1024 {
            let x = tone(frame, 250.0);
            isolator.process_frame(x, x, 0.0, 0.5, 0.25);
        }
        isolator.reset();
        for (frame, expected) in reference.into_iter().enumerate() {
            let x = tone(frame, 80.0) + tone(frame, 3500.0);
            assert_eq!(isolator.process_frame(x, -x, 1.0, 1.0, 1.0), expected);
        }
    }

    #[test]
    fn sweep_filter_attenuates_stopband_and_stays_stable_under_rapid_sweeps() {
        let mut hp = SweepFilter::new(SAMPLE_RATE, SweepFilterMode::HighPass, 25.0);
        let mut lp = SweepFilter::new(SAMPLE_RATE, SweepFilterMode::LowPass, 20000.0);
        hp.set_cutoff(25.1);
        assert_eq!(
            hp.cutoff_hz, 25.0,
            "sub-0.5% changes must not recompute coefficients"
        );
        for frame in 0..10000 {
            let p = frame as f64 / 9999.0;
            hp.set_cutoff((25.0 * 80.0_f64.powf(p)) as f32);
            lp.set_cutoff((20000.0 * 0.02_f64.powf(p)) as f32);
            let x = tone(frame, 80.0) + tone(frame, 8000.0) * 0.5;
            for output in [hp.process_frame(x, -x), lp.process_frame(x, -x)] {
                assert!(output.0.is_finite() && output.1.is_finite());
                assert!(
                    output.0.abs() < 2.0 && output.1.abs() < 2.0,
                    "unstable sweep: {output:?}"
                );
            }
        }
        hp.set_cutoff(2000.0);
        lp.set_cutoff(400.0);
        hp.reset();
        lp.reset();
        let mut hp_energy = 0.0;
        let mut lp_energy = 0.0;
        let mut input_energy = 0.0;
        for frame in 0..24000 {
            let low = tone(frame, 80.0);
            let high = tone(frame, 8000.0);
            let h = hp.process_frame(low, low).0;
            let l = lp.process_frame(high, high).0;
            if frame >= 12000 {
                hp_energy += (h as f64).powi(2);
                lp_energy += (l as f64).powi(2);
                input_energy += (low as f64).powi(2);
            }
        }
        assert!(hp_energy / input_energy < 0.001);
        assert!(lp_energy / input_energy < 0.001);
    }

    #[test]
    fn shelf_filter_zero_db_is_exact_identity_before_and_after_gain_ramps() {
        for mode in [ShelfFilterMode::LowShelf, ShelfFilterMode::HighShelf] {
            let mut shelf = ShelfFilter::new(SAMPLE_RATE, mode, 250.0, 0.0);
            let assert_bit_identity = |shelf: &mut ShelfFilter| {
                assert_eq!(shelf.filter.coefficients, Coefficients::IDENTITY);
                for x in [-0.0, 0.0, f32::MIN_POSITIVE, 1e-30, -0.125, 0.75] {
                    let output = shelf.process_frame(x, -x);
                    assert_eq!(output.0.to_bits(), x.to_bits(), "{mode:?}");
                    assert_eq!(output.1.to_bits(), (-x).to_bits(), "{mode:?}");
                }
            };
            assert_bit_identity(&mut shelf);
            let mut previous = shelf.process_frame(0.25, -0.125);
            for gain_db in [-36.0, -8.0, 0.0] {
                shelf.set_gain_db(gain_db);
                for frame in 0..COEFFICIENT_RAMP_FRAMES {
                    // On the last ramp frame, compare against the continuous
                    // RBJ recurrence with the SAME live histories, not bypass.
                    let expected = if gain_db == 0.0 && frame + 1 == COEFFICIENT_RAMP_FRAMES {
                        let mut reference = StereoBiquad {
                            coefficients: Coefficients::shelf_continuous(SAMPLE_RATE as f64, 250.0, 0.0, mode),
                            x1: shelf.filter.x1, x2: shelf.filter.x2,
                            y1: shelf.filter.y1, y2: shelf.filter.y2,
                        };
                        Some(reference.process((0.25, -0.125)))
                    } else { None };
                    let output = shelf.process_frame(0.25, -0.125);
                    assert!(output.0.is_finite() && output.1.is_finite());
                    if let Some(expected) = expected {
                        assert_eq!(output, (expected.0 as f32, expected.1 as f32));
                        assert!((output.0 - previous.0).abs() < 0.02, "{mode:?}: final-ramp impulse");
                    }
                    previous = output;
                }
                assert_eq!(shelf.ramp_remaining, 0);
                assert_eq!(shelf.filter.coefficients, shelf.target);
            }
            let c = shelf.filter.coefficients;
            assert_ne!(c, Coefficients::IDENTITY);
            assert_eq!(c.b0, 1.0);
            assert_eq!(c.b1, c.a1);
            assert_eq!(c.b2, c.a2);
            // The residual state must decay smoothly, not be thrown away at
            // bypass. Once settled, arbitrary unity PCM passes without an echo.
            for _ in 0..4096 {
                let output = shelf.process_frame(0.25, -0.125);
                assert!((output.0 - previous.0).abs() < 0.02, "{mode:?}: post-ramp impulse");
                previous = output;
            }
            for frame in 0..1024 {
                let x = tone(frame, 80.0) + tone(frame, 3500.0);
                let output = shelf.process_frame(x, -x);
                assert!((output.0 - x).abs() < 1e-6 && (output.1 + x).abs() < 1e-6, "{mode:?}: {output:?}");
            }
            shelf.reset();
            assert_bit_identity(&mut shelf);
        }
    }

    #[test]
    fn shelf_filters_cut_only_the_intended_band_and_stay_stable_when_ramped() {
        for mode in [ShelfFilterMode::LowShelf, ShelfFilterMode::HighShelf] {
            for frequency in [80.0, 8000.0] {
                let cutoff = if mode == ShelfFilterMode::LowShelf { 250.0 } else { 650.0 };
                let mut shelf = ShelfFilter::new(SAMPLE_RATE, mode, cutoff, -36.0);
                let mut input_energy = 0.0;
                let mut output_energy = 0.0;
                for frame in 0..24000 {
                    let x = tone(frame, frequency);
                    let output = shelf.process_frame(x, -x);
                    if frame >= 12000 {
                        input_energy += (x as f64).powi(2);
                        output_energy += (output.0 as f64).powi(2);
                    }
                }
                let gain_db = 10.0 * (output_energy / input_energy).log10();
                let cut = (mode == ShelfFilterMode::LowShelf) == (frequency == 80.0);
                if cut {
                    assert!(gain_db < -30.0, "{mode:?}, frequency={frequency}, gain={gain_db}");
                } else {
                    assert!(gain_db.abs() < 0.5, "{mode:?}, frequency={frequency}, gain={gain_db}");
                }
                for frame in 0..10000 {
                    if frame % 97 == 0 {
                        shelf.set_gain_db(if frame % 194 == 0 { 0.0 } else { -36.0 });
                    }
                    let x = tone(frame, 80.0) + tone(frame, 3500.0);
                    let output = shelf.process_frame(x, -x);
                    assert!(output.0.is_finite() && output.1.is_finite());
                    assert!(output.0.abs() < 2.0 && output.1.abs() < 2.0, "{mode:?}: {output:?}");
                }
            }
        }
    }

    #[test]
    fn damped_stereo_echo_decays_to_silence_and_never_diverges() {
        let mut echo = DampedStereoEcho::new(SAMPLE_RATE, 0.2);
        let mut peaks = [0.0_f32; 6];
        let mut first_nonzero = [None; 2];
        for frame in 0..SAMPLE_RATE as usize * peaks.len() {
            let impulse = if frame == 0 { 1.0 } else { 0.0 };
            let output = echo.process_frame(impulse, impulse, 1.0, 1.0);
            for (ch, x) in [output.0, output.1].into_iter().enumerate() {
                assert!(x.is_finite() && x.abs() < 2.0);
                if x != 0.0 && first_nonzero[ch].is_none() {
                    first_nonzero[ch] = Some(frame);
                }
                peaks[frame / SAMPLE_RATE as usize] =
                    peaks[frame / SAMPLE_RATE as usize].max(x.abs());
            }
        }
        assert_eq!(first_nonzero, [Some(9600), Some(9984)]);
        for pair in peaks.windows(2) {
            assert!(pair[1] < pair[0], "non-decaying echo: {peaks:?}");
        }
        assert!(peaks[5] < 1e-8, "echo did not ring down: {peaks:?}");
    }

    #[test]
    fn hadamard_fdn_reverb_decays_smoothly_and_stays_bounded() {
        let mut reverb = HadamardFdnReverb::new(SAMPLE_RATE);
        let mut peaks = [0.0_f32; 6];
        let mut energy = [0.0_f64; 6];
        let mut channel_energy = [0.0_f64; 2];
        let mut difference_energy = 0.0;
        for frame in 0..SAMPLE_RATE as usize * peaks.len() {
            let impulse = if frame == 0 { 1.0 } else { 0.0 };
            let (l, r) = reverb.process_frame(impulse, impulse, 1.0, 1.0);
            let window = frame / SAMPLE_RATE as usize;
            for (ch, sample) in [l, r].into_iter().enumerate() {
                assert!(sample.is_finite() && sample.abs() < 2.0);
                peaks[window] = peaks[window].max(sample.abs());
                energy[window] += (sample as f64).powi(2);
                channel_energy[ch] += (sample as f64).powi(2);
            }
            difference_energy += (l as f64 - r as f64).powi(2);
        }
        // Monotonic decay is an envelope property, not a per-sample property
        // of an impulse response with differently timed reflections.
        for pair in peaks.windows(2) {
            assert!(pair[1] < pair[0], "non-decaying peak envelope: {peaks:?}");
        }
        for pair in energy.windows(2) {
            assert!(pair[1] < pair[0], "non-decaying RMS envelope: {energy:?}");
        }
        assert!(peaks[0] > 1e-4 && peaks[5] < peaks[0] * 1e-4, "tail: {peaks:?}");
        assert!(channel_energy.iter().all(|energy| *energy > 1e-4));
        assert!(difference_energy > (channel_energy[0] + channel_energy[1]) * 0.1);
    }

    #[test]
    fn hadamard_fdn_reverb_preserves_matrix_energy_and_reset_is_repeatable() {
        let mut values = std::array::from_fn(|i| i as f32 - 7.5);
        let energy: f32 = values.iter().map(|x| x * x).sum();
        HadamardFdnReverb::hadamard(&mut values);
        let transformed_energy: f32 = values.iter().map(|x| x * x).sum();
        assert!((transformed_energy - energy).abs() < 1e-5);
        for sr in [0, 8000, 44100, 48000, 96000, 192000] {
            let reverb = HadamardFdnReverb::new(sr);
            for (line, delay) in reverb.delays.iter().enumerate() {
                let frames = delay.samples.len();
                assert!(frames >= 16);
                assert_eq!(reverb_prime_at_least(frames), frames);
                assert!((0.0..0.92).contains(&reverb.decay[line]));
                assert!(reverb.delays[..line].iter().all(|other| other.samples.len() != frames));
            }
        }
        let mut reverb = HadamardFdnReverb::new(SAMPLE_RATE);
        let render = |reverb: &mut HadamardFdnReverb| -> Vec<_> {
            (0..12000)
                .map(|frame| reverb.process_frame(tone(frame, 440.0), 0.0, 0.55, 0.7))
                .collect()
        };
        let reference = render(&mut reverb);
        assert_eq!(reverb.process_frame(1.0, -1.0, 0.55, 0.0), (0.0, 0.0));
        reverb.reset();
        assert_eq!(render(&mut reverb), reference);
    }

    #[test]
    fn live_replay_gain_updates_ramp_the_remaining_b_gain_once() {
        let plan = plan(TransitionStrategy::Gapless);
        let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan, 1.0, 1.0);
        let before = mixer.mix_frame(0.0, 0.0, 0.2, 0.2, 1.0).0;
        mixer.set_replay_gains(0.5, 2.0, 0.25);
        let first = mixer.mix_frame(0.0, 0.0, 0.2, 0.2, 1.0).0;
        assert!(first < before && before - first < 0.001);
        let mut last = first;
        for _ in 0..SAMPLE_RATE {
            let next = mixer.mix_frame(0.0, 0.0, 0.2, 0.2, 1.0).0;
            assert!((next - last).abs() < 0.001);
            last = next;
        }
        assert!((last - 0.1).abs() < 1e-4);
        assert!((mixer.b_output_gain() - 0.5).abs() < 1e-4);
    }

    #[test]
    fn mixer_applies_b_level_match_gain_at_endpoint() {
        assert_eq!(AutoMixPlan::gapless(20.0).b_level_match_linear(), 1.0);
        let b = (0.4, -0.6);
        let deck_b_rg = 1.7;
        for strategy in STRATEGIES {
            let mut plan = plan(strategy);
            plan.b_level_match_db = -6.0206;
            // Honor the public helper's gain range; its current -6 dB clamp
            // maps this request to ~0.501187 rather than exactly 0.5.
            let expected_gain = deck_b_rg * plan.b_level_match_linear();
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan, 1.0, deck_b_rg);
            assert_eq!(mixer.mix_frame(0.2, -0.3, b.0, b.1, 1.0),
                (b.0 * expected_gain, b.1 * expected_gain), "{strategy:?}");
            mixer.reset();
            assert_eq!(mixer.mix_frame(0.2, -0.3, b.0, b.1, 1.0),
                (b.0 * expected_gain, b.1 * expected_gain), "{strategy:?} after reset");
        }
    }

    #[test]
    fn mixer_boundary_endpoints_match_pure_decks_with_replay_gain() {
        let a = (0.5, -0.25);
        let b = (-0.2, 0.35);
        let rg_a = 0.6;
        let rg_b = 1.7;
        for strategy in STRATEGIES {
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), rg_a, rg_b);
            let mut reference = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), rg_a, rg_b);
            assert_eq!(
                mixer.mix_frame(a.0, a.1, b.0, b.1, 0.0),
                (a.0 * rg_a, a.1 * rg_a),
                "{strategy:?}"
            );
            reference.mix_frame(a.0, a.1, b.0, b.1, 0.0);
            // Warm every processor, including a live echo tail, before MixEnd.
            for frame in 0..16000 {
                let p = frame as f64 / 16000.0;
                let output = mixer.mix_frame(a.0, a.1, b.0, b.1, p);
                assert_eq!(output, reference.mix_frame(a.0, a.1, b.0, b.1, p));
                assert!(output.0.is_finite() && output.1.is_finite());
            }
            let near_end = mixer.mix_frame(a.0, a.1, b.0, b.1, 1.0 - 1e-7);
            assert_eq!(near_end, reference.mix_frame(a.0, a.1, b.0, b.1, 1.0 - 1e-7));
            let end = mixer.mix_frame(a.0, a.1, b.0, b.1, 1.0);
            if let Some(mut post_tail) = reference.take_post_tail() {
                let wet = post_tail.next_frame();
                assert_eq!(end, (b.0 * rg_b + wet.0, b.1 * rg_b + wet.1), "{strategy:?}");
                let mut after_end = mixer.take_post_tail().expect("spatial return at MixEnd");
                assert_eq!(after_end.next_frame(), post_tail.next_frame(), "{strategy:?}: boundary state");
            } else {
                if strategy != TransitionStrategy::Gapless {
                    assert!((near_end.0 - b.0 * rg_b).abs() < 1e-5, "{strategy:?}");
                    assert!((near_end.1 - b.1 * rg_b).abs() < 1e-5, "{strategy:?}");
                }
                assert_eq!(end, (b.0 * rg_b, b.1 * rg_b), "{strategy:?}");
            }
            assert_eq!(
                mixer.mix_frame(a.0, a.1, b.0, b.1, 0.0),
                (a.0 * rg_a, a.1 * rg_a),
                "{strategy:?}"
            );
        }
    }

    #[test]
    fn mixer_high_replay_gain_preserves_exact_endpoints_and_continuity() {
        let a = (0.03125, -0.0625);
        let b = (0.05, -0.075);
        let rg = 10.0;
        for strategy in STRATEGIES {
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), rg, rg);
            let mut reference = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), rg, rg);
            assert_eq!(
                mixer.mix_frame(a.0, a.1, b.0, b.1, 0.0),
                (a.0 * rg, a.1 * rg),
                "{strategy:?} MixStart"
            );
            reference.mix_frame(a.0, a.1, b.0, b.1, 0.0);
            for frame in 0..32000 {
                mixer.mix_frame(a.0, a.1, b.0, b.1, frame as f64 / 32000.0);
                reference.mix_frame(a.0, a.1, b.0, b.1, frame as f64 / 32000.0);
            }
            if strategy != TransitionStrategy::Gapless {
                let near_end = mixer.mix_frame(a.0, a.1, b.0, b.1, 1.0 - 1e-8);
                assert_eq!(near_end, reference.mix_frame(a.0, a.1, b.0, b.1, 1.0 - 1e-8));
                if !matches!(strategy, TransitionStrategy::SmartReverbFade | TransitionStrategy::SmartEchoFade) {
                    assert!((near_end.0 - b.0 * rg).abs() < 1e-5, "{strategy:?}");
                    assert!((near_end.1 - b.1 * rg).abs() < 1e-5, "{strategy:?}");
                }
            }
            let wet = reference.take_post_tail().map(|mut tail| tail.next_frame()).unwrap_or((0.0, 0.0));
            assert_eq!(
                mixer.mix_frame(a.0, a.1, b.0, b.1, 1.0),
                (b.0 * rg + wet.0, b.1 * rg + wet.1),
                "{strategy:?} MixEnd"
            );
        }
    }

    #[test]
    fn mixer_early_fades_preserve_deck_a_crossover_tones_without_comb_notches() {
        for strategy in [
            TransitionStrategy::BeatmatchBassSwap,
            TransitionStrategy::SmoothEnergyFade,
        ] {
            for frequency in [250.0, 3500.0] {
                let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 1.0, 1.0);
                let mut input_energy = 0.0;
                let mut output_energy = [0.0; 2];
                for frame in 0..24000 {
                    let x = tone(frame, frequency);
                    let output = mixer.mix_frame(x, -x, 0.0, 0.0, 0.025);
                    if frame >= 12000 {
                        input_energy += (x as f64).powi(2);
                        output_energy[0] += (output.0 as f64).powi(2);
                        output_energy[1] += (output.1 as f64).powi(2);
                    }
                }
                for energy in output_energy {
                    let gain_db = 10.0 * (energy / input_energy).log10();
                    assert!(
                        gain_db > -1.0,
                        "{strategy:?}, frequency={frequency}, gain_db={gain_db}"
                    );
                }
            }
        }
    }

    fn bass_rms(progress: f64, a_on: bool, b_on: bool) -> f64 {
        let mut mixer = AutoMixTransitionMixer::new(
            SAMPLE_RATE,
            plan(TransitionStrategy::BeatmatchBassSwap),
            1.0,
            1.0,
        );
        let mut energy = 0.0;
        for frame in 0..24000 {
            let x = tone(frame, 80.0);
            let a = if a_on { x } else { 0.0 };
            let b = if b_on { x } else { 0.0 };
            let output = mixer.mix_frame(a, a, b, b, progress);
            if frame >= 12000 {
                energy += (output.0 as f64).powi(2);
            }
        }
        (energy / 12000.0).sqrt()
    }

    #[test]
    fn mixer_bass_swap_controls_coherent_peak_and_stays_finite_on_nan_inputs() {
        let a_before = bass_rms(0.3, true, false);
        let b_before = bass_rms(0.3, false, true);
        let a_after = bass_rms(0.7, true, false);
        let b_after = bass_rms(0.7, false, true);
        assert!(b_before < a_before * 0.05, "B bass entered early");
        assert!(a_after < b_after * 0.05, "A bass remained after swap");
        let mid = bass_rms(0.5, true, true);
        let pure_rms = 0.3 / 2.0_f64.sqrt();
        let coherent_db = 20.0 * (mid / pure_rms).log10();
        assert!(
            (0.0..=2.0).contains(&coherent_db),
            "uncontrolled coherent midpoint bass: {coherent_db} dB"
        );
        eprintln!("BeatmatchBassSwap midpoint coherent 80 Hz: {coherent_db:.3} dB");
        let mut worst_peak_db = f64::NEG_INFINITY;
        for frequency in [40.0, 80.0, 160.0] {
            let mut mixer = AutoMixTransitionMixer::new(
                SAMPLE_RATE, plan(TransitionStrategy::BeatmatchBassSwap), 1.0, 1.0,
            );
            let mut peak = 0.0_f32;
            let frames = SAMPLE_RATE as usize * 2;
            for frame in 0..=frames {
                let x = tone(frame, frequency);
                let progress = frame as f64 / frames as f64;
                let output = mixer.mix_frame(x, x, x, x, progress).0;
                peak = peak.max(output.abs());
            }
            let peak_db = 20.0 * (peak as f64 / 0.3).log10();
            worst_peak_db = worst_peak_db.max(peak_db);
            assert!(peak_db <= 2.5, "coherent {frequency} Hz peak={peak_db} dB");
        }
        eprintln!("BeatmatchBassSwap worst moving coherent 40/80/160 Hz peak: {worst_peak_db:.3} dB");
        for strategy in STRATEGIES {
            let mut mixer =
                AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), f32::NAN, f32::INFINITY);
            for p in [
                f64::NAN,
                f64::NEG_INFINITY,
                0.0,
                0.3,
                0.5,
                0.9,
                1.0,
                f64::INFINITY,
            ] {
                assert_eq!(
                    mixer.mix_frame(f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, p),
                    (0.0, 0.0)
                );
            }
        }
    }

    #[test]
    fn mixer_bass_swap_preserves_uncorrelated_low_frequency_power() {
        let bass = uncorrelated_pink_band(20.0, 250.0);
        let bass_db = uncorrelated_band_gain_db(
            TransitionStrategy::BeatmatchBassSwap, 0.5, &bass, 20.0, 250.0,
        );
        let pure_energy = 0.3_f64.powi(2) * 0.5;
        let a_rms = bass_rms(0.5, true, false);
        let b_rms = bass_rms(0.5, false, true);
        let bass_80_db = 10.0 * ((a_rms.powi(2) + b_rms.powi(2)) / pure_energy).log10();
        assert!(bass_db >= -1.8, "uncorrelated 20-250 Hz={bass_db} dB");
        assert!(bass_80_db >= -1.5, "uncorrelated 80 Hz={bass_80_db} dB");
        eprintln!("BeatmatchBassSwap midpoint uncorrelated 20-250 Hz: {bass_db:.3} dB; 80 Hz: {bass_80_db:.3} dB");
    }

    #[test]
    fn mixer_interleaved_matches_scalar_render_and_reset_with_short_inputs() {
        let a: Vec<f32> = (0..14000)
            .flat_map(|i| [tone(i, 80.0), tone(i, 1100.0)])
            .collect();
        let b: Vec<f32> = (0..13000)
            .flat_map(|i| [tone(i, 8000.0), -tone(i, 160.0)])
            .collect();
        for strategy in STRATEGIES {
            let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 0.7, 1.3);
            let mut reference = AutoMixTransitionMixer::new(SAMPLE_RATE, plan(strategy), 0.7, 1.3);
            let mut output = vec![f32::NAN; 32001];
            mixer.mix_interleaved(&a, &b, &mut output, -0.1, 1.0 / 12000.0);
            for (i, frame) in output.chunks_exact(2).enumerate() {
                let expected = reference.mix_frame(
                    a.get(i * 2).copied().unwrap_or(0.0),
                    a.get(i * 2 + 1).copied().unwrap_or(0.0),
                    b.get(i * 2).copied().unwrap_or(0.0),
                    b.get(i * 2 + 1).copied().unwrap_or(0.0),
                    -0.1 + i as f64 / 12000.0,
                );
                assert!(
                    (frame[0] - expected.0).abs() < 1e-6 && (frame[1] - expected.1).abs() < 1e-6,
                    "{strategy:?} frame={i}"
                );
            }
            assert_eq!(output.last(), Some(&0.0));
            mixer.reset();
            let mut repeated = vec![0.0; output.len()];
            mixer.mix_interleaved(&a, &b, &mut repeated, -0.1, 1.0 / 12000.0);
            assert_eq!(
                output, repeated,
                "reset must restore all DSP state: {strategy:?}"
            );
        }
    }

    #[test]
    fn processors_clamp_low_sample_rates_bad_parameters_and_replay_gain() {
        for sr in [0, 1000, 8000, 192000] {
            let mut isolator = ThreeBandIsolator::new(sr);
            let mut filter = SweepFilter::new(sr, SweepFilterMode::LowPass, f32::NAN);
            let mut echo = DampedStereoEcho::new(sr, f64::NAN);
            let mut reverb = HadamardFdnReverb::new(sr);
            filter.set_cutoff(f32::MAX);
            filter.set_cutoff(f32::NAN);
            for _ in 0..1024 {
                let iso = isolator.process_frame(0.1, -0.2, f32::NAN, -10.0, 100.0);
                let filtered = filter.process_frame(0.1, -0.2);
                let wet = echo.process_frame(0.1, -0.2, f32::NAN, f32::INFINITY);
                let tail = reverb.process_frame(f32::NAN, f32::INFINITY, 1.0, 1.0);
                assert!([iso.0, iso.1, filtered.0, filtered.1, wet.0, wet.1, tail.0, tail.1]
                    .iter()
                    .all(|x| x.is_finite()));
            }
        }
        let mut invalid_plan = plan(TransitionStrategy::BeatmatchBassSwap);
        invalid_plan.bass_swap_width = f64::NAN;
        invalid_plan.bass_swap_center = f64::INFINITY;
        let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, invalid_plan, -2.0, 100.0);
        assert_eq!(mixer.mix_frame(0.2, -0.3, 0.1, -0.2, 0.0), (0.0, 0.0));
        assert_eq!(mixer.mix_frame(0.2, -0.3, 0.1, -0.2, 1.0), (1.6, -3.2));
        assert!(mixer
            .mix_frame(f32::MAX, -f32::MAX, f32::MAX, -f32::MAX, 0.5)
            .0
            .is_finite());
    }
}
