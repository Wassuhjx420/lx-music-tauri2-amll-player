//! Pure, deterministic transition planning. No decoding, clocks, or playback state.

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use crate::audio::automix_types::{
    AutoMixConfig, AutoMixPlan, AutoMixStyle, CamelotKey, MixEndingKind, SegmentAnalysis,
    SegmentKind, TransitionStrategy,
};

pub const MIN_TRACK_DURATION_SEC: f64 = 45.0;
pub const MAX_BEATMATCH_STRETCH: f64 = 0.065;
pub const MAX_BEATMATCH_STRETCH_DJ: f64 = 0.085;
pub const MAX_INTRO_SKIP_SEC: f64 = 16.0;
pub const MAX_INTRO_SKIP_SEC_DJ: f64 = 32.0;
pub const MAX_OUTRO_ENTRY_WINDOW_SEC: f64 = 24.0;
pub const MAX_OUTRO_ENTRY_WINDOW_SEC_DJ: f64 = 42.0;
pub const MAX_MIX_DURATION_SEC: f64 = 24.0;
pub const MIN_BPM_CONFIDENCE: f32 = 0.45;
const MIN_AUTOMIX_SCORE: f64 = -2.6;
const MAX_UNRESOLVED_VOCAL_OVERLAP_SEC: f64 = 2.8;

#[derive(Debug, Clone, Copy)]
struct StyleProfile {
    max_outro_entry_sec: f64,
    max_intro_skip_sec: f64,
    max_mix_duration_sec: f64,
    max_stretch: f64,
    stretch_penalty: f64,
    allow_early_outro_exit: bool,
    allow_deep_intro_skip: bool,
    intro_skip_penalty: f64,
    tail_preservation_penalty: f64,
    phrase_beats: &'static [u8],
}

fn style_profile(style: AutoMixStyle) -> StyleProfile {
    match style {
        AutoMixStyle::Smooth => StyleProfile {
            max_outro_entry_sec: 16.0,
            max_intro_skip_sec: 8.0,
            max_mix_duration_sec: 12.0,
            max_stretch: 0.0,
            stretch_penalty: 0.5,
            allow_early_outro_exit: false,
            allow_deep_intro_skip: false,
            intro_skip_penalty: 0.08,
            tail_preservation_penalty: 0.12,
            phrase_beats: &[],
        },
        AutoMixStyle::Auto => StyleProfile {
            max_outro_entry_sec: MAX_OUTRO_ENTRY_WINDOW_SEC,
            max_intro_skip_sec: MAX_INTRO_SKIP_SEC,
            max_mix_duration_sec: 18.0,
            max_stretch: MAX_BEATMATCH_STRETCH,
            stretch_penalty: 0.22,
            allow_early_outro_exit: true,
            allow_deep_intro_skip: true,
            intro_skip_penalty: 0.04,
            tail_preservation_penalty: 0.075,
            phrase_beats: &[8, 12, 16, 24],
        },
        AutoMixStyle::Dj => StyleProfile {
            max_outro_entry_sec: MAX_OUTRO_ENTRY_WINDOW_SEC_DJ,
            max_intro_skip_sec: MAX_INTRO_SKIP_SEC_DJ,
            max_mix_duration_sec: MAX_MIX_DURATION_SEC,
            max_stretch: MAX_BEATMATCH_STRETCH_DJ,
            stretch_penalty: 0.15,
            allow_early_outro_exit: true,
            allow_deep_intro_skip: true,
            intro_skip_penalty: 0.02,
            tail_preservation_penalty: 0.035,
            phrase_beats: &[8, 12, 16, 24, 32],
        },
    }
}

/// Playback and pitch factors must be explicitly set to unity to enable mixing.
/// The derived default is conservative: zero factors fail the eligibility gate.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlanContext {
    pub same_album: bool,
    pub user_playback_rate: f32,
    pub user_pitch_factor: f32,
    pub a_replay_gain_db: f32,
    pub b_replay_gain_db: f32,
}

/// Match B to A's pulse, considering half- and double-time interpretations of A.
/// The reciprocal endpoint is the full desired shift, before overlap slope limiting.
pub fn best_tempo_match_ratio(bpm_a: f32, bpm_b: f32) -> Option<(f64, f64)> {
    best_tempo_match_ratio_with_limit(bpm_a, bpm_b, MAX_BEATMATCH_STRETCH)
}

pub fn best_tempo_match_ratio_for_style(
    bpm_a: f32,
    bpm_b: f32,
    style: AutoMixStyle,
) -> Option<(f64, f64)> {
    match style {
        AutoMixStyle::Smooth => None,
        AutoMixStyle::Auto => best_tempo_match_ratio(bpm_a, bpm_b),
        AutoMixStyle::Dj => {
            best_tempo_match_ratio_with_limit(bpm_a, bpm_b, MAX_BEATMATCH_STRETCH_DJ)
        }
    }
}

fn best_tempo_match_ratio_with_limit(
    bpm_a: f32,
    bpm_b: f32,
    max_stretch: f64,
) -> Option<(f64, f64)> {
    if !bpm_a.is_finite() || !bpm_b.is_finite() || bpm_a <= 0.0 || bpm_b <= 0.0 {
        return None;
    }

    // Promote before scaling so even extreme finite f32 input cannot overflow.
    let a = f64::from(bpm_a);
    let b = f64::from(bpm_b);
    let mut best = a / b;
    for candidate in [(a * 2.0) / b, (a * 0.5) / b] {
        if (candidate - 1.0).abs() < (best - 1.0).abs() {
            best = candidate;
        }
    }
    if (best - 1.0).abs() <= max_stretch {
        Some((best, 1.0 / best))
    } else {
        None
    }
}

pub fn harmonic_compatibility(a: &SegmentAnalysis, b: &SegmentAnalysis) -> f32 {
    if let (Some(ka), Some(kb)) = (a.camelot_key, b.camelot_key) {
        return CamelotKey::compatibility_score(ka, kb);
    }

    let mut dot = 0.0_f64;
    let mut norm_a = 0.0_f64;
    let mut norm_b = 0.0_f64;
    for (&ca, &cb) in a.chroma.iter().zip(b.chroma.iter()) {
        if !ca.is_finite() || !cb.is_finite() {
            return 0.5;
        }
        let ca = f64::from(ca);
        let cb = f64::from(cb);
        dot += ca * cb;
        norm_a += ca * ca;
        norm_b += cb * cb;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        0.5
    } else {
        (dot / (norm_a.sqrt() * norm_b.sqrt())).clamp(0.0, 1.0) as f32
    }
}

pub fn plan_automix(
    outro_a: Option<&SegmentAnalysis>,
    intro_b: Option<&SegmentAnalysis>,
    track_a_duration_sec: f64,
    track_b_duration_sec: f64,
    config: AutoMixConfig,
    ctx: PlanContext,
) -> AutoMixPlan {
    plan_automix_with_vocals(
        outro_a,
        intro_b,
        track_a_duration_sec,
        track_b_duration_sec,
        config,
        ctx,
        &[],
        &[],
    )
}

/// Lyric spans use absolute track seconds. Non-empty lyrics supersede the audio
/// vocal proxy independently for each deck; the legacy entry point stays compatible.
pub fn plan_automix_with_vocals(
    outro_a: Option<&SegmentAnalysis>,
    intro_b: Option<&SegmentAnalysis>,
    track_a_duration_sec: f64,
    track_b_duration_sec: f64,
    config: AutoMixConfig,
    ctx: PlanContext,
    a_lyric_spans: &[(f64, f64)],
    b_lyric_spans: &[(f64, f64)],
) -> AutoMixPlan {
    plan_automix_from_earliest_start(
        outro_a,
        intro_b,
        track_a_duration_sec,
        track_b_duration_sec,
        config,
        ctx,
        a_lyric_spans,
        b_lyric_spans,
        0.0,
    )
}

/// Re-plan an AutoMix transition after late analysis or lyrics arrive.
/// `min_a_mix_start_sec` is an absolute Track A timestamp and is a hard lower
/// bound for every non-gapless candidate.
#[allow(clippy::too_many_arguments)]
pub fn plan_automix_from_earliest_start(
    a: Option<&SegmentAnalysis>,
    b: Option<&SegmentAnalysis>,
    duration_a: f64,
    duration_b: f64,
    config: AutoMixConfig,
    context: PlanContext,
    a_lyric_spans: &[(f64, f64)],
    b_lyric_spans: &[(f64, f64)],
    min_a_mix_start_sec: f64,
) -> AutoMixPlan {
    // AutoMixPlan::gapless preserves +infinity, so sanitize unknown durations here.
    let gapless = || {
        AutoMixPlan::gapless(if duration_a.is_finite() {
            duration_a
        } else {
            0.0
        })
    };
    if !config.enabled
        || (config.skip_same_album && context.same_album)
        || !duration_a.is_finite()
        || !duration_b.is_finite()
        || duration_a < MIN_TRACK_DURATION_SEC
        || duration_b < MIN_TRACK_DURATION_SEC
        || !context.user_playback_rate.is_finite()
        || !context.user_pitch_factor.is_finite()
        || (context.user_playback_rate - 1.0).abs() > 0.01
        || (context.user_pitch_factor - 1.0).abs() > 0.01
    {
        return gapless();
    }
    let (Some(a), Some(b)) = (a, b) else {
        return gapless();
    };
    if !has_finite_cues(a, SegmentKind::Outro) || !has_finite_cues(b, SegmentKind::Intro) {
        return gapless();
    }

    let profile = style_profile(config.style);
    let min_a_mix_start_sec = if min_a_mix_start_sec.is_finite() {
        min_a_mix_start_sec.max(0.0)
    } else {
        0.0
    };
    let mut search = MixSearch {
        a,
        b,
        duration_a,
        duration_b,
        a_eff_end: a.effective_boundary_sec.clamp(duration_a * 0.5, duration_a),
        b_intro_floor: b
            .effective_boundary_sec
            .clamp(0.0, profile.max_intro_skip_sec.min(duration_b * 0.2)),
        style: config.style,
        profile,
        a_lyric_spans,
        b_lyric_spans,
        level_match: plan_level_match(a, b, context.a_replay_gain_db, context.b_replay_gain_db),
        replay_gain_a_db: context.a_replay_gain_db,
        replay_gain_b_db: context.b_replay_gain_db,
        min_a_mix_start_sec,
        best: None,
    };
    if config.style != AutoMixStyle::Smooth
        && a.bpm_confidence.is_finite()
        && b.bpm_confidence.is_finite()
        && a.bpm_confidence >= MIN_BPM_CONFIDENCE
        && b.bpm_confidence >= MIN_BPM_CONFIDENCE
        && has_usable_beat_grid(a, duration_a)
        && has_usable_beat_grid(b, duration_b)
        && permits_beatmatching(a, duration_a)
        && permits_beatmatching(b, duration_b)
    {
        if let Some((b_start_ratio, _)) =
            best_tempo_match_ratio_for_style(a.bpm, b.bpm, config.style)
        {
            search.beatmatch_candidates(b_start_ratio);
        }
    }
    // Fades compete with beatmatches, rather than only rescuing a failed snap.
    search.fade_candidates();
    let Some((score, plan)) = search.best else {
        return gapless();
    };
    let vocal_overlap = compute_vocal_overlap_sec(a, b, &plan, a_lyric_spans, b_lyric_spans);
    if score < MIN_AUTOMIX_SCORE || vocal_overlap >= MAX_UNRESOLVED_VOCAL_OVERLAP_SEC {
        gapless()
    } else {
        plan
    }
}

fn has_finite_cues(analysis: &SegmentAnalysis, kind: SegmentKind) -> bool {
    analysis.kind == kind
        && [
            analysis.effective_boundary_sec,
            analysis.energy_transition_sec,
            analysis.vocal_boundary_sec,
        ]
        .iter()
        .all(|value| value.is_finite())
}

fn has_usable_beat_grid(analysis: &SegmentAnalysis, duration: f64) -> bool {
    analysis.beats_sec.len() >= 4
        && analysis.downbeat_phase < 4
        && analysis
            .beats_sec
            .iter()
            .all(|beat| beat.is_finite() && (0.0..=duration).contains(beat))
        && analysis.beats_sec.windows(2).all(|pair| pair[0] < pair[1])
}

fn downbeats(analysis: &SegmentAnalysis) -> impl Iterator<Item = f64> + '_ {
    analysis
        .beats_sec
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 4 == analysis.downbeat_phase)
        .map(|(_, &beat)| beat)
}

fn permits_beatmatching(analysis: &SegmentAnalysis, duration: f64) -> bool {
    match analysis.tempo_steady_span {
        Some((start, end)) => {
            start.is_finite() && end.is_finite() && start >= 0.0 && start < end && end <= duration
        }
        // A long detected grid without any steady run is evidence of tempo drift,
        // not a reason to trust the global BPM. Apply the same guard to Deck B.
        None => analysis.beats_sec.len() < 12,
    }
}

fn steady_span_covers(analysis: &SegmentAnalysis, start: f64, end: f64) -> bool {
    analysis
        .tempo_steady_span
        .is_none_or(|(s, e)| start >= s - 0.5 && end <= e + 0.5)
}

/// Keep structural targets and sample the remaining window, without ever
/// clamping a snapped cue off its downbeat.
fn cue_candidates(
    analysis: &SegmentAnalysis,
    floor: f64,
    ceiling: f64,
    limit: usize,
    targets: &[f64],
) -> Vec<f64> {
    let legal: Vec<_> = downbeats(analysis)
        .filter(|&beat| {
            beat >= floor && beat <= ceiling && steady_span_covers(analysis, beat, beat)
        })
        .collect();
    if legal.len() <= limit {
        return legal;
    }
    let mut result = Vec::with_capacity(limit);
    for &target in targets {
        if let Some(&cue) = legal
            .iter()
            .min_by(|&&x, &&y| (x - target).abs().total_cmp(&(y - target).abs()))
        {
            if !result.contains(&cue) {
                result.push(cue);
                if result.len() == limit {
                    break;
                }
            }
        }
    }
    for i in 0..limit {
        let cue = legal[i * (legal.len() - 1) / (limit - 1)];
        if result.len() < limit && !result.contains(&cue) {
            result.push(cue);
        }
    }
    result.sort_by(f64::total_cmp);
    result
}

/// Clip and union intervals before intersecting decks, so duplicate/overlapping
/// lyric lines (including backing vocals) cannot count the same second twice.
fn mapped_vocal_intervals(
    spans: &[(f64, f64)],
    cue: f64,
    tempo_ratio: f64,
    mix_duration_sec: f64,
) -> Vec<(f64, f64)> {
    let mut intervals: Vec<_> = spans
        .iter()
        .filter_map(|&(start, end)| {
            if !start.is_finite() || !end.is_finite() || end <= start {
                return None;
            }
            let start = ((start - cue) / tempo_ratio).clamp(0.0, mix_duration_sec);
            let end = ((end - cue) / tempo_ratio).clamp(0.0, mix_duration_sec);
            (end > start).then_some((start, end))
        })
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(intervals.len());
    for (start, end) in intervals {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    merged
}

fn compute_vocal_overlap_sec(
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    plan: &AutoMixPlan,
    a_lyric_spans: &[(f64, f64)],
    b_lyric_spans: &[(f64, f64)],
) -> f64 {
    let a_spans = if a_lyric_spans.is_empty() {
        &a.vocal_spans
    } else {
        a_lyric_spans
    };
    let b_spans = if b_lyric_spans.is_empty() {
        &b.vocal_spans
    } else {
        b_lyric_spans
    };
    let a_intervals =
        mapped_vocal_intervals(a_spans, plan.a_mix_start_sec, 1.0, plan.mix_duration_sec);
    let b_intervals = mapped_vocal_intervals(
        b_spans,
        plan.b_start_sec,
        (plan.b_start_tempo_ratio + plan.b_end_tempo_ratio) * 0.5,
        plan.mix_duration_sec,
    );
    let (mut i, mut j, mut overlap) = (0, 0, 0.0);
    while i < a_intervals.len() && j < b_intervals.len() {
        let (a_start, a_end) = a_intervals[i];
        let (b_start, b_end) = b_intervals[j];
        overlap += (a_end.min(b_end) - a_start.max(b_start)).max(0.0);
        if a_end <= b_end {
            i += 1;
        } else {
            j += 1;
        }
    }
    overlap
}

fn raw_loudness_difference(a: &SegmentAnalysis, b: &SegmentAnalysis) -> Option<f64> {
    if ![
        a.integrated_lufs,
        b.integrated_lufs,
        a.active_rms_db,
        b.active_rms_db,
    ]
    .iter()
    .all(|value| value.is_finite())
        || a.integrated_lufs <= -60.0
        || b.integrated_lufs <= -60.0
    {
        return None;
    }
    Some(
        0.7 * (f64::from(a.integrated_lufs) - f64::from(b.integrated_lufs))
            + 0.3 * (f64::from(a.active_rms_db) - f64::from(b.active_rms_db)),
    )
}

fn level_match_from_raw(
    raw_db: Option<f64>,
    b_peak: Option<f32>,
    rg_a_db: f32,
    rg_b_db: f32,
) -> (f32, f64) {
    let Some(raw_db) = raw_db else {
        return (0.0, 4.0);
    };
    if !rg_a_db.is_finite() || !rg_b_db.is_finite() {
        return (0.0, 4.0);
    }
    // LUFS and active RMS each receive their deck's RG before the difference.
    let mut gain_db = (raw_db + f64::from(rg_a_db) - f64::from(rg_b_db)).clamp(-6.0, 6.0);
    if gain_db > 0.0 {
        if let Some(peak) = b_peak {
            let effective_peak = f64::from(peak) * 10.0_f64.powf(f64::from(rg_b_db) / 20.0);
            if effective_peak > 0.05 {
                gain_db = gain_db
                    .min(20.0 * (0.95 / effective_peak).log10())
                    .clamp(-6.0, 6.0);
            }
        } else {
            gain_db = 0.0;
        }
    }
    let gain_db = gain_db as f32;
    (
        gain_db,
        (2.0 + f64::from(gain_db.abs()) * 1.2).clamp(2.0, 9.5),
    )
}

fn plan_level_match(
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    rg_a_db: f32,
    rg_b_db: f32,
) -> (f32, f64) {
    level_match_from_raw(
        raw_loudness_difference(a, b),
        b.peak_linear.is_finite().then_some(b.peak_linear),
        rg_a_db,
        rg_b_db,
    )
}

pub fn update_plan_replay_gain(plan: &mut AutoMixPlan, rg_a: f32, rg_b: f32) {
    if plan.level_match_source_db.is_none() {
        return;
    }
    let (gain, release) = level_match_from_raw(
        plan.level_match_source_db,
        plan.level_match_b_peak,
        20.0 * rg_a.max(1e-6).log10(),
        20.0 * rg_b.max(1e-6).log10(),
    );
    plan.b_level_match_db = gain;
    plan.b_level_release_sec = release;
}

/// Synchronized log-rate endpoints; any shift that cannot fit gently in the
/// overlap is finished on Deck B only, after Deck A has exited.
pub(crate) fn plan_tempo_glide(b_start_ratio: f64, mix_duration_sec: f64) -> (f64, f64, f64) {
    plan_tempo_glide_for_limit(b_start_ratio, mix_duration_sec, MAX_BEATMATCH_STRETCH_DJ)
}

pub(crate) fn plan_tempo_glide_for_limit(
    b_start_ratio: f64,
    mix_duration_sec: f64,
    max_stretch: f64,
) -> (f64, f64, f64) {
    // Intersect both decks' linear stretch limits before applying the log-rate
    // slope limit. A reciprocal speed-up can exceed the allowed stretch even
    // when B's initial slowdown is legal (e.g. 120 -> 128 BPM in Auto).
    let min_ratio = 1.0 - max_stretch;
    let max_ratio = 1.0 + max_stretch;
    let min_a_ratio = min_ratio.max(min_ratio / b_start_ratio);
    let max_a_ratio = max_ratio.min(max_ratio / b_start_ratio);
    let max_slope_ln = 0.01 * mix_duration_sec;
    let min_a_ln = min_a_ratio.ln().max(-max_slope_ln);
    let max_a_ln = max_a_ratio.ln().min(max_slope_ln);
    let full_a_ln = (1.0 / b_start_ratio).ln();
    let full_a_ratio = 1.0 / b_start_ratio;
    if (min_a_ln..=max_a_ln).contains(&full_a_ln)
        && (min_a_ratio..=max_a_ratio).contains(&full_a_ratio)
    {
        return (full_a_ratio, 1.0, 0.0);
    }
    let a_ln = full_a_ln.clamp(min_a_ln, max_a_ln);
    let a_end_ratio = a_ln.exp().clamp(min_a_ratio, max_a_ratio);
    let b_end_ratio = b_start_ratio * a_end_ratio;
    let rem_ln = b_end_ratio.ln().abs();
    // Even a tiny remainder belongs to B after the overlap; snapping it to
    // unity here could push A past the style's stretch or slope limit.
    let post_glide_sec = if rem_ln > 0.0 {
        (rem_ln / 0.006).clamp(3.0, 20.0)
    } else {
        0.0
    };
    (a_end_ratio, b_end_ratio, post_glide_sec)
}

/// Thirteen additive terms, kept separate so duration/cue preferences cannot
/// silently replace vocal safety, harmonic cost, or the explicit tempo cost.
#[derive(Debug, Clone, Copy, Default)]
struct MixScore {
    strategy_prior: f64,
    style_prior: f64,
    vocal_clash: f64,
    harmonic_clash: f64,
    tempo_stretch: f64,
    octave_match: f64,
    energy_match: f64,
    outro_placement: f64,
    phrase_fit: f64,
    intro_skip: f64,
    ending_match: f64,
    duration_fit: f64,
    tail_preservation: f64,
}

impl MixScore {
    fn total(self) -> f64 {
        [
            self.strategy_prior,
            self.style_prior,
            self.vocal_clash,
            self.harmonic_clash,
            self.tempo_stretch,
            self.octave_match,
            self.energy_match,
            self.outro_placement,
            self.phrase_fit,
            self.intro_skip,
            self.ending_match,
            self.duration_fit,
            self.tail_preservation,
        ]
        .iter()
        .sum()
    }
}

struct MixSearch<'a> {
    a: &'a SegmentAnalysis,
    b: &'a SegmentAnalysis,
    duration_a: f64,
    duration_b: f64,
    a_eff_end: f64,
    b_intro_floor: f64,
    style: AutoMixStyle,
    profile: StyleProfile,
    a_lyric_spans: &'a [(f64, f64)],
    b_lyric_spans: &'a [(f64, f64)],
    level_match: (f32, f64),
    replay_gain_a_db: f32,
    replay_gain_b_db: f32,
    min_a_mix_start_sec: f64,
    best: Option<(f64, AutoMixPlan)>,
}

impl MixSearch<'_> {
    fn a_last_vocal_end(&self) -> f64 {
        let spans = if self.a_lyric_spans.is_empty() {
            &self.a.vocal_spans
        } else {
            self.a_lyric_spans
        };
        let from_spans = spans
            .iter()
            .filter(|&&(start, end)| {
                start.is_finite() && end.is_finite() && end > start + 0.35 && start < self.a_eff_end
            })
            .map(|&(_, end)| end.min(self.a_eff_end))
            .max_by(f64::total_cmp);
        let fallback = self.a.vocal_boundary_sec.clamp(0.0, self.a_eff_end);
        if self.a_lyric_spans.is_empty() {
            from_spans.map_or(fallback, |end| end.max(fallback))
        } else {
            from_spans.unwrap_or(fallback)
        }
    }

    /// First sustained vocal phrase on Deck B (ignoring short opening ad-libs).
    fn b_first_vocal_start(&self) -> Option<f64> {
        let spans = if self.b_lyric_spans.is_empty() {
            &self.b.vocal_spans
        } else {
            self.b_lyric_spans
        };
        let from_spans = mapped_vocal_intervals(spans, 0.0, 1.0, self.duration_b)
            .into_iter()
            .find(|&(start, end)| {
                end > self.b_intro_floor && (end - start > 3.0 || start > self.b_intro_floor + 2.0)
            })
            .map(|(start, _)| start);
        from_spans.or_else(|| {
            (self.b.vocal_boundary_sec.is_finite()
                && self.b.vocal_boundary_sec > self.b_intro_floor
                && self.b.vocal_boundary_sec < self.duration_b)
                .then_some(self.b.vocal_boundary_sec)
        })
    }

    fn b_safe_intro_cap(&self) -> f64 {
        let base_cap = self
            .profile
            .max_intro_skip_sec
            .min(self.duration_b * 0.25)
            .max(self.b_intro_floor);
        if let Some(first_vocal) = self.b_first_vocal_start() {
            // Never skip past the opening vocal entrance (keep >= 1.5s pickup).
            base_cap.min((first_vocal - 1.5).max(self.b_intro_floor))
        } else {
            base_cap
        }
    }

    fn candidate(
        &self,
        strategy: TransitionStrategy,
        a_start: f64,
        a_end: f64,
        b_start: f64,
    ) -> AutoMixPlan {
        AutoMixPlan {
            strategy,
            mix_duration_sec: a_end - a_start,
            a_mix_start_sec: a_start,
            a_mix_end_sec: a_end,
            b_start_sec: b_start,
            handoff_ratio: 0.5,
            a_bpm: known_bpm(self.a.bpm),
            b_bpm: known_bpm(self.b.bpm),
            b_start_tempo_ratio: 1.0,
            a_end_tempo_ratio: 1.0,
            b_end_tempo_ratio: 1.0,
            b_post_glide_sec: 0.0,
            b_level_match_db: self.level_match.0,
            level_match_source_db: raw_loudness_difference(self.a, self.b),
            level_match_b_peak: self.b.peak_linear.is_finite().then_some(self.b.peak_linear),
            b_level_release_sec: self.level_match.1,
            echo_delay_sec: echo_delay(self.a),
            bass_swap_center: 0.5,
            bass_swap_width: 0.18,
        }
    }

    fn max_tail_trim(&self) -> f64 {
        match self.style {
            AutoMixStyle::Smooth => 0.5,
            AutoMixStyle::Auto => 8.0,
            AutoMixStyle::Dj => 12.0,
        }
    }

    fn consider(&mut self, plan: AutoMixPlan, phrase_beats: Option<u8>, octave_match: bool) {
        let b_end = plan.b_start_sec
            + plan.mix_duration_sec * (plan.b_start_tempo_ratio + plan.b_end_tempo_ratio) * 0.5;
        if !plan_is_safe(&plan, self.duration_a)
            || plan.a_mix_start_sec < self.min_a_mix_start_sec - 1e-6
            || b_end > self.duration_b
            || plan.mix_duration_sec > self.profile.max_mix_duration_sec + 1e-6
            || plan.b_start_sec > self.profile.max_intro_skip_sec + 1e-6
            || self.a_eff_end - plan.a_mix_end_sec > self.max_tail_trim() + 1e-6
            || (plan.strategy.is_beatmatched()
                && [
                    plan.b_start_tempo_ratio,
                    plan.a_end_tempo_ratio,
                    plan.b_end_tempo_ratio,
                ]
                .iter()
                .any(|ratio| (ratio - 1.0).abs() > self.profile.max_stretch + 1e-6))
        {
            return;
        }
        if plan.strategy.is_beatmatched()
            && (!steady_span_covers(self.a, plan.a_mix_start_sec, plan.a_mix_end_sec)
                || !steady_span_covers(self.b, plan.b_start_sec, b_end))
        {
            return;
        }
        let vocal_overlap = compute_vocal_overlap_sec(
            self.a,
            self.b,
            &plan,
            self.a_lyric_spans,
            self.b_lyric_spans,
        );
        if vocal_overlap >= MAX_UNRESOLVED_VOCAL_OVERLAP_SEC
            || (plan.strategy.is_beatmatched() && vocal_overlap > 1.0)
        {
            // Keep searching for an avoidable clean cue instead of allowing a
            // high prior to promote a prolonged two-vocal collision.
            return;
        }
        let score = self
            .score(&plan, vocal_overlap, phrase_beats, octave_match)
            .total();
        if score.is_finite() && self.best.as_ref().is_none_or(|(best, _)| score > *best) {
            self.best = Some((score, plan));
        }
    }

    fn beatmatch_candidates(&mut self, b_start_ratio: f64) {
        let beat_sec = 60.0 / (f64::from(self.b.bpm) * b_start_ratio);
        let max_dur = self.profile.max_mix_duration_sec;
        let phrase_duration = |beats: f64| (beats * beat_sec).clamp(4.0, max_dur);
        let earliest_start = (self.a_eff_end - self.profile.max_outro_entry_sec)
            .max(self.duration_a * 0.5)
            .max(self.min_a_mix_start_sec);
        let a_last_vocal = self.a_last_vocal_end();
        let a_cues = cue_candidates(
            self.a,
            earliest_start,
            self.a_eff_end - 3.5,
            8,
            &[
                a_last_vocal,
                a_last_vocal + 1.5,
                self.a.energy_transition_sec,
                self.a_eff_end - phrase_duration(16.0),
                self.a_eff_end - phrase_duration(12.0),
                self.a_eff_end - phrase_duration(8.0),
                earliest_start,
            ],
        );
        let entries = self.b_entries();
        let b_cap = self.b_safe_intro_cap();
        let first_vocal = self.b_first_vocal_start();
        let mut b_targets = vec![self.b_intro_floor];
        if let Some(vocal) = first_vocal {
            b_targets.push((vocal - phrase_duration(16.0).max(5.0)).max(self.b_intro_floor));
            b_targets.push((vocal - phrase_duration(12.0).max(5.0)).max(self.b_intro_floor));
        }
        b_targets.push(self.b.energy_transition_sec);
        if let Some(&last_entry) = entries.last() {
            b_targets.push(last_entry);
        }
        b_targets.push(b_cap);
        let b_cues = cue_candidates(
            self.b,
            (self.b_intro_floor - 0.15).max(0.0),
            b_cap,
            6,
            &b_targets,
        );
        let octave_match =
            (f64::from(self.a.bpm) / f64::from(self.b.bpm) - b_start_ratio).abs() > 1e-6;
        for a_start in a_cues {
            for &b_start in &b_cues {
                for &phrase_beats in self.profile.phrase_beats {
                    let a_end =
                        (a_start + phrase_duration(f64::from(phrase_beats))).min(self.a_eff_end);
                    for strategy in [
                        TransitionStrategy::BeatmatchBassSwap,
                        TransitionStrategy::BeatmatchFilterSweep,
                    ] {
                        let mut plan = self.candidate(strategy, a_start, a_end, b_start);
                        if plan.mix_duration_sec < 3.5 {
                            continue;
                        }
                        let (a_end_ratio, b_end_ratio, post_glide_sec) = plan_tempo_glide_for_limit(
                            b_start_ratio,
                            plan.mix_duration_sec,
                            self.profile.max_stretch,
                        );
                        plan.b_start_tempo_ratio = b_start_ratio;
                        plan.a_end_tempo_ratio = a_end_ratio;
                        plan.b_end_tempo_ratio = b_end_ratio;
                        plan.b_post_glide_sec = post_glide_sec;
                        plan.handoff_ratio = downbeats(self.a)
                            .map(|beat| (beat - a_start) / plan.mix_duration_sec)
                            .filter(|p| (0.38..=0.62).contains(p))
                            .min_by(|x, y| (x - 0.5).abs().total_cmp(&(y - 0.5).abs()))
                            .unwrap_or(0.5);
                        plan.bass_swap_center = plan.handoff_ratio;
                        plan.bass_swap_width = (beat_sec / plan.mix_duration_sec).clamp(0.05, 0.20);
                        self.consider(plan, Some(phrase_beats), octave_match);
                    }
                }
            }
        }
    }

    fn b_entries(&self) -> Vec<f64> {
        let mut entries = vec![self.b_intro_floor];
        let push_unique = |list: &mut Vec<f64>, value: f64| {
            if value.is_finite()
                && value >= self.b_intro_floor
                && list.iter().all(|&existing| (existing - value).abs() > 0.4)
            {
                list.push(value);
            }
        };
        let cap = self.b_safe_intro_cap();
        let spans = if self.b_lyric_spans.is_empty() {
            &self.b.vocal_spans
        } else {
            self.b_lyric_spans
        };
        // A short early vocal blip can be skipped; never skip a long opening verse.
        if let Some((_, end)) = mapped_vocal_intervals(spans, 0.0, 1.0, self.duration_b)
            .into_iter()
            .find(|&(start, end)| {
                end > self.b_intro_floor
                    && start <= self.b_intro_floor + 2.0
                    && end - start <= 3.0
                    && end + 0.15 <= cap
            })
        {
            push_unique(&mut entries, (end + 0.15).max(self.b_intro_floor));
        }
        if self.profile.allow_deep_intro_skip {
            if self.b.energy_transition_sec > self.b_intro_floor + 1.5
                && self.b.energy_transition_sec <= cap
            {
                push_unique(&mut entries, self.b.energy_transition_sec);
            }
            if let Some(first_vocal) = self.b_first_vocal_start() {
                if first_vocal >= 10.0 {
                    for lead in [10.0, 8.0, 5.0] {
                        let target = (first_vocal - lead).clamp(self.b_intro_floor, cap);
                        if target > self.b_intro_floor + 1.5 {
                            push_unique(&mut entries, target);
                        }
                    }
                }
            }
        }
        entries.sort_by(f64::total_cmp);
        entries
    }

    fn fade_duration_range(&self, strategy: TransitionStrategy) -> (f64, f64) {
        let (min_duration, max_duration): (f64, f64) = match strategy {
            TransitionStrategy::SmartReverbFade if self.a.ending_kind == MixEndingKind::RingOut => {
                (5.0, 11.0)
            }
            TransitionStrategy::SmartReverbFade => (4.5, 10.0),
            TransitionStrategy::SmartEchoFade => (4.0, 9.0),
            TransitionStrategy::SmoothEnergyFade
                if self.style != AutoMixStyle::Smooth
                    && self.a.ending_kind == MixEndingKind::RingOut =>
            {
                (5.0, 9.5)
            }
            _ => (5.0, 12.0),
        };
        (
            min_duration,
            max_duration.min(self.profile.max_mix_duration_sec),
        )
    }

    fn fade_candidates(&mut self) {
        let entries = self.b_entries();
        let earliest_start = (self.a_eff_end - self.profile.max_outro_entry_sec)
            .max(self.duration_a * 0.5)
            .max(self.min_a_mix_start_sec);
        if earliest_start >= self.a_eff_end {
            return;
        }
        let a_last_vocal = self.a_last_vocal_end();
        for strategy in [
            TransitionStrategy::SmartReverbFade,
            TransitionStrategy::SmartEchoFade,
            TransitionStrategy::SmoothEnergyFade,
        ] {
            if strategy == TransitionStrategy::SmartEchoFade
                && !(self.a.bpm.is_finite()
                    && self.a.bpm >= 95.0
                    && self.a.bpm_confidence.is_finite()
                    && self.a.bpm_confidence >= MIN_BPM_CONFIDENCE)
            {
                continue;
            }
            let (min_duration, max_duration) = self.fade_duration_range(strategy);
            let mut durations: Vec<_> = [4.5_f64, 5.0, 6.5, 8.5, 10.5, 12.0]
                .into_iter()
                .map(|duration| duration.clamp(min_duration, max_duration))
                .collect();
            durations.sort_by(|a, b| b.total_cmp(a));
            durations.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            for duration in durations {
                let mut a_starts = vec![(self.a_eff_end - duration).max(earliest_start)];
                if self.profile.allow_early_outro_exit && duration >= 7.5 {
                    // Keep early exits as alternatives to the natural tail window,
                    // while retaining most of a long instrumental outro.
                    let max_tail_trim = self.max_tail_trim();
                    let early_floor = earliest_start.max(self.a_eff_end - duration - max_tail_trim);
                    if self.a_eff_end - a_last_vocal > 10.0 {
                        let early = (a_last_vocal + 0.8)
                            .clamp(early_floor, (self.a_eff_end - duration).max(early_floor));
                        if (early - a_starts[0]).abs() > 1.0 {
                            a_starts.push(early);
                        }
                    }
                    if self.a_eff_end - self.a.energy_transition_sec > 12.0 {
                        let energy_start = self
                            .a
                            .energy_transition_sec
                            .clamp(early_floor, (self.a_eff_end - duration).max(early_floor));
                        if a_starts.iter().all(|&s| (s - energy_start).abs() > 1.0) {
                            a_starts.push(energy_start);
                        }
                    }
                }
                for a_start in a_starts {
                    let a_end = (a_start + duration).min(self.a_eff_end);
                    if a_start < self.min_a_mix_start_sec - 1e-6
                        || a_end - a_start < min_duration - 1e-6
                    {
                        continue;
                    }
                    for &b_start in &entries {
                        self.consider(
                            self.candidate(strategy, a_start, a_end, b_start),
                            None,
                            false,
                        );
                    }
                }
            }
        }
    }

    fn preferred_duration(&self, plan: &AutoMixPlan) -> f64 {
        if plan.strategy.is_beatmatched() {
            let harmony = harmonic_compatibility(self.a, self.b);
            let vocal_start = self.b_first_vocal_start().unwrap_or(self.duration_b);
            let vocal_room = vocal_start - plan.b_start_sec;
            let beats = if self.style == AutoMixStyle::Dj && harmony >= 0.8 && vocal_room >= 12.0 {
                24.0
            } else if harmony >= 0.8 && vocal_room >= 8.0 {
                16.0
            } else if harmony >= 0.55 {
                12.0
            } else {
                8.0
            };
            return (beats * 60.0 / (f64::from(self.b.bpm) * plan.b_start_tempo_ratio))
                .clamp(4.0, self.profile.max_mix_duration_sec);
        }
        let (min_duration, max_duration) = self.fade_duration_range(plan.strategy);
        let vocal_room = self.b_first_vocal_start().unwrap_or(self.duration_b) - plan.b_start_sec;
        let preferred: f64 = if vocal_room < 4.5 || self.a.ending_kind == MixEndingKind::Hard {
            5.0
        } else if vocal_room >= 7.5 {
            match plan.strategy {
                TransitionStrategy::SmoothEnergyFade
                    if self.a.ending_kind == MixEndingKind::FadeOut
                        || self.a_eff_end - self.a.energy_transition_sec >= 6.0 =>
                {
                    10.5
                }
                TransitionStrategy::SmoothEnergyFade => 9.0,
                TransitionStrategy::SmartReverbFade
                    if self.a.ending_kind == MixEndingKind::RingOut =>
                {
                    10.0
                }
                _ => 8.5,
            }
        } else {
            6.5
        };
        preferred.clamp(min_duration, max_duration)
    }

    fn ending_score(&self, strategy: TransitionStrategy) -> f64 {
        if strategy.is_beatmatched() {
            return if self.a.ending_kind == MixEndingKind::FadeOut {
                -1.2
            } else {
                0.0
            };
        }
        if self.style == AutoMixStyle::Smooth {
            return if strategy == TransitionStrategy::SmoothEnergyFade {
                1.3
            } else {
                -0.5
            };
        }
        match (self.a.ending_kind, strategy) {
            (MixEndingKind::FadeOut, TransitionStrategy::SmoothEnergyFade) => 1.3,
            (MixEndingKind::FadeOut, _) => -0.4,
            (MixEndingKind::RingOut, TransitionStrategy::SmartReverbFade) => 0.8,
            (MixEndingKind::RingOut, TransitionStrategy::SmoothEnergyFade) => 0.5,
            (MixEndingKind::RingOut, _) => -0.3,
            (_, TransitionStrategy::SmartReverbFade) => 0.5,
            (_, TransitionStrategy::SmartEchoFade) => 0.35,
            (MixEndingKind::Unknown, TransitionStrategy::SmoothEnergyFade)
                if self.a.boundary_energy_rel_db <= -5.5 =>
            {
                0.6
            }
            _ => 0.0,
        }
    }

    fn local_energy_continuity(&self, plan: &AutoMixPlan) -> Option<f64> {
        if self.a.energy_curve_db_10hz.is_empty()
            || self.b.energy_curve_db_10hz.is_empty()
            || !self.replay_gain_a_db.is_finite()
            || !self.replay_gain_b_db.is_finite()
        {
            return None;
        }
        const STEPS: usize = 16;
        let mut mix_db = [0.0; STEPS + 1];
        let mut a_source_sec = plan.a_mix_start_sec;
        let mut b_source_sec = plan.b_start_sec;
        let step_sec = plan.mix_duration_sec / STEPS as f64;
        for (i, value) in mix_db.iter_mut().enumerate() {
            let p = i as f64 / STEPS as f64;
            if i > 0 {
                // Integrate the log-rate glide, rather than treating either
                // deck as unity speed or applying its final ratio throughout.
                let prev_p = (i - 1) as f64 / STEPS as f64;
                let mid_p = (prev_p + p) * 0.5;
                a_source_sec += step_sec / 6.0
                    * (plan.deck_a_tempo_at(prev_p)
                        + 4.0 * plan.deck_a_tempo_at(mid_p)
                        + plan.deck_a_tempo_at(p));
                b_source_sec += step_sec / 6.0
                    * (plan.deck_b_tempo_at(prev_p)
                        + 4.0 * plan.deck_b_tempo_at(mid_p)
                        + plan.deck_b_tempo_at(p));
            }
            let a_db = energy_curve_db_at(self.a, a_source_sec)? + f64::from(self.replay_gain_a_db);
            let b_db = energy_curve_db_at(self.b, b_source_sec)?
                + f64::from(self.replay_gain_b_db)
                + f64::from(plan.b_level_match_db);
            let (gain_a, gain_b) = approximate_dry_gains(plan.strategy, p);
            let power = gain_a.powi(2) * 10.0_f64.powf(a_db / 10.0)
                + gain_b.powi(2) * 10.0_f64.powf(b_db / 10.0);
            if !power.is_finite() || power <= 0.0 {
                return None;
            }
            *value = 10.0 * power.log10();
        }

        let bridge_step = (mix_db[STEPS] - mix_db[0]) / STEPS as f64;
        let (mut excess_sum, mut max_excess, mut departure_sum, mut max_jump) =
            (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
        for i in 1..=STEPS {
            // Subtract the bridge slope so a gradual change in deck levels
            // does not count as a cliff between adjacent samples.
            max_jump =
                max_jump.max(((mix_db[i] - mix_db[i - 1] - bridge_step).abs() - 3.0).max(0.0));
            if i < STEPS {
                let bridge_db = mix_db[0] + bridge_step * i as f64;
                let departure = mix_db[i] - bridge_db;
                let excess = (-departure - 3.5).max(0.0) + (departure - 3.0).max(0.0);
                excess_sum += excess;
                max_excess = max_excess.max(excess);
                departure_sum += departure.abs();
            }
        }
        let interior_samples = (STEPS - 1) as f64;
        let penalty = 0.15 * excess_sum / interior_samples
            + 0.14 * max_excess
            + 0.10 * max_jump
            + 0.04 * departure_sum / interior_samples;
        // Local energy can break a cue tie, but cannot buy vocal safety or
        // overpower the outro/tail constraints.
        Some((0.35 - penalty).clamp(-1.8, 0.35))
    }

    fn score(
        &self,
        plan: &AutoMixPlan,
        vocal_overlap: f64,
        phrase_beats: Option<u8>,
        octave_match: bool,
    ) -> MixScore {
        let beatmatched = plan.strategy.is_beatmatched();
        let a_last_vocal = self.a_last_vocal_end();
        let has_long_outro =
            self.profile.allow_early_outro_exit && self.a_eff_end - a_last_vocal > 10.0;
        // A long window that straddles the energy drop still follows the outro.
        // A binary start-after-drop bonus otherwise makes short fades win.
        let energy_lead = (self.a.energy_transition_sec - plan.a_mix_start_sec).max(0.0);
        let energy_weight = if beatmatched { 0.6 } else { 0.4 };
        let mut outro_placement =
            energy_weight * (1.0 - energy_lead / plan.mix_duration_sec).clamp(0.0, 1.0);
        if has_long_outro
            && plan.a_mix_start_sec >= a_last_vocal - 0.5
            && plan.a_mix_start_sec <= a_last_vocal + 4.5
        {
            outro_placement += if self.style == AutoMixStyle::Dj {
                0.55
            } else {
                0.35
            };
        }
        let quiet_intro = self.b.energy_transition_sec >= self.b_intro_floor + 4.0;
        let first_vocal = self.b_first_vocal_start();
        let long_intro = first_vocal.is_some_and(|vocal| match self.style {
            AutoMixStyle::Dj => vocal >= 14.0,
            AutoMixStyle::Auto => (quiet_intro && vocal >= 14.0) || vocal >= 22.0,
            AutoMixStyle::Smooth => false,
        });
        let intro_penalty = if self.profile.allow_deep_intro_skip && (quiet_intro || long_intro) {
            self.profile.intro_skip_penalty
        } else {
            0.05
        };
        let mut intro_skip = -intro_penalty * plan.b_start_sec;
        if self.profile.allow_deep_intro_skip {
            if quiet_intro && plan.b_start_sec >= self.b.energy_transition_sec - 1.0 {
                intro_skip += if self.style == AutoMixStyle::Dj {
                    0.45
                } else {
                    0.25
                };
            }
            if let Some(first_vocal) = first_vocal {
                let lead = first_vocal - plan.b_start_sec;
                let max_lead = if beatmatched { 14.0 } else { 10.5 };
                if long_intro
                    && plan.b_start_sec >= self.b_intro_floor + 2.0
                    && (5.0..=max_lead).contains(&lead)
                {
                    let runway_fit = (lead / plan.mix_duration_sec).clamp(0.0, 1.0);
                    intro_skip += runway_fit
                        * if self.style == AutoMixStyle::Dj {
                            0.45
                        } else {
                            0.25
                        };
                }
                intro_skip -= 0.12 * (5.0 - lead).clamp(0.0, 5.0);
            }
        }
        let tail_penalty = if has_long_outro {
            self.profile.tail_preservation_penalty
        } else {
            0.12
        };
        let clashing_fade = !beatmatched
            && self
                .a
                .camelot_key
                .zip(self.b.camelot_key)
                .is_some_and(|(a, b)| a.wheel_distance(b) >= 3);
        // Spacious fades are a soft preference once two audible keys conflict;
        // their mild exposure cost must be able to shorten the overlap.
        let duration_fit_weight = if clashing_fade { 0.04 } else { 0.12 };
        let mut score = MixScore {
            strategy_prior: match plan.strategy {
                TransitionStrategy::BeatmatchBassSwap => 1.5,
                TransitionStrategy::BeatmatchFilterSweep => 0.8,
                _ => -0.8,
            },
            style_prior: if beatmatched && self.style == AutoMixStyle::Dj {
                0.4
            } else {
                0.0
            },
            vocal_clash: -1.8 * vocal_overlap,
            outro_placement,
            intro_skip,
            ending_match: self.ending_score(plan.strategy),
            duration_fit: -duration_fit_weight
                * (plan.mix_duration_sec - self.preferred_duration(plan)).abs(),
            tail_preservation: -tail_penalty * (self.a_eff_end - plan.a_mix_end_sec).max(0.0),
            ..MixScore::default()
        };
        score.energy_match = self.local_energy_continuity(plan).unwrap_or_else(|| {
            let diff_db = (f64::from(self.a.active_rms_db) - f64::from(self.b.active_rms_db)).abs();
            if diff_db.is_finite() && diff_db > 3.0 {
                -0.1 * (diff_db - 3.0).min(15.0)
            } else {
                0.0
            }
        });
        if beatmatched {
            let weight = if plan.strategy == TransitionStrategy::BeatmatchBassSwap {
                1.0
            } else {
                0.6
            };
            if let (Some(ka), Some(kb)) = (self.a.camelot_key, self.b.camelot_key) {
                let distance = ka.wheel_distance(kb);
                if distance > 1 {
                    score.harmonic_clash =
                        -(0.03 * f64::from(distance - 1) * plan.mix_duration_sec * weight).min(4.0);
                }
            } else {
                // Retain a conservative chroma fallback when no key was detected.
                let harmony = harmonic_compatibility(self.a, self.b);
                score.harmonic_clash =
                    -0.08 * f64::from(1.0 - harmony) * plan.mix_duration_sec * weight;
                let threshold = if self.style == AutoMixStyle::Dj {
                    0.25
                } else {
                    0.55
                };
                if weight == 1.0 && harmony < threshold {
                    score.harmonic_clash -= 1.0;
                }
            }
            score.tempo_stretch =
                -self.profile.stretch_penalty * (plan.b_start_tempo_ratio - 1.0).abs() * 100.0;
            score.octave_match = if octave_match { -0.5 } else { 0.0 };
            if let Some(beats) = phrase_beats {
                let phrase_sec =
                    f64::from(beats) * 60.0 / (f64::from(self.b.bpm) * plan.b_start_tempo_ratio);
                if beats >= 12 && (plan.mix_duration_sec - phrase_sec).abs() < 1e-9 {
                    score.phrase_fit = 0.4;
                }
            }
        } else if let (Some(a), Some(b)) = (self.a.camelot_key, self.b.camelot_key) {
            let distance = a.wheel_distance(b);
            if distance >= 3 {
                // Fade EQ/tails reduce simultaneous dry-key audibility compared
                // with a bass swap, but a long dissonant overlap still costs.
                let audibility_weight = match plan.strategy {
                    TransitionStrategy::SmartReverbFade => 0.40,
                    TransitionStrategy::SmartEchoFade => 0.35,
                    TransitionStrategy::SmoothEnergyFade => 0.45,
                    _ => 0.0,
                };
                score.harmonic_clash =
                    -(0.03 * f64::from(distance - 1) * plan.mix_duration_sec * audibility_weight)
                        .min(1.6);
            }
        }
        score
    }
}

fn energy_curve_db_at(analysis: &SegmentAnalysis, source_sec: f64) -> Option<f64> {
    let curve = &analysis.energy_curve_db_10hz;
    let relative_sec = source_sec - analysis.window_offset_sec;
    if curve.is_empty()
        || !relative_sec.is_finite()
        || relative_sec < -1e-6
        || relative_sec > curve.len() as f64 * 0.1 + 1e-6
    {
        return None;
    }
    let position = (relative_sec * 10.0).clamp(0.0, (curve.len() - 1) as f64);
    let lower = position.floor() as usize;
    let upper = (lower + 1).min(curve.len() - 1);
    let (a, b) = (f64::from(curve[lower]), f64::from(curve[upper]));
    if !a.is_finite() || !b.is_finite() {
        return None;
    }
    Some(
        a.clamp(-90.0, 0.0)
            + (b.clamp(-90.0, 0.0) - a.clamp(-90.0, 0.0)) * (position - lower as f64),
    )
}

/// Dry broadband envelopes only: intentionally do not assume any wet-tail
/// energy or spectral distribution when judging a prospective transition.
fn approximate_dry_gains(strategy: TransitionStrategy, p: f64) -> (f64, f64) {
    if p <= 0.0 {
        return (1.0, 0.0);
    }
    if p >= 1.0 {
        return (0.0, 1.0);
    }
    let smooth = p * p * (3.0 - 2.0 * p);
    let cosine_ramp = |t: f64| 0.5 - 0.5 * (t.clamp(0.0, 1.0) * PI).cos();
    match strategy {
        TransitionStrategy::BeatmatchBassSwap | TransitionStrategy::BeatmatchFilterSweep => {
            ((p * FRAC_PI_2).cos(), (p * FRAC_PI_2).sin())
        }
        TransitionStrategy::SmartReverbFade | TransitionStrategy::SmartEchoFade => {
            let dry_end = if strategy == TransitionStrategy::SmartReverbFade {
                0.88
            } else {
                0.90
            };
            let gain_a = if p < 0.20 {
                1.0 - 0.02 * cosine_ramp(p / 0.20)
            } else if p < 0.50 {
                0.98 + (FRAC_1_SQRT_2 - 0.98) * cosine_ramp((p - 0.20) / 0.30)
            } else {
                FRAC_1_SQRT_2 * (1.0 - cosine_ramp((p - 0.50) / (dry_end - 0.50)))
            };
            (gain_a, (smooth * FRAC_PI_2).sin())
        }
        TransitionStrategy::SmoothEnergyFade => {
            ((smooth * FRAC_PI_2).cos(), (smooth * FRAC_PI_2).sin())
        }
        TransitionStrategy::Gapless => (1.0, 0.0),
    }
}

fn known_bpm(bpm: f32) -> Option<f32> {
    (bpm.is_finite() && bpm > 0.0).then_some(bpm)
}

fn echo_delay(a: &SegmentAnalysis) -> f64 {
    if a.bpm.is_finite() && a.bpm >= 65.0 && a.bpm_confidence >= 0.3 {
        (60.0 / f64::from(a.bpm) * 0.75).clamp(0.22, 0.48)
    } else {
        0.32
    }
}

fn plan_is_safe(plan: &AutoMixPlan, duration_a: f64) -> bool {
    let finite = duration_a.is_finite()
        && [
            plan.mix_duration_sec,
            plan.a_mix_start_sec,
            plan.a_mix_end_sec,
            plan.b_start_sec,
            plan.handoff_ratio,
            plan.b_start_tempo_ratio,
            plan.a_end_tempo_ratio,
            plan.b_end_tempo_ratio,
            plan.b_post_glide_sec,
            plan.b_level_release_sec,
            plan.echo_delay_sec,
            plan.bass_swap_center,
            plan.bass_swap_width,
        ]
        .iter()
        .all(|value| value.is_finite())
        && plan.b_level_match_db.is_finite()
        && plan.a_bpm.is_none_or(|bpm| bpm.is_finite() && bpm > 0.0)
        && plan.b_bpm.is_none_or(|bpm| bpm.is_finite() && bpm > 0.0);
    finite
        && (-6.0..=6.0).contains(&plan.b_level_match_db)
        && (2.0..=9.5).contains(&plan.b_level_release_sec)
        && (0.0..=20.0).contains(&plan.b_post_glide_sec)
        && [
            plan.b_start_tempo_ratio,
            plan.a_end_tempo_ratio,
            plan.b_end_tempo_ratio,
        ]
        .iter()
        .all(|ratio| (ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH_DJ + 1e-6)
        && (0.22..=0.48).contains(&plan.echo_delay_sec)
        && (0.35..=0.65).contains(&plan.bass_swap_center)
        && (0.04..=0.25).contains(&plan.bass_swap_width)
        && (plan.strategy == TransitionStrategy::Gapless
            || ((2.5..=MAX_MIX_DURATION_SEC).contains(&plan.mix_duration_sec)
                && plan.a_mix_start_sec >= 0.0
                && plan.a_mix_start_sec < plan.a_mix_end_sec
                && plan.a_mix_end_sec <= duration_a
                && (plan.mix_duration_sec - (plan.a_mix_end_sec - plan.a_mix_start_sec)).abs()
                    < 1e-6
                && (0.0..=MAX_INTRO_SKIP_SEC_DJ).contains(&plan.b_start_sec)
                && (0.25..=0.75).contains(&plan.handoff_ratio)
                && (plan.b_end_tempo_ratio - plan.b_start_tempo_ratio * plan.a_end_tempo_ratio)
                    .abs()
                    < 1e-9))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DURATION: f64 = 240.0;

    fn config() -> AutoMixConfig {
        AutoMixConfig {
            enabled: true,
            ..AutoMixConfig::default()
        }
    }

    fn context() -> PlanContext {
        PlanContext {
            same_album: false,
            user_playback_rate: 1.0,
            user_pitch_factor: 1.0,
            a_replay_gain_db: 0.0,
            b_replay_gain_db: 0.0,
        }
    }

    fn segment(kind: SegmentKind, bpm: f32, number: u8, is_major: bool) -> SegmentAnalysis {
        let (offset, boundary, energy, vocal) = match kind {
            SegmentKind::Outro => (208.0, 238.0, 235.0, 228.0),
            SegmentKind::Intro => (0.0, 0.2, 0.2, 20.0),
        };
        let period = 60.0 / f64::from(bpm);
        SegmentAnalysis {
            kind,
            sample_rate: 44_100,
            window_offset_sec: offset,
            window_duration_sec: 32.0,
            track_duration_sec: DURATION,
            median_rms_db: -12.0,
            integrated_lufs: -14.0,
            active_rms_db: -12.0,
            peak_linear: 0.7,
            ending_kind: MixEndingKind::Unknown,
            effective_boundary_sec: boundary,
            energy_transition_sec: energy,
            vocal_boundary_sec: vocal,
            vocal_spans: match kind {
                SegmentKind::Outro => vec![(offset, vocal)],
                SegmentKind::Intro => vec![(vocal, offset + 32.0)],
            },
            tempo_steady_span: Some((offset, offset + 32.0)),
            boundary_energy_rel_db: -2.0,
            bpm,
            bpm_confidence: 0.9,
            beats_sec: (0..)
                .map(|i| offset + f64::from(i) * period)
                .take_while(|beat| *beat < offset + 32.0)
                .collect(),
            downbeat_phase: 0,
            chroma: [1.0; 12],
            camelot_key: CamelotKey::new(number, is_major),
            energy_curve_10hz: vec![0.5; 320],
            energy_curve_db_10hz: Vec::new(),
        }
    }

    fn pair() -> (SegmentAnalysis, SegmentAnalysis) {
        (
            segment(SegmentKind::Outro, 120.0, 8, false),
            segment(SegmentKind::Intro, 124.0, 9, false),
        )
    }

    fn plan(a: &SegmentAnalysis, b: &SegmentAnalysis) -> AutoMixPlan {
        plan_automix(Some(a), Some(b), DURATION, DURATION, config(), context())
    }

    fn search<'a>(a: &'a SegmentAnalysis, b: &'a SegmentAnalysis) -> MixSearch<'a> {
        MixSearch {
            a,
            b,
            duration_a: DURATION,
            duration_b: DURATION,
            a_eff_end: a.effective_boundary_sec,
            b_intro_floor: b.effective_boundary_sec,
            style: AutoMixStyle::Auto,
            profile: style_profile(AutoMixStyle::Auto),
            a_lyric_spans: &[],
            b_lyric_spans: &[],
            level_match: plan_level_match(a, b, 0.0, 0.0),
            replay_gain_a_db: 0.0,
            replay_gain_b_db: 0.0,
            min_a_mix_start_sec: 0.0,
            best: None,
        }
    }

    fn assert_safe(plan: &AutoMixPlan, duration_a: f64) {
        // Assert independently of the production validator, including gapless floats.
        for value in [
            plan.mix_duration_sec,
            plan.a_mix_start_sec,
            plan.a_mix_end_sec,
            plan.b_start_sec,
            plan.handoff_ratio,
            plan.b_start_tempo_ratio,
            plan.a_end_tempo_ratio,
            plan.b_end_tempo_ratio,
            plan.b_post_glide_sec,
            plan.b_level_release_sec,
            plan.echo_delay_sec,
            plan.bass_swap_center,
            plan.bass_swap_width,
        ] {
            assert!(value.is_finite(), "non-finite plan: {plan:?}");
        }
        assert!(plan.b_level_match_db.is_finite());
        assert!((-6.0..=6.0).contains(&plan.b_level_match_db));
        assert!((2.0..=9.5).contains(&plan.b_level_release_sec));
        assert!((0.0..=20.0).contains(&plan.b_post_glide_sec));
        assert!((plan.b_end_tempo_ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH_DJ + 1e-6);
        assert!(plan.a_bpm.is_none_or(|bpm| bpm.is_finite()));
        assert!(plan.b_bpm.is_none_or(|bpm| bpm.is_finite()));
        if plan.strategy != TransitionStrategy::Gapless {
            assert!(plan.mix_duration_sec >= 2.5);
            assert!(0.0 <= plan.a_mix_start_sec);
            assert!(plan.a_mix_start_sec < plan.a_mix_end_sec);
            assert!(plan.a_mix_end_sec <= duration_a);
            assert!((0.0..=MAX_INTRO_SKIP_SEC_DJ).contains(&plan.b_start_sec));
            assert!((0.25..=0.75).contains(&plan.handoff_ratio));
            assert!((plan.b_start_tempo_ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH_DJ + 1e-6);
            assert!((plan.a_end_tempo_ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH_DJ + 1e-6);
            assert!(
                (plan.b_end_tempo_ratio - plan.b_start_tempo_ratio * plan.a_end_tempo_ratio).abs()
                    < 1e-9
            );
            assert!(
                (plan.mix_duration_sec - (plan.a_mix_end_sec - plan.a_mix_start_sec)).abs() < 1e-9
            );
        }
    }

    fn assert_downbeat(analysis: &SegmentAnalysis, cue: f64) {
        assert!(downbeats(analysis).any(|beat| (beat - cue).abs() < 1e-9));
    }

    #[test]
    fn disabled_or_same_album_or_short_track_or_custom_rate_falls_back_to_gapless() {
        let (a, b) = pair();
        let mut disabled = config();
        disabled.enabled = false;
        let cases = [
            (disabled, context(), DURATION, DURATION),
            (
                config(),
                PlanContext {
                    same_album: true,
                    ..context()
                },
                DURATION,
                DURATION,
            ),
            (config(), context(), 44.999, DURATION),
            (config(), context(), DURATION, 44.999),
            (
                config(),
                PlanContext {
                    user_playback_rate: 1.02,
                    ..context()
                },
                DURATION,
                DURATION,
            ),
            (
                config(),
                PlanContext {
                    user_pitch_factor: 0.98,
                    ..context()
                },
                DURATION,
                DURATION,
            ),
        ];
        for (config, ctx, da, db) in cases {
            let result = plan_automix(Some(&a), Some(&b), da, db, config, ctx);
            assert_eq!(result, AutoMixPlan::gapless(da));
            assert_safe(&result, da);
        }
        for (a, b) in [(None, Some(&b)), (Some(&a), None), (None, None)] {
            assert_eq!(
                plan_automix(a, b, DURATION, DURATION, config(), context()).strategy,
                TransitionStrategy::Gapless
            );
        }
        let allow_album = AutoMixConfig {
            skip_same_album: false,
            ..config()
        };
        let result = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            allow_album,
            PlanContext {
                same_album: true,
                ..context()
            },
        );
        assert_ne!(result.strategy, TransitionStrategy::Gapless);
    }

    #[test]
    fn compatible_bpm_and_camelot_selects_beatmatch_bass_swap_with_synchronized_ramp() {
        let (a, b) = pair();
        let result = plan(&a, &b);
        assert_eq!(result.strategy, TransitionStrategy::BeatmatchBassSwap);
        assert!((result.b_start_tempo_ratio - 120.0 / 124.0).abs() < 1e-12);
        assert!((result.a_end_tempo_ratio - 124.0 / 120.0).abs() < 1e-12);
        assert_eq!(result.deck_a_tempo_at(0.0), 1.0);
        assert_eq!(result.deck_b_tempo_at(1.0), 1.0);
        for p in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert!(
                (120.0 * result.deck_a_tempo_at(p) - 124.0 * result.deck_b_tempo_at(p)).abs()
                    < 1e-10
            );
        }
        assert_downbeat(&a, result.a_mix_start_sec);
        assert_downbeat(&b, result.b_start_sec);
        assert_downbeat(
            &a,
            result.a_mix_start_sec + result.handoff_ratio * result.mix_duration_sec,
        );
        assert_eq!(result.bass_swap_center, result.handoff_ratio);
        assert!((0.05..=0.20).contains(&result.bass_swap_width));
        assert_eq!(result.mix_duration_sec, 8.0);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn double_time_bpm_matches_cleanly() {
        for (bpm_a, bpm_b, effective_a) in [(85.0, 172.0, 170.0), (172.0, 85.0, 86.0)] {
            let a = segment(SegmentKind::Outro, bpm_a, 8, false);
            let b = segment(SegmentKind::Intro, bpm_b, 8, false);
            let (b_ratio, a_ratio) = best_tempo_match_ratio(bpm_a, bpm_b).unwrap();
            assert!((b_ratio - effective_a / f64::from(bpm_b)).abs() < 1e-12);
            let result = plan(&a, &b);
            assert_eq!(result.strategy, TransitionStrategy::BeatmatchBassSwap);
            assert_eq!(result.a_end_tempo_ratio, a_ratio);
            assert!(
                [8.0, 12.0, 16.0].iter().any(|beats| {
                    let intended_duration = (beats * 60.0 / effective_a).clamp(4.0, 14.0);
                    let expected_duration =
                        intended_duration.min(a.effective_boundary_sec - result.a_mix_start_sec);
                    (result.mix_duration_sec - expected_duration).abs() < 1e-10
                }),
                "not an enumerated phrase: {result:?}"
            );
            assert_downbeat(&a, result.a_mix_start_sec);
            for p in [0.0, 0.5, 1.0] {
                assert!(
                    (effective_a * result.deck_a_tempo_at(p)
                        - f64::from(bpm_b) * result.deck_b_tempo_at(p))
                    .abs()
                        < 1e-10
                );
            }
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn clashing_key_with_matching_bpm_prefers_shorter_harmonic_exposure() {
        let a = segment(SegmentKind::Outro, 124.0, 8, false);
        let b = segment(SegmentKind::Intro, 125.0, 2, true);
        for style in [AutoMixStyle::Auto, AutoMixStyle::Dj] {
            let result = plan_automix(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                AutoMixConfig { style, ..config() },
                context(),
            );
            // The strategy prior may outweigh a short Camelot clash; unlike the
            // old key threshold, the search charges for its actual exposure time.
            assert!(result.strategy.is_beatmatched());
            assert!(result.mix_duration_sec <= 6.0);
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn large_bpm_mismatch_falls_back_to_reverb_or_smooth_without_stretching() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let b = segment(SegmentKind::Intro, 130.0, 8, false);
        assert_eq!(best_tempo_match_ratio(90.0, 130.0), None);
        for (energy, strategy, duration) in [
            (-2.0, TransitionStrategy::SmartReverbFade, 8.5),
            (-9.0, TransitionStrategy::SmoothEnergyFade, 8.5),
        ] {
            a.boundary_energy_rel_db = energy;
            let result = plan(&a, &b);
            assert_eq!(result.strategy, strategy);
            assert_eq!(result.mix_duration_sec, duration);
            assert_eq!(result.b_start_tempo_ratio, 1.0);
            assert_eq!(result.a_end_tempo_ratio, 1.0);
            assert_eq!(result.a_mix_end_sec, 238.0);
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn smooth_style_never_stretches_tempo_even_with_matching_bpm() {
        let (a, b) = pair();
        let result = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                style: AutoMixStyle::Smooth,
                ..config()
            },
            context(),
        );
        assert_eq!(result.strategy, TransitionStrategy::SmoothEnergyFade);
        assert_eq!(result.b_start_tempo_ratio, 1.0);
        assert_eq!(result.a_end_tempo_ratio, 1.0);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn early_vocals_in_track_b_shortens_overlap_and_caps_intro_skip() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        b.vocal_spans.clear(); // Exercise the audio-boundary fallback.
        b.vocal_boundary_sec = 3.0;
        for energy in [-2.0, -9.0] {
            a.boundary_energy_rel_db = energy;
            a.energy_transition_sec = 220.0;
            let early = plan(&a, &b);
            b.vocal_boundary_sec = 30.0;
            let late = plan(&a, &b);
            assert!(early.mix_duration_sec < late.mix_duration_sec);
            assert_eq!(early.mix_duration_sec, 5.0);
            assert!(early.b_start_sec <= 1.5);
            assert_safe(&early, DURATION);
            b.vocal_boundary_sec = 3.0;
        }

        let (a, mut b) = pair();
        let long_intro = plan(&a, &b);
        b.effective_boundary_sec = 0.0;
        b.vocal_boundary_sec = 1.0;
        b.vocal_spans = vec![(1.0, 32.0)];
        let early = plan(&a, &b);
        assert!(early.mix_duration_sec < long_intro.mix_duration_sec);
        assert_eq!(early.mix_duration_sec, 6.0);
        b.effective_boundary_sec = 100.0;
        assert!(plan(&a, &b).b_start_sec <= MAX_INTRO_SKIP_SEC);
    }

    #[test]
    fn nan_or_out_of_range_analysis_never_panics_or_violates_invariants() {
        let (a, b) = pair();
        let extremes = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1e300,
            -1.0,
            0.0,
            DURATION * 0.5,
            1e300,
        ];
        for value in extremes {
            for field in 0..6 {
                let (mut a, mut b) = (a.clone(), b.clone());
                match field {
                    0 => a.effective_boundary_sec = value,
                    1 => a.vocal_boundary_sec = value,
                    2 => a.energy_transition_sec = value,
                    3 => b.effective_boundary_sec = value,
                    4 => b.vocal_boundary_sec = value,
                    _ => b.energy_transition_sec = value,
                }
                assert_safe(&plan(&a, &b), DURATION);
            }
            for (da, db) in [(value, DURATION), (DURATION, value)] {
                assert_safe(
                    &plan_automix(Some(&a), Some(&b), da, db, config(), context()),
                    da,
                );
            }
        }
        for value in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -1.0,
            0.0,
            f32::MAX,
        ] {
            for field in 0..15 {
                let (mut a, mut b) = (a.clone(), b.clone());
                match field {
                    0 => a.bpm = value,
                    1 => b.bpm = value,
                    2 => a.bpm_confidence = value,
                    3 => b.bpm_confidence = value,
                    4 => a.boundary_energy_rel_db = value,
                    5 => b.boundary_energy_rel_db = value,
                    6 => a.chroma = [value; 12],
                    7 => b.chroma = [value; 12],
                    8 => a.median_rms_db = value,
                    9 => a.integrated_lufs = value,
                    10 => b.integrated_lufs = value,
                    11 => a.active_rms_db = value,
                    12 => b.active_rms_db = value,
                    13 => a.peak_linear = value,
                    _ => b.peak_linear = value,
                }
                assert_safe(&plan(&a, &b), DURATION);
            }
            for ctx in [
                PlanContext {
                    user_playback_rate: value,
                    ..context()
                },
                PlanContext {
                    user_pitch_factor: value,
                    ..context()
                },
            ] {
                assert_safe(
                    &plan_automix(Some(&a), Some(&b), DURATION, DURATION, config(), ctx),
                    DURATION,
                );
            }
        }
        for beats in [
            vec![f64::NAN; 4],
            vec![f64::INFINITY; 4],
            vec![-4.0, -3.0, -2.0, -1.0],
            vec![4.0, 3.0, 2.0, 1.0],
            vec![1.0; 4],
            vec![1000.0, 1001.0, 1002.0, 1003.0],
        ] {
            let mut corrupt_a = a.clone();
            corrupt_a.beats_sec = beats.clone();
            assert_safe(&plan(&corrupt_a, &b), DURATION);
            let mut corrupt_b = b.clone();
            corrupt_b.beats_sec = beats;
            assert_safe(&plan(&a, &corrupt_b), DURATION);
        }
        for phase in [4, usize::MAX] {
            let mut corrupt = a.clone();
            corrupt.downbeat_phase = phase;
            assert_safe(&plan(&corrupt, &b), DURATION);
        }
    }

    #[test]
    fn tempo_helper_rejects_invalid_values_and_obeys_stretch_boundary() {
        for value in [0.0, -120.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(best_tempo_match_ratio(value, 120.0), None);
            assert_eq!(best_tempo_match_ratio(120.0, value), None);
        }
        assert_eq!(best_tempo_match_ratio(120.0, 120.0), Some((1.0, 1.0)));
        assert!(best_tempo_match_ratio(106.49, 100.0).is_some());
        assert!(best_tempo_match_ratio(106.51, 100.0).is_none());
        assert_eq!(best_tempo_match_ratio(f32::MAX, f32::MAX), Some((1.0, 1.0)));
        let tiny = f32::from_bits(1);
        assert_eq!(best_tempo_match_ratio(tiny, tiny), Some((1.0, 1.0)));
    }

    #[test]
    fn reciprocal_stretch_limit_caps_a_and_finishes_b_after_overlap() {
        let a = segment(SegmentKind::Outro, 94.0, 8, false);
        let b = segment(SegmentKind::Intro, 100.0, 8, false);
        let (_, reciprocal) = best_tempo_match_ratio(a.bpm, b.bpm).unwrap();
        assert!(reciprocal <= 1.0 + MAX_BEATMATCH_STRETCH);
        let low_stretch = plan(&a, &b);
        assert_ne!(low_stretch.strategy, TransitionStrategy::Gapless);
        assert_safe(&low_stretch, DURATION);
        let a = segment(SegmentKind::Outro, 93.6, 8, false);
        let (_, reciprocal) = best_tempo_match_ratio(a.bpm, b.bpm).unwrap();
        assert!(reciprocal > 1.0 + MAX_BEATMATCH_STRETCH);
        let result = plan(&a, &b);
        assert!(result.strategy.is_beatmatched());
        assert!(result.a_end_tempo_ratio <= 1.0 + MAX_BEATMATCH_STRETCH);
        assert!((result.b_end_tempo_ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH);
        assert!(result.b_post_glide_sec > 0.0);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn harmonic_helper_prefers_camelot_and_handles_chroma_edge_cases() {
        let (mut a, mut b) = pair();
        a.chroma = [0.0; 12];
        b.chroma = [0.0; 12];
        assert_eq!(harmonic_compatibility(&a, &b), 0.9);
        a.camelot_key = None;
        assert_eq!(harmonic_compatibility(&a, &b), 0.5);
        a.chroma[0] = 1.0;
        b.chroma[1] = 1.0;
        assert_eq!(harmonic_compatibility(&a, &b), 0.0);
        b.chroma = a.chroma;
        assert_eq!(harmonic_compatibility(&a, &b), 1.0);
        b.chroma[0] = -1.0;
        assert_eq!(harmonic_compatibility(&a, &b), 0.0);
        a.chroma = [f32::MAX; 12];
        b.chroma = [f32::MAX; 12];
        assert!((harmonic_compatibility(&a, &b) - 1.0).abs() < 1e-6);
        b.chroma[0] = f32::NAN;
        assert_eq!(harmonic_compatibility(&a, &b), 0.5);
    }

    #[test]
    fn dj_style_allows_moderate_but_not_severe_harmonic_clashes() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 9, false);
        a.camelot_key = None;
        b.camelot_key = None;
        a.chroma = [0.0; 12];
        a.chroma[0] = 1.0;
        b.chroma = [0.0; 12];
        b.chroma[0] = 0.4;
        b.chroma[1] = (1.0_f32 - 0.4 * 0.4).sqrt();
        assert_eq!(
            plan(&a, &b).strategy,
            TransitionStrategy::BeatmatchFilterSweep
        );
        let result = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                style: AutoMixStyle::Dj,
                ..config()
            },
            context(),
        );
        assert_eq!(result.strategy, TransitionStrategy::BeatmatchBassSwap);
        assert!((4.0..=8.0).contains(&result.mix_duration_sec));
        assert_safe(&result, DURATION);
        b.chroma[0] = 0.0;
        for style in [AutoMixStyle::Auto, AutoMixStyle::Dj] {
            let result = plan_automix(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                AutoMixConfig { style, ..config() },
                context(),
            );
            assert_ne!(result.strategy, TransitionStrategy::BeatmatchBassSwap);
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn low_confidence_or_short_beat_grid_uses_unstretched_fade() {
        let (a, b) = pair();
        for field in 0..4 {
            let (mut a, mut b) = (a.clone(), b.clone());
            match field {
                0 => a.bpm_confidence = MIN_BPM_CONFIDENCE - 0.01,
                1 => b.bpm_confidence = MIN_BPM_CONFIDENCE - 0.01,
                2 => a.beats_sec.truncate(3),
                _ => b.beats_sec.truncate(3),
            }
            let result = plan(&a, &b);
            assert_eq!(result.strategy, TransitionStrategy::SmartReverbFade);
            assert_eq!(result.b_start_tempo_ratio, 1.0);
            assert_eq!(result.a_end_tempo_ratio, 1.0);
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn missing_legal_b_downbeat_degrades_from_beatmatch_to_smart_fade() {
        let (a, mut b) = pair();
        b.beats_sec = vec![26.0, 26.5, 27.0, 27.5];

        let result = plan(&a, &b);
        assert!(!result.strategy.is_beatmatched());
        assert_eq!(result.strategy, TransitionStrategy::SmartReverbFade);
        assert_eq!(result.b_start_tempo_ratio, 1.0);
        assert_eq!(result.a_end_tempo_ratio, 1.0);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn cues_respect_downbeat_phase_entry_window_and_intro_fallback() {
        let (mut a, mut b) = pair();
        a.downbeat_phase = 1;
        a.vocal_boundary_sec = 0.0;
        b.downbeat_phase = 2;
        b.effective_boundary_sec = 2.0;
        let result = plan(&a, &b);
        assert_downbeat(&a, result.a_mix_start_sec);
        assert_downbeat(&b, result.b_start_sec);
        assert!(result.a_mix_start_sec >= a.effective_boundary_sec - MAX_OUTRO_ENTRY_WINDOW_SEC);
        assert!(result.a_mix_start_sec + 3.5 <= a.effective_boundary_sec);
        let expected_b = downbeats(&b).find(|&beat| beat >= 1.85).unwrap();
        assert_eq!(result.b_start_sec, expected_b);
        assert_safe(&result, DURATION);

        b.beats_sec = vec![26.0, 26.5, 27.0, 27.5];
        b.effective_boundary_sec = 3.0;
        let result = plan(&a, &b);
        assert_eq!(result.b_start_sec, 3.0);
        assert_safe(&result, DURATION);

        let (mut a, b) = pair();
        a.beats_sec = vec![190.0, 190.5, 191.0, 191.5];
        let result = plan(&a, &b);
        assert_eq!(result.strategy, TransitionStrategy::SmartReverbFade);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn handoff_uses_nearest_downbeat_or_midpoint_when_none_is_in_range() {
        let (mut a, mut b) = pair();
        a.vocal_boundary_sec = 238.0;
        b.effective_boundary_sec = 0.0;
        b.vocal_boundary_sec = 1.0;
        b.vocal_spans = vec![(1.0, 32.0)];
        let result = plan(&a, &b);
        assert_eq!(result.mix_duration_sec, 6.0);
        assert_eq!(result.handoff_ratio, 0.5);

        b.vocal_boundary_sec = 20.0;
        b.vocal_spans = vec![(20.0, 32.0)];
        a.effective_boundary_sec = 237.8;
        let result = plan(&a, &b);
        assert_eq!(result.a_mix_start_sec, 230.0);
        assert!((result.handoff_ratio - 4.0 / 7.8).abs() < 1e-10);
        assert_eq!(result.bass_swap_center, result.handoff_ratio);
        assert_downbeat(
            &a,
            result.a_mix_start_sec + result.handoff_ratio * result.mix_duration_sec,
        );
    }

    #[test]
    fn long_quiet_outro_extends_smooth_fade_and_echo_delay_tracks_confident_bpm() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.boundary_energy_rel_db = -8.0;
        a.energy_transition_sec = 230.0;
        let result = plan(&a, &b);
        assert_eq!(result.strategy, TransitionStrategy::SmoothEnergyFade);
        assert!((8.0..=11.0).contains(&result.mix_duration_sec));
        for (bpm, confidence, expected) in [
            (120.0, 0.4, 0.375),
            (65.0, 0.4, 0.48),
            (240.0, 0.4, 0.22),
            (120.0, 0.29, 0.32),
            (64.0, 0.4, 0.32),
        ] {
            a.bpm = bpm;
            a.bpm_confidence = confidence;
            assert_eq!(plan(&a, &b).echo_delay_sec, expected);
        }
    }

    #[test]
    fn insufficient_safe_overlap_and_wrong_segment_kinds_degrade_to_gapless() {
        let (mut a, b) = pair();
        a.bpm_confidence = 0.0;
        a.effective_boundary_sec = DURATION * 0.5 + 1.0;
        assert_eq!(plan(&a, &b).strategy, TransitionStrategy::Gapless);
        a.kind = SegmentKind::Intro;
        assert_eq!(plan(&a, &b).strategy, TransitionStrategy::Gapless);
    }

    #[test]
    fn lyric_vocal_clash_rejects_clashing_beatmatch_and_picks_clean_cue_or_fade() {
        let duration = 52.0;
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.window_offset_sec = 20.0;
        a.track_duration_sec = duration;
        a.effective_boundary_sec = 50.0;
        a.energy_transition_sec = 49.0;
        a.vocal_boundary_sec = 48.0;
        a.beats_sec = (0..64).map(|i| 20.0 + f64::from(i) * 0.5).collect();
        a.tempo_steady_span = Some((20.0, duration));
        a.vocal_spans = vec![(20.0, duration)];
        b.track_duration_sec = duration;
        b.effective_boundary_sec = 0.0;
        let a_lyrics = [(20.0, 48.0)];
        let b_lyrics = [(2.0, 32.0)];
        let without_lyrics =
            plan_automix(Some(&a), Some(&b), duration, duration, config(), context());
        assert!(without_lyrics.strategy.is_beatmatched());
        assert!(compute_vocal_overlap_sec(&a, &b, &without_lyrics, &a_lyrics, &b_lyrics) > 1.0);
        let result = plan_automix_with_vocals(
            Some(&a),
            Some(&b),
            duration,
            duration,
            config(),
            context(),
            &a_lyrics,
            &b_lyrics,
        );
        assert_ne!(result.strategy, TransitionStrategy::Gapless);
        if result.strategy.is_beatmatched() {
            assert!(compute_vocal_overlap_sec(&a, &b, &result, &a_lyrics, &b_lyrics) <= 1.0);
            assert!(
                result.a_mix_start_sec != without_lyrics.a_mix_start_sec
                    || result.b_start_sec != without_lyrics.b_start_sec
            );
        }
        assert_safe(&result, duration);

        let unavoidable = plan_automix_with_vocals(
            Some(&a),
            Some(&b),
            duration,
            duration,
            config(),
            context(),
            &[(20.0, duration)],
            &[(0.0, 32.0)],
        );
        assert_eq!(unavoidable.strategy, TransitionStrategy::Gapless);
        assert_safe(&unavoidable, duration);
    }

    #[test]
    fn ending_kind_selects_reverb_for_hard_ringout_and_smooth_for_fadeout() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let b = segment(SegmentKind::Intro, 160.0, 8, false);
        for (ending, strategy, min_duration, max_duration) in [
            (
                MixEndingKind::Unknown,
                TransitionStrategy::SmartReverbFade,
                8.0,
                10.0,
            ),
            (
                MixEndingKind::Hard,
                TransitionStrategy::SmartReverbFade,
                4.5,
                5.5,
            ),
            (
                MixEndingKind::RingOut,
                TransitionStrategy::SmartReverbFade,
                8.0,
                11.0,
            ),
            (
                MixEndingKind::FadeOut,
                TransitionStrategy::SmoothEnergyFade,
                8.0,
                11.0,
            ),
        ] {
            a.ending_kind = ending;
            let result = plan(&a, &b);
            assert_eq!(result.strategy, strategy, "ending: {ending:?}");
            assert!((min_duration..=max_duration).contains(&result.mix_duration_sec));
            assert_safe(&result, DURATION);
        }
        // A natural fade can also outscore an otherwise eligible beatmatch.
        let (_, b) = pair();
        assert_eq!(plan(&a, &b).strategy, TransitionStrategy::SmoothEnergyFade);
    }

    #[test]
    fn lufs_level_matching_computes_clamped_gain_and_respects_peak_headroom() {
        let (mut a, mut b) = pair();
        a.integrated_lufs = -10.0;
        a.active_rms_db = -12.0;
        b.integrated_lufs = -18.0;
        b.active_rms_db = -20.0;
        b.peak_linear = 0.2;
        let (gain, release) = plan_level_match(&a, &b, 0.0, 0.0);
        assert_eq!(gain, 6.0);
        assert!((release - 9.2).abs() < 1e-9);
        let boosted = plan(&a, &b);
        assert_eq!(boosted.b_level_match_db, gain);
        assert_eq!(boosted.b_level_release_sec, release);

        a.integrated_lufs = -14.0;
        b.active_rms_db = -14.0;
        assert!((plan_level_match(&a, &b, 0.0, 0.0).0 - 3.4).abs() < 1e-6);
        for peak in [0.9, 0.98, 1.0] {
            b.peak_linear = peak;
            let (gain, release) = plan_level_match(&a, &b, 0.0, 0.0);
            assert!(f64::from(peak) * 10.0_f64.powf(f64::from(gain) / 20.0) <= 0.950001);
            assert!((-6.0..=6.0).contains(&gain));
            assert!((release - (2.0 + f64::from(gain.abs()) * 1.2)).abs() < 1e-9);
        }
        a.integrated_lufs = -40.0;
        a.active_rms_db = -40.0;
        assert_eq!(plan_level_match(&a, &b, 0.0, 0.0).0, -6.0);
        for unavailable in [-60.0, -70.0, f32::NAN, f32::INFINITY] {
            a.integrated_lufs = unavailable;
            assert_eq!(plan_level_match(&a, &b, 0.0, 0.0), (0.0, 4.0));
        }
        a.integrated_lufs = -14.0;
        b.integrated_lufs = -70.0;
        assert_eq!(plan_level_match(&a, &b, 0.0, 0.0), (0.0, 4.0));
    }

    #[test]
    fn level_match_subtracts_replay_gain_already_applied_to_each_deck() {
        let (mut a, mut b) = pair();
        a.integrated_lufs = -12.0;
        a.active_rms_db = -12.0;
        b.integrated_lufs = -18.0;
        b.active_rms_db = -18.0;
        b.peak_linear = 0.3;
        assert!(plan_level_match(&a, &b, -6.0, 0.0).0.abs() < 1e-6);
        let mut ctx = context();
        ctx.a_replay_gain_db = -6.0;
        let planned = plan_automix(Some(&a), Some(&b), DURATION, DURATION, config(), ctx);
        assert!(planned.b_level_match_db.abs() < 1e-6);
        assert!(planned.level_match_source_db.is_some());
    }

    #[test]
    fn level_match_peak_headroom_includes_b_replay_gain() {
        let (mut a, mut b) = pair();
        a.integrated_lufs = -10.0;
        a.active_rms_db = -10.0;
        b.integrated_lufs = -20.0;
        b.active_rms_db = -20.0;
        b.peak_linear = 0.5;
        let gain = plan_level_match(&a, &b, 0.0, 6.0).0;
        let effective_peak = b.peak_linear * 10.0_f32.powf((6.0 + gain) / 20.0);
        assert!(effective_peak <= 0.950_001);
    }

    #[test]
    fn log_rate_tempo_glide_keeps_constant_deck_ratio_and_caps_deck_a_slope() {
        let (a, b) = pair();
        for b_start in [1.0 / 1.06, 1.06] {
            let mut result = plan(&a, &b);
            result.mix_duration_sec = 4.0;
            result.a_mix_end_sec = result.a_mix_start_sec + 4.0;
            let (a_end, b_end, post_sec) = plan_tempo_glide(b_start, 4.0);
            result.b_start_tempo_ratio = b_start;
            result.a_end_tempo_ratio = a_end;
            result.b_end_tempo_ratio = b_end;
            result.b_post_glide_sec = post_sec;
            assert!((a_end - 1.0).abs() <= 0.042);
            assert!(a_end.ln().abs() / result.mix_duration_sec <= 0.01 + 1e-12);
            assert!(post_sec > 0.0 && post_sec <= 16.0);
            assert!((b_end - b_start * a_end).abs() < 1e-12);
            for step in 0..=1000 {
                let p = f64::from(step) / 1000.0;
                assert!(
                    (result.deck_b_tempo_at(p) / result.deck_a_tempo_at(p) - b_start).abs() < 1e-9
                );
            }
            assert!((result.deck_b_post_glide_at(0.0) - b_end).abs() < 1e-12);
            assert_eq!(result.deck_b_post_glide_at(post_sec), 1.0);
            assert_eq!(result.deck_b_post_glide_at(post_sec + 1.0), 1.0);
            assert_safe(&result, DURATION);
        }
        let (a_end, b_end, post_sec) = plan_tempo_glide(120.0 / 124.0, 8.0);
        assert!((a_end - 124.0 / 120.0).abs() < 1e-12);
        assert_eq!((b_end, post_sec), (1.0, 0.0));
    }

    #[test]
    fn drifting_tempo_without_steady_span_avoids_beatmatch() {
        let (a, b) = pair();
        for deck_a in [true, false] {
            let (mut a, mut b) = (a.clone(), b.clone());
            let drifting = if deck_a { &mut a } else { &mut b };
            assert!(drifting.beats_sec.len() >= 12);
            drifting.tempo_steady_span = None;
            let result = plan(&a, &b);
            assert!(!result.strategy.is_beatmatched());
            assert_ne!(result.strategy, TransitionStrategy::Gapless);
            assert_safe(&result, DURATION);
        }
        let (mut a, mut b) = (a, b);
        a.tempo_steady_span = Some((232.0, 238.0));
        b.tempo_steady_span = Some((0.0, 14.0));
        let result = plan(&a, &b);
        assert!(result.strategy.is_beatmatched());
        assert!(result.a_mix_start_sec >= 231.5);
        assert!(result.a_mix_end_sec <= 238.5);
        let b_end = result.b_start_sec
            + result.mix_duration_sec
                * (result.b_start_tempo_ratio + result.b_end_tempo_ratio)
                * 0.5;
        assert!(b_end <= 14.5);
        a.tempo_steady_span = Some((208.0, 210.0));
        assert!(!plan(&a, &b).strategy.is_beatmatched());
    }

    #[test]
    fn vocal_overlap_unions_intervals_maps_tempo_and_supersedes_each_proxy_independently() {
        let (mut a, mut b) = pair();
        a.vocal_spans = vec![
            (235.0, 240.0),
            (230.0, 233.0),
            (232.0, 236.0),
            (f64::NAN, 238.0),
            (237.0, 236.0),
        ];
        b.vocal_spans = vec![(9.0, 11.0), (4.0, 6.0), (2.0, 5.0), (2.0, 5.0)];
        let mut result = AutoMixPlan {
            a_mix_start_sec: 230.0,
            a_mix_end_sec: 238.0,
            mix_duration_sec: 8.0,
            b_start_sec: 2.0,
            ..AutoMixPlan::gapless(DURATION)
        };
        assert_eq!(compute_vocal_overlap_sec(&a, &b, &result, &[], &[]), 5.0);
        assert_eq!(
            compute_vocal_overlap_sec(&a, &b, &result, &[(231.0, 232.0)], &[]),
            1.0
        );
        assert_eq!(
            compute_vocal_overlap_sec(&a, &b, &result, &[], &[(6.0, 8.0)]),
            2.0
        );
        assert_eq!(
            compute_vocal_overlap_sec(&a, &b, &result, &[(231.0, 232.0)], &[(6.0, 8.0)],),
            0.0
        );
        result.b_start_tempo_ratio = 1.06;
        result.b_end_tempo_ratio = 1.02;
        let overlap = compute_vocal_overlap_sec(&a, &b, &result, &[], &[]);
        assert!((overlap - (8.0 - 3.0 / 1.04)).abs() < 1e-12);
        a.vocal_spans.clear();
        assert_eq!(compute_vocal_overlap_sec(&a, &b, &result, &[], &[]), 0.0);
    }

    #[test]
    fn fade_search_can_skip_an_early_vocal_blip_but_not_a_long_opening_verse() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.vocal_spans = vec![(232.0, 238.0)];
        b.effective_boundary_sec = 0.0;
        b.vocal_spans = vec![(0.0, 1.0), (20.0, 32.0)];
        let result = plan(&a, &b);
        assert!(!result.strategy.is_beatmatched());
        // The longer overlap can retain a blip that ends before A's vocal.
        assert_eq!(result.b_start_sec, 0.0);
        assert_eq!(compute_vocal_overlap_sec(&a, &b, &result, &[], &[]), 0.0);
        a.vocal_spans = vec![(220.0, 238.0)];
        let result = plan(&a, &b);
        assert!((result.b_start_sec - 1.15).abs() < 1e-9);
        assert_eq!(compute_vocal_overlap_sec(&a, &b, &result, &[], &[]), 0.0);
        assert_safe(&result, DURATION);
        b.vocal_spans = vec![(0.0, 20.0)];
        assert_eq!(plan(&a, &b).b_start_sec, 0.0);
    }

    #[test]
    fn mix_score_has_thirteen_terms_and_scales_camelot_cost_by_strategy() {
        let terms = MixScore {
            strategy_prior: 1.0,
            style_prior: 2.0,
            vocal_clash: 3.0,
            harmonic_clash: 4.0,
            tempo_stretch: 5.0,
            octave_match: 6.0,
            energy_match: 7.0,
            outro_placement: 8.0,
            phrase_fit: 9.0,
            intro_skip: 10.0,
            ending_match: 11.0,
            duration_fit: 12.0,
            tail_preservation: 13.0,
        };
        assert_eq!(terms.total(), 91.0);
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 2, true);
        a.ending_kind = MixEndingKind::FadeOut;
        b.active_rms_db = -18.0;
        let search = MixSearch {
            a: &a,
            b: &b,
            duration_a: DURATION,
            duration_b: DURATION,
            a_eff_end: 238.0,
            b_intro_floor: 0.2,
            style: AutoMixStyle::Dj,
            profile: style_profile(AutoMixStyle::Dj),
            a_lyric_spans: &[],
            b_lyric_spans: &[],
            level_match: plan_level_match(&a, &b, 0.0, 0.0),
            replay_gain_a_db: 0.0,
            replay_gain_b_db: 0.0,
            min_a_mix_start_sec: 0.0,
            best: None,
        };
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 0.0);
        let bass = search.score(&candidate, 0.5, Some(16), true);
        assert_eq!(bass.strategy_prior, 1.5);
        assert_eq!(bass.style_prior, 0.4);
        assert_eq!(bass.vocal_clash, -0.9);
        assert!((bass.harmonic_clash + 1.2).abs() < 1e-12);
        assert!((bass.energy_match + 0.3).abs() < 1e-12);
        assert_eq!(bass.phrase_fit, 0.4);
        assert_eq!(bass.octave_match, -0.5);
        assert_eq!(bass.ending_match, -1.2);
        candidate.strategy = TransitionStrategy::BeatmatchFilterSweep;
        let filter = search.score(&candidate, 0.5, Some(16), true);
        assert_eq!(filter.strategy_prior, 0.8);
        assert!((filter.harmonic_clash - bass.harmonic_clash * 0.6).abs() < 1e-12);
    }

    #[test]
    fn validator_rejects_non_finite_or_out_of_bounds_new_plan_fields() {
        let (a, b) = pair();
        let valid = plan(&a, &b);
        assert!(plan_is_safe(&valid, DURATION));
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 21.0] {
            for field in 0..3 {
                let mut invalid = valid.clone();
                match field {
                    0 => invalid.b_end_tempo_ratio = value,
                    1 => invalid.b_post_glide_sec = value,
                    _ => invalid.b_level_release_sec = value,
                }
                assert!(!plan_is_safe(&invalid, DURATION), "accepted {invalid:?}");
            }
        }
        for value in [f32::NAN, f32::INFINITY, -6.01, 6.01] {
            let mut invalid = valid.clone();
            invalid.b_level_match_db = value;
            assert!(!plan_is_safe(&invalid, DURATION));
        }
        let mut invalid = valid;
        invalid.b_end_tempo_ratio = 1.0 + MAX_BEATMATCH_STRETCH_DJ + 0.001;
        assert!(!plan_is_safe(&invalid, DURATION));
    }

    #[test]
    fn apple_music_auto_preserves_post_vocal_outro_and_blends_before_verse() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.window_offset_sec = 192.0;
        a.window_duration_sec = 48.0;
        a.effective_boundary_sec = 238.0;
        a.energy_transition_sec = 226.0;
        a.vocal_boundary_sec = 208.0;
        a.vocal_spans = vec![(192.0, 208.0)];
        a.tempo_steady_span = Some((192.0, 238.0));
        a.beats_sec = (0..100)
            .map(|i| 192.0 + f64::from(i) * 0.5)
            .take_while(|&t| t < 238.0)
            .collect();

        b.window_offset_sec = 0.0;
        b.window_duration_sec = 48.0;
        b.effective_boundary_sec = 0.2;
        b.energy_transition_sec = 14.0;
        b.vocal_boundary_sec = 24.0;
        b.vocal_spans = vec![(24.0, 46.0)];
        b.tempo_steady_span = Some((0.0, 46.0));
        b.beats_sec = (0..100)
            .map(|i| f64::from(i) * 0.5)
            .take_while(|&t| t < 46.0)
            .collect();

        let auto_plan = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                enabled: true,
                style: AutoMixStyle::Auto,
                skip_same_album: false,
            },
            context(),
        );
        assert!(auto_plan.strategy.is_beatmatched());
        assert!(
            auto_plan.a_mix_end_sec >= a.effective_boundary_sec - 8.0,
            "Auto should preserve most of the 30s musical tail, got {auto_plan:?}"
        );
        assert!(auto_plan.mix_duration_sec >= 7.5);
        assert!(
            auto_plan.b_start_sec <= MAX_INTRO_SKIP_SEC
                && b.vocal_boundary_sec - auto_plan.b_start_sec >= 8.0,
            "Auto should leave an instrumental runway before Verse 1 at 24s, got {}",
            auto_plan.b_start_sec
        );
        assert_safe(&auto_plan, DURATION);

        let smooth_plan = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                enabled: true,
                style: AutoMixStyle::Smooth,
                skip_same_album: false,
            },
            context(),
        );
        assert!(!smooth_plan.strategy.is_beatmatched());
        assert_eq!(smooth_plan.a_mix_end_sec, a.effective_boundary_sec);
        assert!((8.0..=11.0).contains(&smooth_plan.mix_duration_sec));
        assert!(smooth_plan.b_start_sec <= 1.0);
        assert_safe(&smooth_plan, DURATION);
    }

    #[test]
    fn auto_preserves_thirty_second_instrumental_outro_with_long_fade() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.vocal_boundary_sec = 208.0;
        a.vocal_spans = vec![(200.0, 208.0)];
        a.energy_transition_sec = 218.0;
        a.ending_kind = MixEndingKind::FadeOut;

        let result = plan(&a, &b);
        assert_eq!(result.strategy, TransitionStrategy::SmoothEnergyFade);
        assert!(result.mix_duration_sec >= 7.5, "short blend: {result:?}");
        assert!(
            result.a_mix_end_sec - a.vocal_boundary_sec >= 22.0,
            "Auto discarded too much of the 30s instrumental outro: {result:?}"
        );
        assert_eq!(result.a_mix_end_sec, a.effective_boundary_sec);
        assert_safe(&result, DURATION);
    }

    #[test]
    fn clean_non_beatmatched_pairs_allow_long_fades_in_auto_and_smooth() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let b = segment(SegmentKind::Intro, 130.0, 8, false);
        for style in [AutoMixStyle::Auto, AutoMixStyle::Smooth] {
            for ending in [
                MixEndingKind::Unknown,
                MixEndingKind::RingOut,
                MixEndingKind::FadeOut,
            ] {
                a.ending_kind = ending;
                let result = plan_automix(
                    Some(&a),
                    Some(&b),
                    DURATION,
                    DURATION,
                    AutoMixConfig { style, ..config() },
                    context(),
                );
                assert!(!result.strategy.is_beatmatched());
                assert!(
                    (8.0..=11.0).contains(&result.mix_duration_sec),
                    "{style:?}/{ending:?} should allow a spacious blend: {result:?}"
                );
                assert_eq!(result.a_mix_end_sec, a.effective_boundary_sec);
                assert_eq!(result.b_start_tempo_ratio, 1.0);
                assert_eq!(result.a_end_tempo_ratio, 1.0);
                assert_safe(&result, DURATION);
            }
        }
    }

    #[test]
    fn lyric_vocal_room_controls_non_beatmatched_fade_duration() {
        let a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        for (audio_vocal, lyric_vocal) in [(2.0, 16.0), (20.0, 2.0)] {
            b.vocal_boundary_sec = audio_vocal;
            b.vocal_spans = vec![(audio_vocal, 32.0)];
            let audio_plan = plan(&a, &b);
            let lyric_plan = plan_automix_with_vocals(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                config(),
                context(),
                &[],
                &[(lyric_vocal, 32.0)],
            );
            let (early, late) = if lyric_vocal > audio_vocal {
                (&audio_plan, &lyric_plan)
            } else {
                (&lyric_plan, &audio_plan)
            };
            assert!((4.5..=5.5).contains(&early.mix_duration_sec), "{early:?}");
            assert!((8.0..=11.0).contains(&late.mix_duration_sec), "{late:?}");
            assert_safe(&lyric_plan, DURATION);
        }
    }

    #[test]
    fn auto_long_beatmatch_respects_stretch_limit_and_finishes_b_after_overlap() {
        let a = segment(SegmentKind::Outro, 120.0, 8, false);
        let b = segment(SegmentKind::Intro, 128.0, 8, false);
        let result = plan(&a, &b);
        assert!(result.strategy.is_beatmatched(), "{result:?}");
        assert!(result.mix_duration_sec >= 8.0, "{result:?}");
        assert!(result.a_end_tempo_ratio <= 1.0 + MAX_BEATMATCH_STRETCH);
        assert!(result.b_post_glide_sec > 0.0);
        assert_safe(&result, DURATION);

        // Include a residual below the old 0.001 log-rate snap threshold.
        for b_start in [120.0 / 128.0, 1.0 / 1.0655, 1.065] {
            for duration in [6.0, 8.0, 10.0, 12.0, 18.0] {
                let (a_end, b_end, post) =
                    plan_tempo_glide_for_limit(b_start, duration, MAX_BEATMATCH_STRETCH);
                let allowed = (1.0 - MAX_BEATMATCH_STRETCH)..=(1.0 + MAX_BEATMATCH_STRETCH);
                assert!(allowed.contains(&a_end), "A stretch exceeded: {a_end}");
                assert!(allowed.contains(&b_end), "B stretch exceeded: {b_end}");
                assert!(a_end.ln().abs() / duration <= 0.01 + 1e-12);
                assert!((b_end - b_start * a_end).abs() < 1e-12);
                if b_start < 1.0 {
                    assert!(post > 0.0 && b_end < 1.0);
                }
            }
        }
        assert_eq!(result.deck_b_post_glide_at(result.b_post_glide_sec), 1.0);
    }

    #[test]
    fn auto_keeps_instrumental_runway_in_sixteen_second_intro() {
        for (a_bpm, b_bpm) in [(90.0, 130.0), (120.0, 124.0)] {
            let a = segment(SegmentKind::Outro, a_bpm, 8, false);
            let mut b = segment(SegmentKind::Intro, b_bpm, 8, false);
            b.energy_transition_sec = 13.5;
            b.vocal_boundary_sec = 16.0;
            b.vocal_spans = vec![(16.0, 32.0)];
            let result = plan(&a, &b);
            assert!(
                result.b_start_sec <= 8.0,
                "intro skipped too deeply: {result:?}"
            );
            assert!(b.vocal_boundary_sec - result.b_start_sec >= 8.0);
            assert!(result.mix_duration_sec >= 7.5, "{result:?}");
            assert_safe(&result, DURATION);
        }
    }

    #[test]
    fn dj_style_allows_wider_bpm_stretch_and_longer_phrase_mix() {
        let a = segment(SegmentKind::Outro, 120.0, 8, false);
        let b = segment(SegmentKind::Intro, 111.5, 8, false);
        let auto_plan = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                enabled: true,
                style: AutoMixStyle::Auto,
                skip_same_album: false,
            },
            context(),
        );
        assert!(!auto_plan.strategy.is_beatmatched());

        let dj_plan = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                enabled: true,
                style: AutoMixStyle::Dj,
                skip_same_album: false,
            },
            context(),
        );
        assert!(dj_plan.strategy.is_beatmatched());
        assert!((dj_plan.b_start_tempo_ratio - 1.0).abs() > MAX_BEATMATCH_STRETCH);
        assert!((dj_plan.b_start_tempo_ratio - 1.0).abs() <= MAX_BEATMATCH_STRETCH_DJ + 1e-6);
        assert_safe(&dj_plan, DURATION);
    }

    #[test]
    fn beatmatch_candidate_cannot_bypass_tail_trim_cap_when_steady_span_ends_early() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.effective_boundary_sec = 238.0;
        a.vocal_boundary_sec = 208.0;
        a.vocal_spans = vec![(192.0, 208.0)];
        a.energy_transition_sec = 218.0;
        a.tempo_steady_span = Some((192.0, 222.0));
        b.vocal_boundary_sec = 20.0;
        b.vocal_spans = vec![(20.0, 44.0)];

        let result = plan_automix(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            AutoMixConfig {
                enabled: true,
                style: AutoMixStyle::Auto,
                skip_same_album: false,
            },
            context(),
        );
        assert!(
            a.effective_boundary_sec - result.a_mix_end_sec <= 8.0 + 1e-6,
            "expected tail trim <= 8s even when steady beat ends early, got {:?}",
            result
        );
        assert!(!result.strategy.is_beatmatched());
        assert_safe(&result, DURATION);
    }

    #[test]
    fn local_absolute_energy_prefers_a_clean_cue_over_an_outro_energy_pit() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.ending_kind = MixEndingKind::FadeOut;
        a.energy_curve_db_10hz = vec![-12.0; 320];
        b.energy_curve_db_10hz = vec![-12.0; 320];
        let uninterrupted = plan(&a, &b);
        assert!(uninterrupted.mix_duration_sec >= 8.0);
        assert!(uninterrupted.a_mix_start_sec < 229.0);

        for (i, db) in a.energy_curve_db_10hz.iter_mut().enumerate() {
            let t = a.window_offset_sec + i as f64 * 0.1;
            if (229.0..=231.0).contains(&t) {
                *db = -55.0;
            }
        }
        let continuous = plan(&a, &b);
        assert_ne!(continuous.strategy, TransitionStrategy::Gapless);
        assert!(continuous.a_mix_start_sec > 231.0, "{continuous:?}");
        assert_eq!(continuous.a_mix_end_sec, a.effective_boundary_sec);
        assert_safe(&continuous, DURATION);

        // The global RMS stayed unchanged; old cached analyses keep their
        // former choice when either absolute envelope is unavailable.
        a.energy_curve_db_10hz.clear();
        assert_eq!(plan(&a, &b).a_mix_start_sec, uninterrupted.a_mix_start_sec);
    }

    #[test]
    fn absolute_energy_interpolation_uses_window_offset_and_rejects_missing_coverage() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        a.energy_curve_db_10hz = vec![-30.0, -10.0, -20.0];
        assert!((energy_curve_db_at(&a, 208.05).unwrap() + 20.0).abs() < 1e-9);
        assert!((energy_curve_db_at(&a, 208.15).unwrap() + 15.0).abs() < 1e-9);
        assert_eq!(energy_curve_db_at(&a, 208.3), Some(-20.0));
        assert_eq!(energy_curve_db_at(&a, 207.9), None);
        assert_eq!(energy_curve_db_at(&a, 208.31), None);
        a.energy_curve_db_10hz[1] = f32::NAN;
        assert_eq!(energy_curve_db_at(&a, 208.05), None);
    }

    #[test]
    fn local_energy_applies_both_replay_gains_and_residual_level_matching() {
        let (mut a, mut b) = pair();
        a.energy_curve_db_10hz = vec![-12.0; 320];
        b.energy_curve_db_10hz = vec![-24.0; 320];
        let mut search = search(&a, &b);
        search.replay_gain_a_db = -2.0;
        search.replay_gain_b_db = 4.0;
        let mut candidate =
            search.candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.2);
        candidate.b_level_match_db = 6.0;
        let matched = search.local_energy_continuity(&candidate).unwrap();
        assert!((matched - 0.35).abs() < 1e-12);
        search.replay_gain_b_db = 0.0;
        assert!(search.local_energy_continuity(&candidate).unwrap() < matched - 0.005);
        search.replay_gain_b_db = 4.0;
        candidate.b_level_match_db = 0.0;
        assert!(search.local_energy_continuity(&candidate).unwrap() < matched - 0.005);
    }

    #[test]
    fn severely_clashing_non_beatmatched_keys_shorten_fades_without_hurting_clean_pairs() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        for style in [AutoMixStyle::Auto, AutoMixStyle::Smooth] {
            for ending in [
                MixEndingKind::Unknown,
                MixEndingKind::RingOut,
                MixEndingKind::FadeOut,
            ] {
                a.ending_kind = ending;
                b.camelot_key = a.camelot_key;
                let harmonious = plan_automix(
                    Some(&a),
                    Some(&b),
                    DURATION,
                    DURATION,
                    AutoMixConfig { style, ..config() },
                    context(),
                );
                assert!((8.0..=11.0).contains(&harmonious.mix_duration_sec));
                for key in [2, 3] {
                    b.camelot_key = CamelotKey::new(key, false);
                    let clashing = plan_automix(
                        Some(&a),
                        Some(&b),
                        DURATION,
                        DURATION,
                        AutoMixConfig { style, ..config() },
                        context(),
                    );
                    assert_ne!(clashing.strategy, TransitionStrategy::Gapless);
                    assert!(!clashing.strategy.is_beatmatched());
                    assert!(
                        clashing.mix_duration_sec < harmonious.mix_duration_sec,
                        "{style:?}/{ending:?}: clean={harmonious:?}, clash={clashing:?}"
                    );
                    assert!(clashing.mix_duration_sec <= 6.5, "{clashing:?}");
                    assert_safe(&clashing, DURATION);
                }
            }
        }
    }

    #[test]
    fn gapless_quality_floor_rejects_unavoidable_continuous_dual_vocals() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.vocal_boundary_sec = a.effective_boundary_sec;
        a.vocal_spans = vec![(a.window_offset_sec, DURATION)];
        b.effective_boundary_sec = 0.0;
        b.vocal_boundary_sec = 0.0;
        b.vocal_spans = vec![(0.0, 32.0)];
        assert_eq!(plan(&a, &b), AutoMixPlan::gapless(DURATION));
    }

    #[test]
    fn gapless_quality_floor_also_rejects_low_total_scores_below_the_vocal_cap() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 2, false);
        a.vocal_boundary_sec = 238.0;
        a.vocal_spans = vec![(236.5, 238.0)];
        b.effective_boundary_sec = 0.0;
        b.vocal_boundary_sec = 0.0;
        b.vocal_spans = vec![(0.0, 32.0)];
        b.active_rms_db = -36.0;
        let search = search(&a, &b);
        let candidate = search.candidate(TransitionStrategy::SmartReverbFade, 233.0, 238.0, 0.0);
        let overlap = compute_vocal_overlap_sec(&a, &b, &candidate, &[], &[]);
        assert!(overlap < MAX_UNRESOLVED_VOCAL_OVERLAP_SEC);
        assert!(search.score(&candidate, overlap, None, false).total() < MIN_AUTOMIX_SCORE);
        assert_eq!(plan(&a, &b), AutoMixPlan::gapless(DURATION));
    }

    #[test]
    fn late_replanning_respects_the_earliest_start_for_beatmatches_and_fades() {
        for (a_bpm, b_bpm) in [(120.0, 124.0), (90.0, 130.0)] {
            let a = segment(SegmentKind::Outro, a_bpm, 8, false);
            let b = segment(SegmentKind::Intro, b_bpm, 8, false);
            let original = plan(&a, &b);
            let earliest = original.a_mix_start_sec + 1.25;
            let late = plan_automix_from_earliest_start(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                config(),
                context(),
                &[],
                &[],
                earliest,
            );
            assert_ne!(late.strategy, TransitionStrategy::Gapless, "{late:?}");
            assert!(late.a_mix_start_sec >= earliest - 1e-6, "{late:?}");
            assert_safe(&late, DURATION);

            for earliest in [a.effective_boundary_sec - 2.0, DURATION + 1.0] {
                let too_late = plan_automix_from_earliest_start(
                    Some(&a),
                    Some(&b),
                    DURATION,
                    DURATION,
                    config(),
                    context(),
                    &[],
                    &[],
                    earliest,
                );
                assert_eq!(too_late, AutoMixPlan::gapless(DURATION));
            }
        }
    }

    #[test]
    fn late_replanning_sanitizes_invalid_start_and_preserves_legacy_entry_points() {
        let (a, b) = pair();
        let original = plan(&a, &b);
        for earliest in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let result = plan_automix_from_earliest_start(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                config(),
                context(),
                &[],
                &[],
                earliest,
            );
            assert_eq!(result, original);
        }
    }

    #[test]
    fn repeated_planning_is_identical_and_does_not_change_analysis() {
        let (a, b) = pair();
        let before = (a.clone(), b.clone());
        let expected = plan(&a, &b);
        for _ in 0..16 {
            assert_eq!(plan(&a, &b), expected);
        }
        assert_eq!((a, b), before);
    }
}
