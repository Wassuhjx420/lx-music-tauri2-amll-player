use serde::{Deserialize, Serialize};

/// Camelot Wheel musical key representation (`1A`..`12B`).
/// `number` is in `1..=12`; `is_major == true` is `B`, `false` is `A`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CamelotKey {
    pub number: u8,
    pub is_major: bool,
}

impl CamelotKey {
    pub fn new(number: u8, is_major: bool) -> Option<Self> {
        if (1..=12).contains(&number) {
            Some(Self { number, is_major })
        } else {
            None
        }
    }

    /// Camelot wheel distance in `0..=6` (including mode switch penalty when comparing A vs B).
    pub fn wheel_distance(self, other: Self) -> u8 {
        let diff = ((self.number as i16 - other.number as i16).rem_euclid(12)) as u8;
        let step = diff.min(12 - diff);
        if self.is_major == other.is_major {
            step
        } else if step == 0 {
            1 // Relative major/minor (e.g., 8A <-> 8B)
        } else {
            (step + 1).min(6)
        }
    }

    /// Harmonic compatibility score in `[0.0, 1.0]` based on Camelot wheel distance.
    pub fn compatibility_score(self, other: Self) -> f32 {
        let diff = ((self.number as i16 - other.number as i16).rem_euclid(12)) as u8;
        let wheel_dist = diff.min(12 - diff);
        if self.is_major == other.is_major {
            match wheel_dist {
                0 => 1.0,
                1 => 0.9,
                2 => 0.6,
                _ => 0.2,
            }
        } else {
            match wheel_dist {
                0 => 0.85,
                1 => 0.55,
                _ => 0.15,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SegmentKind {
    Outro,
    Intro,
}

impl SegmentKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Outro => "outro",
            Self::Intro => "intro",
        }
    }
}

/// Classification of how an outgoing track's outro ends acoustically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MixEndingKind {
    #[default]
    Unknown,
    /// Abrupt full-energy ending (no sustained decay).
    Hard,
    /// Moderate natural decay (`>= 1.5s`, slope `<= 20 dB/s`) with low trailing onsets.
    RingOut,
    /// Long gentle fade-out (`>= 5.0s`, slope `<= 8 dB/s`).
    FadeOut,
}

/// Extracted musical & structural features for a track's outro (last <= 32s) or intro (first <= 32s).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentAnalysis {
    pub kind: SegmentKind,
    pub sample_rate: u32,
    /// Start timestamp (seconds) of the analyzed window inside the full track.
    pub window_offset_sec: f64,
    /// Actual decoded duration (seconds) of the analyzed window.
    pub window_duration_sec: f64,
    /// Full track duration (seconds), if known (`>= window_offset_sec + window_duration_sec`).
    pub track_duration_sec: f64,
    /// Median RMS level in dBFS across active frames of this window.
    pub median_rms_db: f32,
    /// ITU-R BS.1770 K-weighted gated loudness (LUFS) across this window (`-70.0` if silent).
    #[serde(default = "default_silent_lufs")]
    pub integrated_lufs: f32,
    /// Gated active RMS level in dBFS across active frames (`-70.0` if silent).
    #[serde(default = "default_silent_lufs")]
    pub active_rms_db: f32,
    /// Peak linear sample magnitude observed in this window.
    #[serde(default)]
    pub peak_linear: f32,
    /// Acoustic ending classification (meaningful for `Outro`; `Unknown` for `Intro`).
    #[serde(default)]
    pub ending_kind: MixEndingKind,
    /// Absolute track time (seconds):
    /// - For `Outro`: last audible timestamp above silence floor (`-42 dBFS`).
    /// - For `Intro`: first audible timestamp above silence floor (`-40 dBFS`).
    pub effective_boundary_sec: f64,
    /// Absolute track time (seconds):
    /// - For `Outro`: earliest point where energy sustainably drops >= 6 dB below `median_rms_db`.
    /// - For `Intro`: earliest point where energy rises within 6 dB of `median_rms_db`.
    pub energy_transition_sec: f64,
    /// Absolute track time (seconds):
    /// - For `Outro`: timestamp where vocal/mid-band harmonic activity winds down.
    /// - For `Intro`: timestamp where vocal/mid-band harmonic activity starts.
    pub vocal_boundary_sec: f64,
    /// Detected active vocal intervals `(start_sec, end_sec)` in absolute track seconds.
    #[serde(default)]
    pub vocal_spans: Vec<(f64, f64)>,
    /// Longest local steady beat span `(start_sec, end_sec)` where beat residuals stay <= 25ms.
    #[serde(default)]
    pub tempo_steady_span: Option<(f64, f64)>,
    /// Relative energy in dB near the track boundary minus `median_rms_db`.
    pub boundary_energy_rel_db: f32,
    /// Estimated tempo in BPM (`0.0` if no reliable beat detected).
    pub bpm: f32,
    /// Confidence in `[0.0, 1.0]` for `bpm` and `beats_sec`.
    pub bpm_confidence: f32,
    /// Detected beat timestamps (absolute track seconds, sorted ascending).
    pub beats_sec: Vec<f64>,
    /// Index modulo 4 within `beats_sec` corresponding to the strongest bar downbeat (`0..4`).
    pub downbeat_phase: usize,
    /// L2-normalized 12-semitone pitch-class profile (`C, C#, D, ..., B`).
    pub chroma: [f32; 12],
    /// Estimated Camelot key if harmonic profile correlation is strong enough.
    pub camelot_key: Option<CamelotKey>,
    /// 10 Hz (100 ms/step) normalized RMS energy envelope in `[0.0, 1.0]`.
    pub energy_curve_10hz: Vec<f32>,
    /// 10 Hz (100 ms/step) absolute multi-channel RMS energy envelope in dBFS (`[-90.0, 0.0]`).
    #[serde(default)]
    pub energy_curve_db_10hz: Vec<f32>,
}

fn default_silent_lufs() -> f32 {
    -70.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum AutoMixStyle {
    #[default]
    Auto,
    Dj,
    Smooth,
}

impl AutoMixStyle {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "dj" => Self::Dj,
            "smooth" => Self::Smooth,
            _ => Self::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Dj => "dj",
            Self::Smooth => "smooth",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoMixConfig {
    pub enabled: bool,
    pub style: AutoMixStyle,
    pub skip_same_album: bool,
}

impl Default for AutoMixConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            style: AutoMixStyle::Auto,
            skip_same_album: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreloadTrackMeta {
    #[serde(default)]
    pub same_album: bool,
    #[serde(default)]
    pub duration_hint_ms: Option<u64>,
    /// Optional lyric-derived active vocal intervals `(start_sec, end_sec)` in Track A's tail.
    #[serde(default)]
    pub a_vocal_spans: Vec<(f64, f64)>,
    /// Optional lyric-derived active vocal intervals `(start_sec, end_sec)` in Track B's head.
    #[serde(default)]
    pub b_vocal_spans: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionStrategy {
    Gapless,
    BeatmatchBassSwap,
    BeatmatchFilterSweep,
    SmartReverbFade,
    SmartEchoFade,
    SmoothEnergyFade,
}

impl TransitionStrategy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gapless => "gapless",
            Self::BeatmatchBassSwap => "beatmatchBassSwap",
            Self::BeatmatchFilterSweep => "beatmatchFilterSweep",
            Self::SmartReverbFade => "smartReverbFade",
            Self::SmartEchoFade => "smartEchoFade",
            Self::SmoothEnergyFade => "smoothEnergyFade",
        }
    }

    pub fn is_beatmatched(self) -> bool {
        matches!(self, Self::BeatmatchBassSwap | Self::BeatmatchFilterSweep)
    }
}

#[inline]
fn smoothstep01(p: f64) -> f64 {
    let t = p.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoMixPlan {
    pub strategy: TransitionStrategy,
    /// Overlap duration in seconds (`0.0` for `Gapless`).
    pub mix_duration_sec: f64,
    /// Absolute Track A timestamp where Deck B enters and mixing starts.
    pub a_mix_start_sec: f64,
    /// Absolute Track A timestamp where Deck A finishes fading out.
    pub a_mix_end_sec: f64,
    /// Absolute Track B timestamp where Deck B starts playing at `p = 0.0` (skips leading silence).
    pub b_start_sec: f64,
    /// Normalized progress `p` in `(0.0, 1.0)` where UI/lyrics/epoch hand off from A to B (typically ~0.5).
    pub handoff_ratio: f64,
    pub a_bpm: Option<f32>,
    pub b_bpm: Option<f32>,
    /// Deck B tempo ratio at `p = 0.0` (synchronized to A's pulse).
    pub b_start_tempo_ratio: f64,
    /// Deck A tempo ratio at `p = 1.0` (log-rate smoothstep from `1.0` to `a_end_tempo_ratio`).
    pub a_end_tempo_ratio: f64,
    /// Deck B tempo ratio at `p = 1.0` (`b_start_tempo_ratio * a_end_tempo_ratio`, keeping B/A ratio constant).
    #[serde(default = "default_unity_f64")]
    pub b_end_tempo_ratio: f64,
    /// Seconds after `MixEnd` for Deck B to glide smoothly from `b_end_tempo_ratio` back to `1.0` (`0.0` if already unity).
    #[serde(default)]
    pub b_post_glide_sec: f64,
    /// Loudness-matching gain adjustment for Track B in dB (`-6.0..=6.0`, `0.0` if matched/unavailable).
    #[serde(default)]
    pub b_level_match_db: f32,
    /// Uncompensated loudness difference and peak, retained for live RG edits.
    #[serde(default)]
    pub level_match_source_db: Option<f64>,
    #[serde(default)]
    pub level_match_b_peak: Option<f32>,
    /// Smooth release duration (seconds) after `MixEnd` for `b_level_match_db` to return to `0.0 dB` (`2.0..=9.5s`).
    #[serde(default = "default_level_release_sec")]
    pub b_level_release_sec: f64,
    /// Stereo echo delay time (seconds) for `SmartEchoFade`.
    pub echo_delay_sec: f64,
    /// Center progress `p` for low-band Bass Swap (`0.35..=0.65`).
    pub bass_swap_center: f64,
    /// Width in normalized progress `p` for Bass Swap ramp (`0.04..=0.25`).
    pub bass_swap_width: f64,
}

fn default_unity_f64() -> f64 {
    1.0
}

fn default_level_release_sec() -> f64 {
    4.0
}

impl AutoMixPlan {
    pub fn gapless(track_a_duration_sec: f64) -> Self {
        let end = track_a_duration_sec.max(0.0);
        Self {
            strategy: TransitionStrategy::Gapless,
            mix_duration_sec: 0.0,
            a_mix_start_sec: end,
            a_mix_end_sec: end,
            b_start_sec: 0.0,
            handoff_ratio: 1.0,
            a_bpm: None,
            b_bpm: None,
            b_start_tempo_ratio: 1.0,
            a_end_tempo_ratio: 1.0,
            b_end_tempo_ratio: 1.0,
            b_post_glide_sec: 0.0,
            b_level_match_db: 0.0,
            level_match_source_db: None,
            level_match_b_peak: None,
            b_level_release_sec: 4.0,
            echo_delay_sec: 0.32,
            bass_swap_center: 0.5,
            bass_swap_width: 0.1,
        }
    }

    /// Deck A instantaneous tempo ratio at normalized mix progress `p` in `[0.0, 1.0]`.
    /// Uses log-rate smoothstep so `deck_b_tempo_at(p) / deck_a_tempo_at(p)` stays constant.
    #[inline]
    pub fn deck_a_tempo_at(&self, p: f64) -> f64 {
        let end = self.a_end_tempo_ratio;
        if !end.is_finite() || end <= 0.0 || (end - 1.0).abs() < 1e-9 {
            return 1.0;
        }
        (end.ln() * smoothstep01(p)).exp()
    }

    /// Deck B instantaneous tempo ratio at normalized mix progress `p` in `[0.0, 1.0]`.
    /// Uses log-rate smoothstep synchronized with Deck A so beat phase never drifts mid-glide.
    #[inline]
    pub fn deck_b_tempo_at(&self, p: f64) -> f64 {
        let start = self.b_start_tempo_ratio;
        let end = self.b_end_tempo_ratio;
        if !start.is_finite() || start <= 0.0 {
            return 1.0;
        }
        let target_end = if end.is_finite() && end > 0.0 { end } else { 1.0 };
        let ln_start = start.ln();
        let ln_end = target_end.ln();
        (ln_start + (ln_end - ln_start) * smoothstep01(p)).exp()
    }

    /// Deck B instantaneous tempo ratio `post_sec` seconds after `MixEnd`, smoothly gliding
    /// from `b_end_tempo_ratio` back to `1.0` over `b_post_glide_sec`.
    #[inline]
    pub fn deck_b_post_glide_at(&self, post_sec: f64) -> f64 {
        let end = self.b_end_tempo_ratio;
        if !end.is_finite() || end <= 0.0 || (end - 1.0).abs() < 1e-6 || self.b_post_glide_sec <= 1e-6 {
            return 1.0;
        }
        let t = smoothstep01(post_sec / self.b_post_glide_sec);
        (end.ln() * (1.0 - t)).exp()
    }

    /// Linear loudness-match multiplier for Track B during overlap (`10^(b_level_match_db / 20)`).
    #[inline]
    pub fn b_level_match_linear(&self) -> f32 {
        if !self.b_level_match_db.is_finite() || self.b_level_match_db.abs() < 0.01 {
            return 1.0;
        }
        10.0_f32.powf(self.b_level_match_db.clamp(-6.0, 6.0) / 20.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoMixPhase {
    Idle,
    Analyzing,
    Ready,
    Mixing,
}
