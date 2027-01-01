//! Pure, deterministic transition planning. No decoding, clocks, or playback state.

use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use crate::audio::automix_types::{
    AutoMixConfig, AutoMixPlan, AutoMixStyle, BeatRollPlan, CamelotKey, HandoffTimelineProfile,
    LoopExtensionPlan, MixEndingKind, SegmentAnalysis, SegmentKind, TransitionStrategy,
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
    harmonic_compatibility_shifted(a, b, 0)
}

fn shifted_chroma(chroma: &[f32; 12], semitones: i8) -> [f32; 12] {
    std::array::from_fn(|i| chroma[(i as i8 - semitones).rem_euclid(12) as usize])
}

fn shifted_key(key: CamelotKey, shift: i8) -> CamelotKey {
    if shift == 0 || !(1..=12).contains(&key.number) {
        key
    } else {
        key.transposed(shift)
    }
}

fn harmonic_compatibility_shifted(a: &SegmentAnalysis, b: &SegmentAnalysis, shift: i8) -> f32 {
    if let (Some(ka), Some(kb)) = (a.camelot_key, b.camelot_key) {
        return CamelotKey::compatibility_score(ka, shifted_key(kb, shift));
    }

    let mut dot = 0.0_f64;
    let mut norm_a = 0.0_f64;
    let mut norm_b = 0.0_f64;
    for (&ca, &cb) in a.chroma.iter().zip(shifted_chroma(&b.chroma, shift).iter()) {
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

/// Prefer the pulse actually present in the overlap to a rounded/window-wide BPM.
/// Sparse, unordered or locally unstable grids retain the conservative estimate.
fn local_overlap_bpm(analysis: &SegmentAnalysis, start_sec: f64, end_sec: f64) -> Option<f32> {
    let fallback = known_bpm(analysis.bpm);
    if !start_sec.is_finite() || !end_sec.is_finite() || end_sec <= start_sec {
        return fallback;
    }
    let beats: Vec<_> = analysis
        .beats_sec
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t >= start_sec - 1.0 && *t <= end_sec + 1.0)
        .collect();
    if beats.len() < 4 || beats.windows(2).any(|pair| pair[1] <= pair[0]) {
        return fallback;
    }
    let median = |values: &mut [f64]| {
        values.sort_by(f64::total_cmp);
        (values[(values.len() - 1) / 2] + values[values.len() / 2]) * 0.5
    };
    let mut intervals: Vec<_> = beats.windows(2).map(|pair| pair[1] - pair[0]).collect();
    let ibi = median(&mut intervals);
    let mut deviations: Vec<_> = intervals.iter().map(|t| (t - ibi).abs()).collect();
    if ibi <= 0.0 || median(&mut deviations) > 0.025 {
        fallback
    } else {
        known_bpm((60.0 / ibi) as f32).or(fallback)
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
        if let Some((b_start_ratio, _)) = local_overlap_bpm(
            a,
            search.a_eff_end - profile.max_outro_entry_sec,
            search.a_eff_end,
        )
        .zip(local_overlap_bpm(
            b,
            search.b_intro_floor,
            search.b_intro_floor + profile.max_mix_duration_sec,
        ))
        .and_then(|(a, b)| best_tempo_match_ratio_for_style(a, b, config.style))
        {
            search.beatmatch_candidates(b_start_ratio);
        }
    }
    // Fades compete with beatmatches, rather than only rescuing a failed snap.
    search.fade_candidates();
    search.loop_extension_candidates();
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
    for target in phrase_boundaries_in(analysis, floor, ceiling)
        .into_iter()
        .chain(targets.iter().copied())
    {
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

fn phrase_boundaries_in(analysis: &SegmentAnalysis, floor: f64, ceiling: f64) -> Vec<f64> {
    let floor = floor.max(analysis.window_offset_sec).max(0.0);
    let ceiling = ceiling.min(analysis.window_offset_sec + analysis.window_duration_sec);
    let mut boundaries: Vec<_> = analysis
        .phrase_boundaries_sec
        .iter()
        .copied()
        .filter(|t| t.is_finite() && *t >= floor && *t <= ceiling)
        .collect();
    boundaries.sort_by(f64::total_cmp);
    boundaries.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    boundaries
}

/// Integrate the actual synchronized log-rate glides once, then reuse the
/// monotone source clock for local harmony, activity, beats and vocal intervals.
/// Simpson integration inside each cell avoids assuming an average deck speed.
struct OverlapTimeline {
    a: [f64; 33],
    b: [f64; 33],
}

impl OverlapTimeline {
    fn new(plan: &AutoMixPlan) -> Self {
        let mut timeline = Self {
            a: [plan.a_mix_start_sec; 33],
            b: [plan.b_start_sec; 33],
        };
        for i in 1..=32 {
            let start = (i - 1) as f64 / 32.0;
            let end = i as f64 / 32.0;
            timeline.a[i] = timeline.a[i - 1] + Self::advance(plan, false, start, end);
            timeline.b[i] = timeline.b[i - 1] + Self::advance(plan, true, start, end);
        }
        timeline
    }

    fn advance(plan: &AutoMixPlan, deck_b: bool, start: f64, end: f64) -> f64 {
        let tempo = |p| {
            if deck_b {
                plan.deck_b_tempo_at(p)
            } else {
                plan.deck_a_tempo_at(p)
            }
        };
        (end - start) * plan.mix_duration_sec / 6.0
            * (tempo(start) + 4.0 * tempo((start + end) * 0.5) + tempo(end))
    }

    fn source_at(&self, plan: &AutoMixPlan, deck_b: bool, p: f64) -> f64 {
        let source = self.unfolded_at(plan, deck_b, p);
        if deck_b {
            source
        } else {
            a_loop_source_at(plan, source)
        }
    }

    fn unfolded_at(&self, plan: &AutoMixPlan, deck_b: bool, p: f64) -> f64 {
        let p = p.clamp(0.0, 1.0);
        let i = ((p * 32.0).floor() as usize).min(32);
        let times = if deck_b { &self.b } else { &self.a };
        times[i] + Self::advance(plan, deck_b, i as f64 / 32.0, p)
    }

    fn progress_at(&self, plan: &AutoMixPlan, deck_b: bool, source_sec: f64) -> f64 {
        let times = if deck_b { &self.b } else { &self.a };
        if source_sec <= times[0] {
            return 0.0;
        }
        if source_sec >= times[32] {
            return 1.0;
        }
        let i = times.partition_point(|&t| t <= source_sec) - 1;
        let (mut low, mut high) = (i as f64 / 32.0, (i + 1) as f64 / 32.0);
        for _ in 0..20 {
            let mid = (low + high) * 0.5;
            if self.unfolded_at(plan, deck_b, mid) < source_sec {
                low = mid;
            } else {
                high = mid;
            }
        }
        (low + high) * 0.5
    }
}

/// The integral remains monotone; feature lookup wraps only the clean source slice.
fn a_loop_source_at(plan: &AutoMixPlan, unfolded: f64) -> f64 {
    let Some(loop_plan) = plan.a_loop_extension else {
        return unfolded;
    };
    let len = loop_plan.loop_end_sec - loop_plan.loop_start_sec;
    if len <= 0.0 || unfolded <= loop_plan.loop_end_sec {
        unfolded
    } else if unfolded >= loop_plan.loop_end_sec + loop_plan.extra_duration_sec() - 1e-7 {
        unfolded - loop_plan.extra_duration_sec()
    } else {
        loop_plan.loop_start_sec + (unfolded - loop_plan.loop_end_sec).rem_euclid(len)
    }
}

fn chroma_cosine(a: &[f32; 12], b: &[f32; 12]) -> Option<f64> {
    let (mut dot, mut norm_a, mut norm_b) = (0.0, 0.0, 0.0);
    for (&a, &b) in a.iter().zip(b) {
        if !a.is_finite() || !b.is_finite() || a < 0.0 || b < 0.0 {
            return None;
        }
        let (a, b) = (f64::from(a), f64::from(b));
        dot += a * b;
        norm_a += a * a;
        norm_b += b * b;
    }
    (norm_a > 1e-12 && norm_b > 1e-12).then(|| (dot / (norm_a * norm_b).sqrt()).clamp(0.0, 1.0))
}

fn local_harmonic_compatibility(
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    plan: &AutoMixPlan,
) -> Option<f32> {
    local_harmonic_compatibility_shifted(a, b, plan, plan.b_pitch_shift_semitones as i8)
}

fn local_harmonic_compatibility_shifted(
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    plan: &AutoMixPlan,
    shift: i8,
) -> Option<f32> {
    if a.bar_chromas.is_empty() || b.bar_chromas.is_empty() {
        return None;
    }
    let timeline = OverlapTimeline::new(plan);
    let mut cuts = vec![0.0, 1.0];
    for (analysis, deck_b, times) in [(a, false, &timeline.a), (b, true, &timeline.b)] {
        let bars = &analysis.bar_chromas;
        let window_end = analysis.window_offset_sec + analysis.window_duration_sec;
        if !analysis.window_offset_sec.is_finite()
            || !window_end.is_finite()
            || bars[0].0 > times[0] + 1e-6
            || times[0] < analysis.window_offset_sec - 1e-6
            || (if !deck_b && plan.a_loop_extension.is_some() {
                plan.a_mix_end_sec
            } else {
                times[32]
            }) > window_end + 1e-6
            || bars
                .iter()
                .any(|(t, _)| !t.is_finite() || *t < analysis.window_offset_sec || *t >= window_end)
            || bars.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        {
            return None;
        }
        cuts.extend(
            bars.iter()
                .filter(|(t, _)| *t > times[0] && *t < times[32])
                .map(|(t, _)| timeline.progress_at(plan, deck_b, *t)),
        );
        if !deck_b {
            if let Some(loop_plan) = plan.a_loop_extension {
                let len = loop_plan.loop_end_sec - loop_plan.loop_start_sec;
                for repeat in 1..=loop_plan.repeat_count {
                    cuts.push(timeline.progress_at(
                        plan,
                        false,
                        loop_plan.loop_end_sec + f64::from(repeat - 1) * len,
                    ));
                    cuts.extend(
                        bars.iter()
                            .filter(|(t, _)| {
                                *t >= loop_plan.loop_start_sec && *t < loop_plan.loop_end_sec
                            })
                            .map(|(t, _)| {
                                timeline.progress_at(plan, false, *t + f64::from(repeat) * len)
                            }),
                    );
                }
            }
        }
    }
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
    let mut similarity = 0.0;
    for pair in cuts.windows(2) {
        let p = (pair[0] + pair[1]) * 0.5;
        let a_time = timeline.source_at(plan, false, p);
        let b_time = timeline.source_at(plan, true, p);
        let a_index = a
            .bar_chromas
            .partition_point(|(t, _)| *t <= a_time)
            .checked_sub(1)?;
        let b_index = b
            .bar_chromas
            .partition_point(|(t, _)| *t <= b_time)
            .checked_sub(1)?;
        // Duration weighting prevents a tiny partial bar from outweighing
        // several seconds of consonant (or dissonant) overlap.
        similarity += chroma_cosine(
            &a.bar_chromas[a_index].1,
            &shifted_chroma(&b.bar_chromas[b_index].1, shift),
        )? * (pair[1] - pair[0]);
    }
    Some(similarity.clamp(0.0, 1.0) as f32)
}

fn blended_harmony(a: &SegmentAnalysis, b: &SegmentAnalysis, local: Option<f32>) -> f32 {
    let global = harmonic_compatibility(a, b);
    local.map_or(global, |local| 0.35 * global + 0.65 * local)
}

fn plan_harmony(
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    plan: &AutoMixPlan,
    local: Option<f32>,
) -> f32 {
    if plan.b_pitch_shift_semitones.abs() < 0.01 {
        return blended_harmony(a, b, local);
    }
    let global = harmonic_compatibility_shifted(a, b, plan.b_pitch_shift_semitones as i8);
    local.map_or(global, |local| 0.35 * global + 0.65 * local)
}

fn activity_at(analysis: &SegmentAnalysis, curve: &[f32], source_sec: f64) -> Option<f64> {
    let relative = source_sec - analysis.window_offset_sec;
    let coverage = (curve.len() as f64 * 0.1).min(analysis.window_duration_sec);
    if curve.is_empty()
        || !relative.is_finite()
        || !coverage.is_finite()
        || relative < -1e-6
        || relative > coverage + 1e-6
    {
        return None;
    }
    let position = (relative * 10.0).clamp(0.0, (curve.len() - 1) as f64);
    let low = position.floor() as usize;
    let high = (low + 1).min(curve.len() - 1);
    let (a, b) = (f64::from(curve[low]), f64::from(curve[high]));
    (a.is_finite() && b.is_finite()).then(|| {
        a.clamp(0.0, 1.0) + (b.clamp(0.0, 1.0) - a.clamp(0.0, 1.0)) * (position - low as f64)
    })
}

fn activity_mean(
    analysis: &SegmentAnalysis,
    curve: &[f32],
    plan: &AutoMixPlan,
    timeline: &OverlapTimeline,
    deck_b: bool,
    range: (f64, f64),
) -> Option<f64> {
    if curve.is_empty() {
        return None;
    }
    let (start, end) = range;
    let steps = (((end - start) * plan.mix_duration_sec * 10.0).ceil() as usize).clamp(1, 240);
    let mut total = 0.0;
    for i in 0..steps {
        let p = start + (end - start) * (i as f64 + 0.5) / steps as f64;
        total += activity_at(analysis, curve, timeline.source_at(plan, deck_b, p))?;
    }
    Some(total / steps as f64)
}

fn resolved_vocal_spans(analysis: &SegmentAnalysis, lyrics: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let spans = if lyrics.is_empty() {
        &analysis.vocal_spans
    } else {
        lyrics
    };
    if !spans.is_empty() {
        return spans
            .iter()
            .copied()
            .filter(|(start, end)| start.is_finite() && end.is_finite() && end > start)
            .collect();
    }
    let mut spans = Vec::new();
    let mut active_start = None;
    for (i, &activity) in analysis.vocal_activity_10hz.iter().enumerate() {
        let t = i as f64 * 0.1;
        let active = activity.is_finite() && activity > 0.55 && t < analysis.window_duration_sec;
        if active {
            active_start.get_or_insert(t);
        } else if let Some(start) = active_start.take() {
            spans.push((
                analysis.window_offset_sec + start,
                analysis.window_offset_sec + t.min(analysis.window_duration_sec),
            ));
        }
    }
    if let Some(start) = active_start {
        spans.push((
            analysis.window_offset_sec + start,
            analysis.window_offset_sec
                + (analysis.vocal_activity_10hz.len() as f64 * 0.1)
                    .min(analysis.window_duration_sec),
        ));
    }
    spans
}

fn first_b_vocal_progress(
    b: &SegmentAnalysis,
    lyrics: &[(f64, f64)],
    plan: &AutoMixPlan,
    timeline: &OverlapTimeline,
) -> Option<f64> {
    let mut spans = resolved_vocal_spans(b, lyrics);
    // A bridge cannot transpose even a short ad-lib missed by the lyric source.
    spans.extend(b.vocal_spans.iter().copied());
    spans.retain(|(start, end)| start.is_finite() && end.is_finite() && end > start);
    if spans.is_empty() && b.vocal_boundary_sec.is_finite() {
        spans.push((b.vocal_boundary_sec, timeline.b[32]));
    }
    spans
        .into_iter()
        .filter_map(|(start, end)| {
            (start.is_finite()
                && end.is_finite()
                && start < end
                && end > timeline.b[0]
                && start < timeline.b[32])
                .then(|| timeline.progress_at(plan, true, start))
        })
        .min_by(f64::total_cmp)
}

fn reset_pitch_bridge(plan: &mut AutoMixPlan) {
    plan.b_pitch_shift_semitones = 0.0;
    plan.b_pitch_hold_ratio = 0.50;
    plan.b_pitch_return_ratio = 0.90;
}

fn arrange_pitch_bridge(
    plan: &mut AutoMixPlan,
    a: &SegmentAnalysis,
    b: &SegmentAnalysis,
    lyrics: &[(f64, f64)],
) {
    reset_pitch_bridge(plan);
    if plan.strategy == TransitionStrategy::Gapless || plan.mix_duration_sec <= 0.0 {
        return;
    }
    let timeline = OverlapTimeline::new(plan);
    let first_vocal = first_b_vocal_progress(b, lyrics, plan, &timeline).unwrap_or(1.0);
    if first_vocal < 0.52 {
        return;
    }
    let keys = a
        .camelot_key
        .zip(b.camelot_key)
        .filter(|(a, b)| (1..=12).contains(&a.number) && (1..=12).contains(&b.number));
    let local = local_harmonic_compatibility_shifted(a, b, plan, 0);
    // Without keys, demand actual local bars rather than guessing from a whole-song profile.
    let conflict = keys.map_or(local.is_some_and(|v| v < 0.55), |(a, b)| {
        a.wheel_distance(b) >= 3
    });
    if !conflict {
        return;
    }
    let has_local = !a.bar_chromas.is_empty() || !b.bar_chromas.is_empty();
    if has_local && local.is_none() {
        return;
    }
    let Some(original) = local
        .map(f64::from)
        .or_else(|| chroma_cosine(&a.chroma, &b.chroma))
    else {
        return;
    };
    let mut best = None;
    for shift in [-1, 1] {
        if keys.is_some_and(|(a, b)| a.wheel_distance(b.transposed(shift)) > 1) {
            continue;
        }
        let shifted = local_harmonic_compatibility_shifted(a, b, plan, shift)
            .map(f64::from)
            .or_else(|| {
                (!has_local)
                    .then(|| chroma_cosine(&a.chroma, &shifted_chroma(&b.chroma, shift)))
                    .flatten()
            });
        let Some(shifted) =
            shifted.filter(|v| *v >= original + 0.12 && (keys.is_some() || *v >= 0.80))
        else {
            continue;
        };
        if best.is_none_or(|(score, _)| shifted > score) {
            best = Some((shifted, shift));
        }
    }
    if let Some((_, shift)) = best {
        plan.b_pitch_shift_semitones = f32::from(shift);
        plan.b_pitch_return_ratio = (first_vocal - 0.04).min(0.90);
        plan.b_pitch_hold_ratio = (plan.b_pitch_return_ratio - 0.22).min(0.50).max(0.0);
    }
}

fn a_vocal_free_range(
    a: &SegmentAnalysis,
    lyrics: &[(f64, f64)],
    plan: &AutoMixPlan,
    timeline: &OverlapTimeline,
    range: (f64, f64),
) -> bool {
    let mut spans = resolved_vocal_spans(a, lyrics);
    spans.extend(a.vocal_spans.iter().copied());
    // Capture must honor activity evidence even when lyrics or proxy spans exist.
    for (i, &activity) in a.vocal_activity_10hz.iter().enumerate() {
        let start = i as f64 * 0.1;
        if activity.is_finite() && activity > 0.55 && start < a.window_duration_sec {
            spans.push((
                a.window_offset_sec + start,
                a.window_offset_sec + (start + 0.1).min(a.window_duration_sec),
            ));
        }
    }
    spans.retain(|(start, end)| start.is_finite() && end.is_finite() && end > start);
    if spans.is_empty() && a.vocal_boundary_sec.is_finite() {
        spans.push((a.window_offset_sec, a.vocal_boundary_sec));
    }
    let start = timeline.unfolded_at(plan, false, range.0);
    let end = timeline.unfolded_at(plan, false, range.1);
    for (s, e) in spans {
        if !s.is_finite() || !e.is_finite() || e <= s {
            continue;
        }
        if s < end && e > start {
            return false;
        }
        if let Some(loop_plan) = plan.a_loop_extension {
            let len = loop_plan.loop_end_sec - loop_plan.loop_start_sec;
            let (s, e) = (
                s.max(loop_plan.loop_start_sec),
                e.min(loop_plan.loop_end_sec),
            );
            if s < e
                && (1..=loop_plan.repeat_count)
                    .any(|r| s + f64::from(r) * len < end && e + f64::from(r) * len > start)
            {
                return false;
            }
        }
    }
    true
}

fn arrange_beat_roll(plan: &mut AutoMixPlan, a: &SegmentAnalysis, lyrics: &[(f64, f64)]) {
    plan.a_beat_roll = None;
    if !plan.strategy.is_beatmatched()
        || a.ending_kind != MixEndingKind::Hard
        || plan.mix_duration_sec < 6.0
    {
        return;
    }
    let timeline = OverlapTimeline::new(plan);
    if !activity_mean(
        a,
        &a.drum_activity_10hz,
        plan,
        &timeline,
        false,
        (0.65, 1.0),
    )
    .is_some_and(|d| d > f64::from(0.55_f32))
    {
        return;
    }
    let Some(bpm) = local_overlap_bpm(a, plan.a_mix_start_sec, plan.a_mix_end_sec) else {
        return;
    };
    let eff_a_bpm = f64::from(bpm) * plan.deck_a_tempo_at(0.82);
    let beat_sec = (60.0 / eff_a_bpm).clamp(0.30, 0.85);
    let end_p = 0.93;
    let target = (end_p - 2.0 * beat_sec / plan.mix_duration_sec).clamp(0.72, 0.84);
    let mut beats: Vec<_> = a
        .beats_sec
        .iter()
        .copied()
        .filter(|t| t.is_finite())
        .collect();
    if let Some(loop_plan) = plan.a_loop_extension {
        let len = loop_plan.loop_end_sec - loop_plan.loop_start_sec;
        for r in 1..=loop_plan.repeat_count {
            beats.extend(
                a.beats_sec
                    .iter()
                    .filter(|t| **t >= loop_plan.loop_start_sec && **t < loop_plan.loop_end_sec)
                    .map(|t| *t + f64::from(r) * len),
            );
        }
    }
    let start_p = beats
        .into_iter()
        .map(|t| timeline.progress_at(plan, false, t))
        .filter(|p| (0.72..=0.84).contains(p))
        .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()));
    if let Some(start_p) = start_p {
        // DSP locks the preceding half-beat; allow 20ms for frame rounding and seams.
        let capture_start_p = (start_p - (0.5 * beat_sec + 0.02) / plan.mix_duration_sec).max(0.0);
        if !a_vocal_free_range(a, lyrics, plan, &timeline, (capture_start_p, end_p)) {
            return;
        }
        plan.a_beat_roll = Some(BeatRollPlan {
            start_p,
            end_p,
            beat_sec,
            subdivisions: 2,
        });
    }
}

fn refresh_loop_window(plan: &mut AutoMixPlan) {
    let Some(loop_plan) = plan.a_loop_extension else {
        return;
    };
    let source_end = plan.a_mix_end_sec.min(loop_plan.loop_end_sec);
    let source_length = source_end - plan.a_mix_start_sec;
    let advance = OverlapTimeline::new(plan).a[32] - plan.a_mix_start_sec;
    if plan.a_mix_start_sec > loop_plan.loop_start_sec + 1e-6
        || (plan.a_mix_end_sec - loop_plan.loop_end_sec).abs() > 1e-6
        || advance <= source_length + 1e-6
        || (advance - source_length - loop_plan.extra_duration_sec()).abs() > 1e-5
    {
        plan.a_loop_extension = None;
        plan.mix_duration_sec = plan.mix_duration_sec.min(source_length.max(0.0));
        plan.a_mix_end_sec = plan.a_mix_start_sec + plan.mix_duration_sec;
        if plan.mix_duration_sec < 2.5 {
            *plan = AutoMixPlan::gapless(plan.a_mix_end_sec);
        }
    }
}

fn vocal_duck_spans(
    spans: &[(f64, f64)],
    plan: &AutoMixPlan,
    timeline: &OverlapTimeline,
) -> Vec<(f32, f32)> {
    if plan.strategy == TransitionStrategy::Gapless || plan.mix_duration_sec <= 0.0 {
        return Vec::new();
    }
    let mut intervals: Vec<_> = spans
        .iter()
        .filter_map(|&(start, end)| {
            if !start.is_finite()
                || !end.is_finite()
                || end <= start
                || end <= timeline.b[0]
                || start >= timeline.b[32]
            {
                return None;
            }
            let start =
                (timeline.progress_at(plan, true, start) - 0.08 / plan.mix_duration_sec).max(0.0);
            let end =
                (timeline.progress_at(plan, true, end) + 0.16 / plan.mix_duration_sec).min(1.0);
            Some((start, end))
        })
        .collect();
    intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::with_capacity(intervals.len());
    for (start, end) in intervals {
        let (start, end) = (start as f32, end as f32);
        if end <= start {
            continue;
        }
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

/// Calibrate only excessive incoming bass; never boost an unknown or quieter band.
pub fn compute_b_low_trim_db(
    raw_low_diff_db: Option<f32>,
    rg_a_db: f32,
    rg_b_db: f32,
    b_level_match_db: f32,
) -> f32 {
    let Some(raw_low_diff_db) = raw_low_diff_db else {
        return 0.0;
    };
    if ![raw_low_diff_db, rg_a_db, rg_b_db, b_level_match_db]
        .iter()
        .all(|value| value.is_finite())
    {
        return 0.0;
    }
    let excess = f64::from(raw_low_diff_db) + f64::from(rg_b_db) + f64::from(b_level_match_db)
        - f64::from(rg_a_db);
    -((excess - 1.5) * 0.75).clamp(0.0, 6.0) as f32
}

pub fn update_plan_replay_gain(plan: &mut AutoMixPlan, rg_a: f32, rg_b: f32) {
    let rg_a_db = 20.0 * rg_a.max(1e-6).log10();
    let rg_b_db = 20.0 * rg_b.max(1e-6).log10();
    if plan.level_match_source_db.is_some() {
        let (gain, release) = level_match_from_raw(
            plan.level_match_source_db,
            plan.level_match_b_peak,
            rg_a_db,
            rg_b_db,
        );
        plan.b_level_match_db = gain;
        plan.b_level_release_sec = release;
    }
    plan.b_low_trim_db = compute_b_low_trim_db(
        plan.low_band_source_diff_db,
        rg_a_db,
        rg_b_db,
        plan.b_level_match_db,
    );
}

/// Reproject arrangement after the execution window, tempo ramp or decoded B
/// cue changes. Keep the finalized loudness match; only arrangement is refreshed.
pub fn refresh_plan_arrangement(
    plan: &mut AutoMixPlan,
    a: Option<&SegmentAnalysis>,
    b: Option<&SegmentAnalysis>,
    b_lyric_spans: &[(f64, f64)],
    ctx: PlanContext,
) {
    refresh_loop_window(plan);
    if plan.strategy == TransitionStrategy::Gapless || plan.mix_duration_sec <= 0.0 {
        reset_pitch_bridge(plan);
        plan.a_loop_extension = None;
        plan.a_beat_roll = None;
        return;
    }
    let pitch_requested = plan.b_pitch_shift_semitones.abs() > 0.01;
    let roll_requested = plan.a_beat_roll.is_some();
    let (Some(a), Some(b)) = (a, b) else {
        reset_pitch_bridge(plan);
        plan.a_beat_roll = None;
        if !b_lyric_spans.is_empty() {
            let timeline = OverlapTimeline::new(plan);
            plan.a_vocal_duck_spans = vocal_duck_spans(b_lyric_spans, plan, &timeline);
            if plan.a_vocal_duck_spans.is_empty() {
                plan.a_vocal_duck_db = 0.0;
            }
        }
        plan.b_low_trim_db = compute_b_low_trim_db(
            plan.low_band_source_diff_db,
            ctx.a_replay_gain_db,
            ctx.b_replay_gain_db,
            plan.b_level_match_db,
        );
        return;
    };
    if pitch_requested {
        arrange_pitch_bridge(plan, a, b, b_lyric_spans);
    }
    let timeline = OverlapTimeline::new(plan);
    let a_mean = |curve: &[f32], range| activity_mean(a, curve, plan, &timeline, false, range);
    let b_mean = |curve: &[f32], range| activity_mean(b, curve, plan, &timeline, true, range);
    let a_bass_tail = a_mean(&a.bass_activity_10hz, (0.55, 1.0));
    let a_drums_tail = a_mean(&a.drum_activity_10hz, (0.65, 1.0));
    let b_bass_head = b_mean(&b.bass_activity_10hz, (0.0, 0.25));
    let b_drums_head = b_mean(&b.drum_activity_10hz, (0.0, 0.25));
    let b_drums_opening = b_mean(
        &b.drum_activity_10hz,
        (0.0, (0.75 / plan.mix_duration_sec).min(0.25)),
    );
    let b_bass_tail = b_mean(&b.bass_activity_10hz, (0.65, 1.0));
    let late_bass = b_bass_head
        .zip(b_bass_tail)
        .is_some_and(|(head, tail)| head < 0.35 && tail > 0.45 && tail - head > 0.25);
    let handoff_profile = if matches!(
        a.ending_kind,
        MixEndingKind::RingOut | MixEndingKind::FadeOut
    ) {
        HandoffTimelineProfile::AmbientBed
    } else if late_bass || a_bass_tail.is_some_and(|bass| bass > 0.65) {
        HandoffTimelineProfile::BassLast
    } else if b_drums_head.is_some_and(|drums| drums > 0.55)
        && b_bass_head.is_some_and(|bass| bass < 0.50)
    {
        HandoffTimelineProfile::DrumFirst
    } else if b_drums_head.is_some_and(|drums| drums < 0.25)
        && b_bass_head.is_some_and(|bass| bass < 0.30)
    {
        HandoffTimelineProfile::AmbientBed
    } else {
        HandoffTimelineProfile::Balanced
    };

    // Derive fresh seeds so repeated refreshes never retain stale progress
    // coordinates or repeatedly narrow/widen an already arranged ramp.
    let mut bass_swap_center = plan.handoff_ratio.clamp(0.35, 0.65);
    let mut bass_swap_width = if plan.strategy.is_beatmatched() {
        known_bpm(b.bpm).map_or(0.18, |bpm| {
            (60.0 / (f64::from(bpm) * plan.b_start_tempo_ratio * plan.mix_duration_sec))
                .clamp(0.05, 0.20)
        })
    } else {
        0.18
    };
    if plan.strategy == TransitionStrategy::BeatmatchBassSwap && !b.bass_activity_10hz.is_empty() {
        let mut best = None;
        for &beat in &b.beats_sec {
            if !beat.is_finite() || beat <= timeline.b[0] || beat >= timeline.b[32] {
                continue;
            }
            let p = timeline.progress_at(plan, true, beat);
            if !(0.38..=0.64).contains(&p) {
                continue;
            }
            let range = (p, (p + 0.18 / plan.mix_duration_sec).min(1.0));
            let Some(bass) = b_mean(&b.bass_activity_10hz, range).filter(|bass| *bass >= 0.35)
            else {
                continue;
            };
            if !activity_at(b, &b.bass_activity_10hz, beat).is_some_and(|bass| bass >= 0.35) {
                continue;
            }
            let drums = b_mean(&b.drum_activity_10hz, range).unwrap_or(0.5);
            let score = bass + 0.15 * drums - 0.25 * (p - 0.5).abs();
            if best.is_none_or(|(best_score, _)| score > best_score) {
                best = Some((score, p));
            }
        }
        if let Some((_, center)) = best {
            bass_swap_center = center;
        }
        let range = (
            (bass_swap_center - 0.06).max(0.0),
            (bass_swap_center + 0.10).min(1.0),
        );
        if let Some((a_bass, b_bass)) =
            a_mean(&a.bass_activity_10hz, range).zip(b_mean(&b.bass_activity_10hz, range))
        {
            let dense = a_bass > 0.55
                && b_bass > 0.55
                && a_mean(&a.drum_activity_10hz, range).is_some_and(|d| d > 0.50)
                && b_mean(&b.drum_activity_10hz, range).is_some_and(|d| d > 0.50);
            bass_swap_width = if dense {
                (bass_swap_width * 0.65).clamp(0.045, 0.095)
            } else {
                (bass_swap_width * 1.15).clamp(0.10, 0.16)
            };
        }
    }
    plan.handoff_profile = handoff_profile;
    plan.bass_swap_center = bass_swap_center;
    plan.bass_swap_width = bass_swap_width;

    let b_vocals = resolved_vocal_spans(b, b_lyric_spans);
    plan.a_vocal_duck_spans = vocal_duck_spans(&b_vocals, plan, &timeline);
    plan.a_vocal_duck_db = if plan.a_vocal_duck_spans.is_empty() {
        0.0
    } else {
        let harmony = plan_harmony(a, b, plan, local_harmonic_compatibility(a, b, plan));
        let distance = a
            .camelot_key
            .zip(b.camelot_key)
            .map(|(a, b)| a.wheel_distance(shifted_key(b, plan.b_pitch_shift_semitones as i8)));
        if harmony < 0.5 || distance.is_some_and(|d| d >= 3) {
            -8.0
        } else if harmony >= 0.8 && distance.is_none_or(|d| d <= 1) {
            -4.5
        } else {
            -6.5
        }
    };
    plan.echo_feedback = a_drums_tail.map_or(0.36, |density| {
        let decay_bonus = if matches!(
            a.ending_kind,
            MixEndingKind::RingOut | MixEndingKind::FadeOut
        ) {
            0.02
        } else {
            0.0
        };
        (0.43 - 0.17 * density + decay_bonus).clamp(0.24, 0.44) as f32
    });
    let immediate_vocal = plan
        .a_vocal_duck_spans
        .first()
        .is_some_and(|&(start, _)| f64::from(start) * plan.mix_duration_sec <= 0.65);
    plan.b_spatial_entry = if b_drums_head
        .zip(b_drums_opening)
        .is_some_and(|(head, opening)| head.max(opening) <= 0.62)
        && !immediate_vocal
    {
        match plan.strategy {
            TransitionStrategy::SmoothEnergyFade => 0.50,
            TransitionStrategy::SmartReverbFade => 0.60,
            TransitionStrategy::SmartEchoFade => 0.45,
            TransitionStrategy::BeatmatchFilterSweep => 0.32,
            _ => 0.0,
        }
    } else {
        0.0
    };
    plan.low_band_source_diff_db = (a.low_band_rms_db.is_finite()
        && b.low_band_rms_db.is_finite()
        && a.low_band_rms_db > -55.0
        && b.low_band_rms_db > -55.0)
        .then_some(b.low_band_rms_db - a.low_band_rms_db);
    plan.b_low_trim_db = compute_b_low_trim_db(
        plan.low_band_source_diff_db,
        ctx.a_replay_gain_db,
        ctx.b_replay_gain_db,
        plan.b_level_match_db,
    );
    if roll_requested {
        // Window or tempo changes must recheck the complete pre-roll capture, too.
        arrange_beat_roll(plan, a, &[]);
    }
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
            handoff_profile: HandoffTimelineProfile::Balanced,
            a_vocal_duck_spans: Vec::new(),
            a_vocal_duck_db: 0.0,
            b_spatial_entry: 0.0,
            b_low_trim_db: 0.0,
            low_band_source_diff_db: None,
            echo_feedback: 0.36,
            b_pitch_shift_semitones: 0.0,
            b_pitch_hold_ratio: 0.50,
            b_pitch_return_ratio: 0.90,
            a_loop_extension: None,
            a_beat_roll: None,
        }
    }

    fn arrange(&self, plan: &mut AutoMixPlan) {
        if self.style != AutoMixStyle::Smooth {
            arrange_pitch_bridge(plan, self.a, self.b, self.b_lyric_spans);
        } else {
            reset_pitch_bridge(plan);
        }
        if self.style == AutoMixStyle::Dj {
            arrange_beat_roll(plan, self.a, self.a_lyric_spans);
        } else {
            plan.a_beat_roll = None;
        }
        refresh_plan_arrangement(
            plan,
            Some(self.a),
            Some(self.b),
            self.b_lyric_spans,
            PlanContext {
                a_replay_gain_db: self.replay_gain_a_db,
                b_replay_gain_db: self.replay_gain_b_db,
                ..PlanContext::default()
            },
        );
    }

    fn max_tail_trim(&self) -> f64 {
        match self.style {
            AutoMixStyle::Smooth => 0.5,
            AutoMixStyle::Auto => 8.0,
            AutoMixStyle::Dj => 12.0,
        }
    }

    fn consider(&mut self, mut plan: AutoMixPlan, phrase_beats: Option<u8>, octave_match: bool) {
        let b_end = OverlapTimeline::new(&plan).b[32];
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
        if self.style != AutoMixStyle::Smooth {
            arrange_pitch_bridge(&mut plan, self.a, self.b, self.b_lyric_spans);
        }
        let score = self
            .score(&plan, vocal_overlap, phrase_beats, octave_match)
            .total();
        if score.is_finite() && self.best.as_ref().is_none_or(|(best, _)| score > *best) {
            self.arrange(&mut plan);
            if plan_is_safe(&plan, self.duration_a) {
                self.best = Some((score, plan));
            }
        }
    }

    fn beatmatch_candidates(&mut self, b_start_ratio: f64) {
        let seed_bpm = local_overlap_bpm(
            self.b,
            self.b_intro_floor,
            self.b_intro_floor + self.profile.max_mix_duration_sec,
        )
        .unwrap_or(self.b.bpm);
        let beat_sec = 60.0 / (f64::from(seed_bpm) * b_start_ratio);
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
        for a_start in a_cues {
            for &b_start in &b_cues {
                let Some((local_a, local_b)) = local_overlap_bpm(self.a, a_start, self.a_eff_end)
                    .zip(local_overlap_bpm(self.b, b_start, b_start + max_dur))
                else {
                    continue;
                };
                let Some((local_ratio, _)) =
                    best_tempo_match_ratio_for_style(local_a, local_b, self.style)
                else {
                    continue;
                };
                let local_beat_sec = 60.0 / (f64::from(local_b) * local_ratio);
                for &phrase_beats in self.profile.phrase_beats {
                    let a_end = (a_start
                        + (f64::from(phrase_beats) * local_beat_sec).clamp(4.0, max_dur))
                    .min(self.a_eff_end);
                    for strategy in [
                        TransitionStrategy::BeatmatchBassSwap,
                        TransitionStrategy::BeatmatchFilterSweep,
                    ] {
                        let mut plan = self.candidate(strategy, a_start, a_end, b_start);
                        if plan.mix_duration_sec < 3.5 {
                            continue;
                        }
                        let Some(octave_match) = self.configure_beatmatch_tempo(&mut plan) else {
                            continue;
                        };
                        plan.handoff_ratio = downbeats(self.a)
                            .map(|beat| (beat - a_start) / plan.mix_duration_sec)
                            .filter(|p| (0.38..=0.62).contains(p))
                            .min_by(|x, y| (x - 0.5).abs().total_cmp(&(y - 0.5).abs()))
                            .unwrap_or(0.5);
                        plan.bass_swap_center = plan.handoff_ratio;
                        plan.bass_swap_width =
                            (local_beat_sec / plan.mix_duration_sec).clamp(0.05, 0.20);
                        self.consider(plan, Some(phrase_beats), octave_match);
                    }
                }
            }
        }
    }

    fn configure_beatmatch_tempo(&self, plan: &mut AutoMixPlan) -> Option<bool> {
        let a_bpm = local_overlap_bpm(self.a, plan.a_mix_start_sec, plan.a_mix_end_sec)?;
        let mut b_bpm = self.b.bpm;
        for _ in 0..3 {
            let b_end = OverlapTimeline::new(plan).b[32];
            b_bpm = local_overlap_bpm(self.b, plan.b_start_sec, b_end)?;
            let (ratio, _) = best_tempo_match_ratio_for_style(a_bpm, b_bpm, self.style)?;
            plan.b_start_tempo_ratio = ratio;
            // A loop's extra source seconds are consumed at the actual glide speed.
            let source_length = plan.a_mix_end_sec - plan.a_mix_start_sec
                + plan
                    .a_loop_extension
                    .map_or(0.0, |l| l.extra_duration_sec());
            for _ in 0..12 {
                let (a_end, b_end, post) = plan_tempo_glide_for_limit(
                    ratio,
                    plan.mix_duration_sec,
                    self.profile.max_stretch,
                );
                plan.a_end_tempo_ratio = a_end;
                plan.b_end_tempo_ratio = b_end;
                plan.b_post_glide_sec = post;
                if plan.a_loop_extension.is_none() {
                    break;
                }
                let advance = OverlapTimeline::new(plan).a[32] - plan.a_mix_start_sec;
                let duration = plan.mix_duration_sec * source_length / advance;
                if (duration - plan.mix_duration_sec).abs() < 1e-10 {
                    break;
                }
                plan.mix_duration_sec = duration;
            }
        }
        plan.a_bpm = Some(a_bpm);
        plan.b_bpm = Some(b_bpm);
        Some((f64::from(a_bpm) / f64::from(b_bpm) - plan.b_start_tempo_ratio).abs() > 1e-6)
    }

    fn loop_extension_candidates(&mut self) {
        if self.style == AutoMixStyle::Smooth {
            return;
        }
        let last_vocal = self.a_last_vocal_end();
        let earliest = (self.a_eff_end - self.profile.max_outro_entry_sec)
            .max(self.duration_a * 0.5)
            .max(self.min_a_mix_start_sec);
        let clean_runway = self.a_eff_end - last_vocal.max(earliest);
        if self.a_eff_end - last_vocal >= 7.0
            && !(self.a.ending_kind == MixEndingKind::Hard && clean_runway < 7.0)
        {
            return;
        }
        let beats_allowed = self.a.bpm_confidence.is_finite()
            && self.b.bpm_confidence.is_finite()
            && self.a.bpm_confidence >= MIN_BPM_CONFIDENCE
            && self.b.bpm_confidence >= MIN_BPM_CONFIDENCE
            && has_usable_beat_grid(self.a, self.duration_a)
            && has_usable_beat_grid(self.b, self.duration_b)
            && permits_beatmatching(self.a, self.duration_a)
            && permits_beatmatching(self.b, self.duration_b);
        let mut protected = resolved_vocal_spans(self.a, self.a_lyric_spans);
        protected.extend(self.a.vocal_spans.iter().copied());
        protected.extend(self.a_lyric_spans.iter().copied());
        let units: Vec<_> = self
            .a
            .loop_units
            .iter()
            .copied()
            .filter(|unit| {
                let len = unit.end_sec - unit.start_sec;
                unit.start_sec.is_finite()
                    && unit.end_sec.is_finite()
                    && unit.confidence.is_finite()
                    && unit.confidence >= 0.55
                    && (1.2..=5.0).contains(&len)
                    && unit.start_sec >= last_vocal
                    && unit.start_sec >= earliest
                    && unit.end_sec <= self.a_eff_end
                    && !protected.iter().any(|&(s, e)| {
                        s.is_finite() && e.is_finite() && s < unit.end_sec && e > unit.start_sec
                    })
            })
            .collect();
        let entries = self.b_entries();
        let b_cues = cue_candidates(
            self.b,
            (self.b_intro_floor - 0.15).max(0.0),
            self.b_safe_intro_cap(),
            6,
            &entries,
        );
        for unit in units {
            let mut starts = cue_candidates(
                self.a,
                earliest.max(last_vocal),
                unit.start_sec,
                5,
                &[last_vocal, unit.start_sec],
            );
            if starts.iter().all(|s| (*s - unit.start_sec).abs() > 1e-6) {
                starts.push(unit.start_sec);
            }
            for repeats in 1..=2 {
                let extension = LoopExtensionPlan {
                    loop_start_sec: unit.start_sec,
                    loop_end_sec: unit.end_sec,
                    repeat_count: repeats,
                    crossfade_ms: 16.0,
                };
                if extension.extra_duration_sec() > 8.0 {
                    continue;
                }
                for &a_start in &starts {
                    for strategy in [
                        TransitionStrategy::BeatmatchBassSwap,
                        TransitionStrategy::BeatmatchFilterSweep,
                        TransitionStrategy::SmartReverbFade,
                        TransitionStrategy::SmoothEnergyFade,
                    ] {
                        let beatmatched = strategy.is_beatmatched();
                        if beatmatched
                            && (!beats_allowed
                                || !downbeats(self.a).any(|beat| (beat - a_start).abs() < 1e-6))
                        {
                            continue;
                        }
                        for &b_start in if beatmatched { &b_cues } else { &entries } {
                            let mut plan = self.candidate(strategy, a_start, unit.end_sec, b_start);
                            plan.a_loop_extension = Some(extension);
                            plan.mix_duration_sec += extension.extra_duration_sec();
                            let octave = if beatmatched {
                                let Some(octave) = self.configure_beatmatch_tempo(&mut plan) else {
                                    continue;
                                };
                                octave
                            } else {
                                false
                            };
                            if plan.mix_duration_sec < 4.5 {
                                continue;
                            }
                            self.consider(plan, None, octave);
                        }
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
        for boundary in phrase_boundaries_in(self.b, self.b_intro_floor, cap) {
            push_unique(&mut entries, boundary);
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
                for boundary in phrase_boundaries_in(self.a, earliest_start, self.a_eff_end) {
                    for start in [boundary, boundary - duration] {
                        if start >= earliest_start
                            && start + min_duration <= self.a_eff_end + 1e-6
                            && start + duration >= self.a_eff_end - self.max_tail_trim() - 1e-6
                            && a_starts.iter().all(|&s| (s - start).abs() > 0.05)
                        {
                            a_starts.push(start);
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

    fn preferred_duration(&self, plan: &AutoMixPlan, harmony: f32) -> f64 {
        if plan.strategy.is_beatmatched() {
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
            return (beats * 60.0
                / (f64::from(plan.b_bpm.unwrap_or(self.b.bpm)) * plan.b_start_tempo_ratio))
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
            let a_db = energy_curve_db_at(self.a, a_loop_source_at(plan, a_source_sec))?
                + f64::from(self.replay_gain_a_db);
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
        let local_harmony = local_harmonic_compatibility(self.a, self.b, plan);
        let harmony = plan_harmony(self.a, self.b, plan, local_harmony);
        let effective_b_key = self
            .b
            .camelot_key
            .map(|key| shifted_key(key, plan.b_pitch_shift_semitones as i8));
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
            && if local_harmony.is_some() {
                harmony < 0.5
            } else {
                self.a
                    .camelot_key
                    .zip(effective_b_key)
                    .is_some_and(|(a, b)| a.wheel_distance(b) >= 3)
            };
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
                * (plan.mix_duration_sec - self.preferred_duration(plan, harmony)).abs(),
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
            if local_harmony.is_some() {
                let distance_cost = ((0.9 - f64::from(harmony)) * 6.0).clamp(0.0, 5.0);
                score.harmonic_clash =
                    -(0.03 * distance_cost * plan.mix_duration_sec * weight).min(4.0);
                let threshold = if self.style == AutoMixStyle::Dj {
                    0.25
                } else {
                    0.55
                };
                if weight == 1.0 && harmony < threshold {
                    score.harmonic_clash -= 1.0;
                }
            } else if let (Some(ka), Some(kb)) = (self.a.camelot_key, effective_b_key) {
                let distance = ka.wheel_distance(kb);
                if distance > 1 {
                    score.harmonic_clash =
                        -(0.03 * f64::from(distance - 1) * plan.mix_duration_sec * weight).min(4.0);
                }
            } else {
                // Retain a conservative chroma fallback when no key was detected.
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
                let phrase_sec = f64::from(beats) * 60.0
                    / (f64::from(plan.b_bpm.unwrap_or(self.b.bpm)) * plan.b_start_tempo_ratio);
                if beats >= 12 && (plan.mix_duration_sec - phrase_sec).abs() < 1e-9 {
                    score.phrase_fit = 0.4;
                }
            }
        } else {
            let distance_cost = if local_harmony.is_some() {
                (harmony < 0.5).then_some(f64::from(1.0 - harmony) * 5.0)
            } else {
                self.a.camelot_key.zip(effective_b_key).and_then(|(a, b)| {
                    let distance = a.wheel_distance(b);
                    (distance >= 3).then_some(f64::from(distance.saturating_sub(1)))
                })
            };
            if let Some(distance_cost) = distance_cost {
                // Fade EQ/tails reduce simultaneous dry-key audibility compared
                // with a bass swap, but a long dissonant overlap still costs.
                let audibility_weight = match plan.strategy {
                    TransitionStrategy::SmartReverbFade => 0.40,
                    TransitionStrategy::SmartEchoFade => 0.35,
                    TransitionStrategy::SmoothEnergyFade => 0.45,
                    _ => 0.0,
                };
                score.harmonic_clash =
                    -(0.03 * distance_cost * plan.mix_duration_sec * audibility_weight).min(1.6);
            }
        }
        if !self.a.phrase_boundaries_sec.is_empty() || !self.b.phrase_boundaries_sec.is_empty() {
            let timeline = OverlapTimeline::new(plan);
            for (analysis, times) in [
                (self.a, [plan.a_mix_start_sec, plan.a_mix_end_sec]),
                (self.b, [plan.b_start_sec, timeline.b[32]]),
            ] {
                for time in times {
                    if !phrase_boundaries_in(analysis, time - 0.35, time + 0.35).is_empty() {
                        score.phrase_fit += 0.14;
                    }
                }
            }
        }
        if !self.a.drum_activity_10hz.is_empty() || !self.b.bass_activity_10hz.is_empty() {
            let timeline = OverlapTimeline::new(plan);
            if matches!(
                plan.strategy,
                TransitionStrategy::SmartEchoFade | TransitionStrategy::SmartReverbFade
            ) {
                if let Some(density) = activity_mean(
                    self.a,
                    &self.a.drum_activity_10hz,
                    plan,
                    &timeline,
                    false,
                    (0.65, 1.0),
                ) {
                    score.ending_match -= ((density - 0.62) / 0.38).clamp(0.0, 1.0) * 0.65;
                }
            }
            if plan.strategy == TransitionStrategy::BeatmatchBassSwap
                && activity_mean(
                    self.b,
                    &self.b.bass_activity_10hz,
                    plan,
                    &timeline,
                    true,
                    (0.38, 0.64),
                )
                .is_some_and(|bass| bass < 0.25)
            {
                // Prefer a filtered handoff when the entire legal swap window
                // has no incoming bass; moving the swap cannot create a bassline.
                score.strategy_prior -= 0.8;
            }
        }
        if plan.b_pitch_shift_semitones.abs() > 0.01 {
            score.harmonic_clash -= 0.22;
        }
        if let Some(loop_plan) = plan.a_loop_extension {
            score.duration_fit -= 0.35 * f64::from(loop_plan.repeat_count);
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
            plan.b_pitch_hold_ratio,
            plan.b_pitch_return_ratio,
        ]
        .iter()
        .all(|value| value.is_finite())
        && plan.b_level_match_db.is_finite()
        && plan.a_vocal_duck_db.is_finite()
        && plan.b_spatial_entry.is_finite()
        && plan.b_low_trim_db.is_finite()
        && plan.echo_feedback.is_finite()
        && plan.b_pitch_shift_semitones.is_finite()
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
        && (-8.5..=0.0).contains(&plan.a_vocal_duck_db)
        && (0.0..=0.70).contains(&plan.b_spatial_entry)
        && (-6.0..=0.0).contains(&plan.b_low_trim_db)
        && (0.24..=0.44).contains(&plan.echo_feedback)
        && (-1.0..=1.0).contains(&plan.b_pitch_shift_semitones)
        && (0.0..=0.95).contains(&plan.b_pitch_hold_ratio)
        && (plan.b_pitch_hold_ratio..=0.90).contains(&plan.b_pitch_return_ratio)
        && (plan.b_pitch_shift_semitones.abs() < 0.01
            || (plan.strategy != TransitionStrategy::Gapless
                && plan.b_pitch_return_ratio - plan.b_pitch_hold_ratio >= 0.18 - 1e-9))
        && plan.a_beat_roll.is_none_or(|roll| {
            plan.strategy.is_beatmatched()
                && plan.mix_duration_sec >= 6.0
                && roll.start_p.is_finite()
                && roll.end_p.is_finite()
                && roll.beat_sec.is_finite()
                && (0.70..roll.end_p).contains(&roll.start_p)
                && roll.end_p <= 0.96
                && (0.30..=0.85).contains(&roll.beat_sec)
                && (1..=2).contains(&roll.subdivisions)
        })
        && plan.a_loop_extension.is_none_or(|loop_plan| {
            let len = loop_plan.loop_end_sec - loop_plan.loop_start_sec;
            plan.strategy != TransitionStrategy::Gapless
                && loop_plan.loop_start_sec.is_finite()
                && loop_plan.loop_end_sec.is_finite()
                && loop_plan.crossfade_ms.is_finite()
                && (1..=2).contains(&loop_plan.repeat_count)
                && (1.2..=5.0).contains(&len)
                && loop_plan.extra_duration_sec() <= 8.0
                && loop_plan.loop_start_sec >= plan.a_mix_start_sec
                && loop_plan.loop_end_sec <= duration_a
                && (loop_plan.loop_end_sec - plan.a_mix_end_sec).abs() < 1e-6
                && (10.0..=25.0).contains(&loop_plan.crossfade_ms)
                && ((OverlapTimeline::new(plan).a[32] - plan.a_mix_start_sec)
                    - (plan.a_mix_end_sec - plan.a_mix_start_sec + loop_plan.extra_duration_sec()))
                .abs()
                    < 1e-5
        })
        && plan.a_vocal_duck_spans.iter().all(|&(start, end)| {
            start.is_finite() && end.is_finite() && start >= 0.0 && start < end && end <= 1.0
        })
        && plan
            .a_vocal_duck_spans
            .windows(2)
            .all(|pair| pair[0].1 < pair[1].0)
        && (plan.strategy == TransitionStrategy::Gapless
            || ((2.5..=MAX_MIX_DURATION_SEC).contains(&plan.mix_duration_sec)
                && plan.a_mix_start_sec >= 0.0
                && plan.a_mix_start_sec < plan.a_mix_end_sec
                && plan.a_mix_end_sec <= duration_a
                && (plan.a_loop_extension.is_some()
                    || (plan.mix_duration_sec - (plan.a_mix_end_sec - plan.a_mix_start_sec))
                        .abs()
                        < 1e-6)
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
            bar_chromas: Vec::new(),
            drum_activity_10hz: Vec::new(),
            bass_activity_10hz: Vec::new(),
            vocal_activity_10hz: Vec::new(),
            low_band_rms_db: -70.0,
            phrase_boundaries_sec: Vec::new(),
            loop_units: Vec::new(),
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
        assert!((-8.5..=0.0).contains(&plan.a_vocal_duck_db));
        assert!((0.0..=0.70).contains(&plan.b_spatial_entry));
        assert!((-6.0..=0.0).contains(&plan.b_low_trim_db));
        assert!((0.24..=0.44).contains(&plan.echo_feedback));
        for &(start, end) in &plan.a_vocal_duck_spans {
            assert!(start.is_finite() && end.is_finite());
            assert!(0.0 <= start && start < end && end <= 1.0);
        }
        assert!(plan
            .a_vocal_duck_spans
            .windows(2)
            .all(|pair| pair[0].1 < pair[1].0));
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
            if let Some(loop_plan) = plan.a_loop_extension {
                let source_length =
                    plan.a_mix_end_sec - plan.a_mix_start_sec + loop_plan.extra_duration_sec();
                assert!(
                    (reference_source_time(plan, false, 1.0)
                        - plan.a_mix_start_sec
                        - source_length)
                        .abs()
                        < 1e-5
                );
                assert!((1..=2).contains(&loop_plan.repeat_count));
                assert!(loop_plan.loop_start_sec >= plan.a_mix_start_sec);
                assert_eq!(loop_plan.loop_end_sec, plan.a_mix_end_sec);
            } else {
                assert!(
                    (plan.mix_duration_sec - (plan.a_mix_end_sec - plan.a_mix_start_sec)).abs()
                        < 1e-9
                );
            }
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

    fn pitch(index: usize) -> [f32; 12] {
        let mut chroma = [0.0; 12];
        chroma[index] = 1.0;
        chroma
    }

    // Independent fine midpoint integration checks both source clocks and
    // their inversions without deriving expected timestamps from the planner.
    fn reference_source_time(plan: &AutoMixPlan, deck_b: bool, p: f64) -> f64 {
        let steps = 4096;
        let source = if deck_b {
            plan.b_start_sec
        } else {
            plan.a_mix_start_sec
        };
        source
            + (0..steps)
                .map(|i| {
                    let p_mid = p * (i as f64 + 0.5) / steps as f64;
                    if deck_b {
                        plan.deck_b_tempo_at(p_mid)
                    } else {
                        plan.deck_a_tempo_at(p_mid)
                    }
                })
                .sum::<f64>()
                * p
                * plan.mix_duration_sec
                / steps as f64
    }

    #[test]
    fn local_chroma_follows_modulations_on_both_integrated_source_clocks() {
        let (mut a, mut b) = pair();
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 224.0, 238.0, 2.0);
        candidate.b_start_tempo_ratio = 0.95;
        candidate.a_end_tempo_ratio = 1.0 / 0.95;
        candidate.b_end_tempo_ratio = 1.0;
        a.bar_chromas = vec![
            (208.0, pitch(0)),
            (reference_source_time(&candidate, false, 0.47), pitch(7)),
        ];
        b.bar_chromas = vec![
            (0.0, pitch(0)),
            (reference_source_time(&candidate, true, 0.47), pitch(7)),
        ];
        assert!((local_harmonic_compatibility(&a, &b, &candidate).unwrap() - 1.0).abs() < 1e-6);
        b.bar_chromas[1].0 = reference_source_time(&candidate, true, 0.70);
        let similarity = local_harmonic_compatibility(&a, &b, &candidate).unwrap();
        assert!((similarity - 0.77).abs() < 1e-6, "{similarity}");
        let timeline = OverlapTimeline::new(&candidate);
        for deck_b in [false, true] {
            for p in [0.0, 0.13, 0.5, 0.81, 1.0] {
                let source = reference_source_time(&candidate, deck_b, p);
                assert!((timeline.source_at(&candidate, deck_b, p) - source).abs() < 1e-7);
                assert!((timeline.progress_at(&candidate, deck_b, source) - p).abs() < 1e-7);
            }
        }
    }

    #[test]
    fn local_modulation_shortens_fades_even_when_global_keys_match() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        a.bar_chromas = vec![(208.0, pitch(0))];
        b.bar_chromas = vec![(0.0, pitch(0))];
        let clean = plan(&a, &b);
        assert!(clean.mix_duration_sec >= 8.0);
        b.bar_chromas[0].1 = pitch(6);
        assert_eq!(harmonic_compatibility(&a, &b), 1.0);
        let clash = plan(&a, &b);
        assert_ne!(clash.strategy, TransitionStrategy::Gapless);
        assert!(clash.mix_duration_sec < clean.mix_duration_sec, "{clash:?}");
        assert!(clash.mix_duration_sec <= 6.5, "{clash:?}");
        assert_safe(&clash, DURATION);
    }

    #[test]
    fn locally_matching_bars_reduce_global_key_clash_cost() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 2, false);
        let candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
        let global_cost = search(&a, &b)
            .score(&candidate, 0.0, None, false)
            .harmonic_clash;
        a.bar_chromas = vec![(208.0, pitch(0))];
        b.bar_chromas = vec![(0.0, pitch(0))];
        let local_cost = search(&a, &b)
            .score(&candidate, 0.0, None, false)
            .harmonic_clash;
        assert!(local_cost > global_cost, "{local_cost} <= {global_cost}");
    }

    #[test]
    fn uncovered_or_invalid_local_chromas_preserve_legacy_plan() {
        let (a, b) = pair();
        let legacy = plan(&a, &b);
        for case in 0..6 {
            let (mut a, mut b) = (a.clone(), b.clone());
            a.bar_chromas = vec![(208.0, pitch(0))];
            b.bar_chromas = vec![(0.0, pitch(6))];
            match case {
                0 => b.bar_chromas[0].0 = 31.0,
                1 => b.bar_chromas[0].0 = f64::NAN,
                2 => a.bar_chromas[0].1 = [0.0; 12],
                3 => a.bar_chromas[0].1[0] = f32::NAN,
                4 => b.bar_chromas.push((0.0, pitch(1))),
                _ => a.bar_chromas.clear(),
            }
            assert_eq!(plan(&a, &b), legacy, "case {case}");
        }
    }

    #[test]
    fn phrase_boundaries_add_fade_cues_and_reward_aligned_entries() {
        let mut a = segment(SegmentKind::Outro, 90.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 130.0, 8, false);
        let legacy = plan(&a, &b);
        let a_phrase = legacy.a_mix_start_sec + 0.6;
        let b_phrase = legacy.b_start_sec + 0.6;
        a.phrase_boundaries_sec = vec![a_phrase];
        b.phrase_boundaries_sec = vec![b_phrase];
        let aligned = plan(&a, &b);
        assert!(
            (aligned.a_mix_start_sec - a_phrase).abs() < 1e-6,
            "{aligned:?}"
        );
        assert!((aligned.b_start_sec - b_phrase).abs() < 1e-6, "{aligned:?}");
        assert_eq!(aligned.a_mix_end_sec, a.effective_boundary_sec);
        assert_safe(&aligned, DURATION);
        let search = search(&a, &b);
        assert!(search.score(&aligned, 0.0, None, false).phrase_fit >= 0.28 - 1e-9);
    }

    #[test]
    fn phrase_targets_keep_downbeats_late_start_tail_and_vocal_guards() {
        let (mut a, mut b) = pair();
        a.phrase_boundaries_sec = vec![f64::NAN, -1.0, 210.0, 228.3, 232.1, 234.0, 237.0, 245.0];
        b.phrase_boundaries_sec = vec![-1.0, 0.1, 4.1, 19.0, 21.0, f64::INFINITY];
        let earliest = 233.1;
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
        assert_ne!(result.strategy, TransitionStrategy::Gapless);
        assert!(result.a_mix_start_sec >= earliest);
        assert!(a.effective_boundary_sec - result.a_mix_end_sec <= 8.0);
        assert!(result.b_start_sec <= search(&a, &b).b_safe_intro_cap());
        if result.strategy.is_beatmatched() {
            assert_downbeat(&a, result.a_mix_start_sec);
            assert_downbeat(&b, result.b_start_sec);
        }
        assert_safe(&result, DURATION);
        a.vocal_spans = vec![(208.0, DURATION)];
        a.vocal_boundary_sec = 238.0;
        b.vocal_spans = vec![(0.0, 32.0)];
        b.vocal_boundary_sec = 0.0;
        assert_eq!(plan(&a, &b), AutoMixPlan::gapless(DURATION));
    }

    #[test]
    fn bass_swap_waits_for_an_active_incoming_beat_on_the_true_source_clock() {
        let (mut a, mut b) = pair();
        a.bass_activity_10hz = vec![0.9; 320];
        a.drum_activity_10hz = vec![0.9; 320];
        b.drum_activity_10hz = vec![0.9; 320];
        b.bass_activity_10hz = (0..320).map(|i| if i < 64 { 0.0 } else { 0.9 }).collect();
        let search = search(&a, &b);
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
        candidate.b_start_tempo_ratio = 120.0 / 124.0;
        candidate.a_end_tempo_ratio = 124.0 / 120.0;
        search.arrange(&mut candidate);
        let source = reference_source_time(&candidate, true, candidate.bass_swap_center);
        assert!((0.38..=0.64).contains(&candidate.bass_swap_center));
        assert!(source >= 6.4, "{candidate:?}");
        assert!(b.beats_sec.iter().any(|beat| (beat - source).abs() < 1e-6));
        assert!((0.045..=0.095).contains(&candidate.bass_swap_width));
        assert_eq!(candidate.handoff_profile, HandoffTimelineProfile::BassLast);
        assert_safe(&candidate, DURATION);
    }

    #[test]
    fn activity_selects_sparse_width_and_all_four_handoff_profiles() {
        for (a_bass, b_bass, b_drums, ending, expected) in [
            (
                0.3,
                0.4,
                0.8,
                MixEndingKind::Unknown,
                HandoffTimelineProfile::DrumFirst,
            ),
            (
                0.8,
                0.7,
                0.8,
                MixEndingKind::Unknown,
                HandoffTimelineProfile::BassLast,
            ),
            (
                0.3,
                0.1,
                0.1,
                MixEndingKind::Unknown,
                HandoffTimelineProfile::AmbientBed,
            ),
            (
                0.3,
                0.7,
                0.5,
                MixEndingKind::Unknown,
                HandoffTimelineProfile::Balanced,
            ),
            (
                0.8,
                0.8,
                0.8,
                MixEndingKind::RingOut,
                HandoffTimelineProfile::AmbientBed,
            ),
            (
                0.8,
                0.8,
                0.8,
                MixEndingKind::FadeOut,
                HandoffTimelineProfile::AmbientBed,
            ),
        ] {
            let (mut a, mut b) = pair();
            a.bass_activity_10hz = vec![a_bass; 320];
            a.drum_activity_10hz = vec![0.3; 320];
            b.bass_activity_10hz = vec![b_bass; 320];
            b.drum_activity_10hz = vec![b_drums; 320];
            a.ending_kind = ending;
            let search = search(&a, &b);
            let mut candidate =
                search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
            search.arrange(&mut candidate);
            assert_eq!(candidate.handoff_profile, expected);
            assert!((0.10..=0.16).contains(&candidate.bass_swap_width));
            assert_safe(&candidate, DURATION);
        }
    }

    #[test]
    fn bassless_incoming_window_favors_filter_sweep() {
        let (mut a, mut b) = pair();
        a.bass_activity_10hz = vec![0.8; 320];
        a.drum_activity_10hz = vec![0.8; 320];
        b.bass_activity_10hz = vec![0.0; 320];
        b.drum_activity_10hz = vec![0.8; 320];
        let result = plan(&a, &b);
        assert_eq!(
            result.strategy,
            TransitionStrategy::BeatmatchFilterSweep,
            "{result:?}"
        );
        assert_safe(&result, DURATION);
    }

    #[test]
    fn vocal_duck_unions_lyrics_and_maps_padding_through_tempo_integral() {
        let (a, mut b) = pair();
        b.vocal_spans = vec![(0.0, 32.0)];
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchFilterSweep, 230.0, 238.0, 2.0);
        candidate.b_start_tempo_ratio = 0.95;
        candidate.a_end_tempo_ratio = 1.0 / 0.95;
        let time = |p| reference_source_time(&candidate, true, p);
        let lyrics = [
            (time(0.30), time(0.40)),
            (time(0.20), time(0.35)),
            (time(0.75), time(1.0) + 2.0),
            (f64::NAN, 3.0),
            (9.0, 8.0),
        ];
        let mut search = search(&a, &b);
        search.b_lyric_spans = &lyrics;
        search.arrange(&mut candidate);
        assert_eq!(candidate.a_vocal_duck_spans.len(), 2);
        for (&actual, expected) in candidate
            .a_vocal_duck_spans
            .iter()
            .zip([(0.19, 0.42), (0.74, 1.0)])
        {
            assert!((f64::from(actual.0) - expected.0).abs() < 1e-6);
            assert!((f64::from(actual.1) - expected.1).abs() < 1e-6);
        }
        assert_eq!(candidate.a_vocal_duck_db, -4.5);
        assert_safe(&candidate, DURATION);
    }

    #[test]
    fn vocal_activity_fallback_uses_window_offset_and_proxy_precedence() {
        let (a, mut b) = pair();
        b.window_offset_sec = 4.0;
        b.vocal_spans.clear();
        b.vocal_activity_10hz = vec![0.0; 320];
        b.vocal_activity_10hz[30..40].fill(0.8);
        b.vocal_activity_10hz[65..80].fill(0.9);
        b.vocal_activity_10hz[10] = 0.55;
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 6.0);
        search(&a, &b).arrange(&mut candidate);
        assert_eq!(candidate.a_vocal_duck_spans.len(), 2);
        for (&actual, expected) in candidate
            .a_vocal_duck_spans
            .iter()
            .zip([(0.115, 0.27), (0.5525, 0.77)])
        {
            assert!((f64::from(actual.0) - expected.0).abs() < 1e-6);
            assert!((f64::from(actual.1) - expected.1).abs() < 1e-6);
        }
        b.vocal_spans = vec![(6.0, 7.0)];
        search(&a, &b).arrange(&mut candidate);
        assert_eq!(candidate.a_vocal_duck_spans.len(), 1);
        assert_eq!(candidate.a_vocal_duck_spans[0].0, 0.0);
        assert!((candidate.a_vocal_duck_spans[0].1 - 0.145).abs() < 1e-6);
        b.vocal_spans = vec![(20.0, 30.0)];
        search(&a, &b).arrange(&mut candidate);
        assert!(candidate.a_vocal_duck_spans.is_empty());
        assert_eq!(candidate.a_vocal_duck_db, 0.0);
        let mut gapless = AutoMixPlan::gapless(DURATION);
        search(&a, &b).arrange(&mut gapless);
        assert_eq!(gapless, AutoMixPlan::gapless(DURATION));
    }

    #[test]
    fn vocal_duck_depth_tracks_near_medium_distant_keys_and_local_clashes() {
        let (mut a, mut b) = pair();
        b.vocal_spans = vec![(2.0, 4.0)];
        for (key, depth) in [(8, -4.5), (10, -6.5), (2, -8.0)] {
            b.camelot_key = CamelotKey::new(key, false);
            let mut candidate =
                search(&a, &b).candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.0);
            search(&a, &b).arrange(&mut candidate);
            assert_eq!(candidate.a_vocal_duck_db, depth);
            assert_safe(&candidate, DURATION);
        }
        b.camelot_key = a.camelot_key;
        a.bar_chromas = vec![(208.0, pitch(0))];
        b.bar_chromas = vec![(0.0, pitch(6))];
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.0);
        search(&a, &b).arrange(&mut candidate);
        assert_eq!(candidate.a_vocal_duck_db, -8.0);
    }

    #[test]
    fn dense_drums_reduce_spatial_fade_scores_and_echo_feedback() {
        let (mut a, b) = pair();
        let candidate =
            search(&a, &b).candidate(TransitionStrategy::SmartEchoFade, 230.0, 238.0, 0.2);
        let legacy = search(&a, &b)
            .score(&candidate, 0.0, None, false)
            .ending_match;
        a.drum_activity_10hz = vec![0.95; 320];
        let dense = search(&a, &b)
            .score(&candidate, 0.0, None, false)
            .ending_match;
        assert!((0.0..=0.65).contains(&(legacy - dense)));
        assert!(dense < legacy - 0.5);
        for strategy in [
            TransitionStrategy::SmartEchoFade,
            TransitionStrategy::SmartReverbFade,
        ] {
            let search = search(&a, &b);
            let mut candidate = search.candidate(strategy, 230.0, 238.0, 0.2);
            search.arrange(&mut candidate);
            assert!((0.24..=0.30).contains(&candidate.echo_feedback));
            assert!(
                search.score(&candidate, 0.0, None, false).ending_match
                    < search.ending_score(strategy)
            );
        }
        a.drum_activity_10hz.fill(0.05);
        a.ending_kind = MixEndingKind::RingOut;
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::SmartEchoFade, 230.0, 238.0, 0.2);
        search(&a, &b).arrange(&mut candidate);
        assert!((0.40..=0.44).contains(&candidate.echo_feedback));
        a.drum_activity_10hz.clear();
        search(&a, &b).arrange(&mut candidate);
        assert_eq!(candidate.echo_feedback, 0.36);
    }

    #[test]
    fn spatial_entry_opens_for_clear_intros_and_closes_for_drums_or_vocals() {
        let (a, mut b) = pair();
        b.drum_activity_10hz = vec![0.3; 320];
        for (strategy, expected) in [
            (TransitionStrategy::SmoothEnergyFade, 0.50),
            (TransitionStrategy::SmartReverbFade, 0.60),
            (TransitionStrategy::SmartEchoFade, 0.45),
            (TransitionStrategy::BeatmatchFilterSweep, 0.32),
            (TransitionStrategy::BeatmatchBassSwap, 0.0),
        ] {
            let search = search(&a, &b);
            let mut candidate = search.candidate(strategy, 230.0, 238.0, 0.2);
            search.arrange(&mut candidate);
            assert_eq!(candidate.b_spatial_entry, expected);
            assert_safe(&candidate, DURATION);
        }
        for (drums, lyrics) in [(0.9, vec![]), (0.3, vec![(0.2, 3.0)])] {
            b.drum_activity_10hz.fill(drums);
            let mut search = search(&a, &b);
            search.b_lyric_spans = &lyrics;
            let mut candidate =
                search.candidate(TransitionStrategy::SmartReverbFade, 230.0, 238.0, 0.2);
            search.arrange(&mut candidate);
            assert_eq!(candidate.b_spatial_entry, 0.0);
        }
        b.drum_activity_10hz.clear();
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::SmartReverbFade, 230.0, 238.0, 0.2);
        search(&a, &b).arrange(&mut candidate);
        assert_eq!(candidate.b_spatial_entry, 0.0);
    }

    #[test]
    fn low_trim_accounts_for_both_replay_gains_and_residual_level_match_once() {
        let (mut a, mut b) = pair();
        a.low_band_rms_db = -24.0;
        b.low_band_rms_db = -16.0;
        let mut search = search(&a, &b);
        search.replay_gain_a_db = -2.0;
        search.replay_gain_b_db = 1.0;
        let mut candidate =
            search.candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.2);
        candidate.b_level_match_db = -4.0;
        search.arrange(&mut candidate);
        // B: -16 + 1 - 4 = -19 dB; A: -24 - 2 = -26 dB.
        assert_eq!(candidate.b_low_trim_db, -4.125);
        candidate.b_level_match_db = -6.0;
        search.arrange(&mut candidate);
        assert_eq!(candidate.b_low_trim_db, -2.625);
    }

    #[test]
    fn arrangement_refresh_reprojects_a_shortened_window_and_is_idempotent() {
        let (mut a, mut b) = pair();
        b.bpm = 120.0;
        for analysis in [&mut a, &mut b] {
            analysis.bass_activity_10hz = vec![0.9; 320];
            analysis.drum_activity_10hz = vec![0.9; 320];
        }
        b.beats_sec = vec![6.0, 7.0];
        let lyrics = [(6.0, 8.0)];
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 228.0, 238.0, 2.0);
        candidate.b_level_match_db = -2.0;
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &lyrics, context());
        assert!((candidate.bass_swap_center - 0.5).abs() < 1e-6);
        assert!((candidate.a_vocal_duck_spans[0].0 - 3.92 / 10.0).abs() < 1e-6);

        candidate.mix_duration_sec = 7.0;
        candidate.a_mix_start_sec = 231.0;
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &lyrics, context());
        let (start, end) = candidate.a_vocal_duck_spans[0];
        assert!((start - 3.92 / 7.0).abs() < 1e-6);
        assert!((end - 6.16 / 7.0).abs() < 1e-6);
        // The old 7s beat is now at 5/7, outside the safe swap window.
        // Re-select the 6s beat and map it through the final seven seconds.
        assert!((candidate.bass_swap_center - 4.0 / 7.0).abs() < 1e-6);
        assert_eq!(candidate.b_level_match_db, -2.0);
        let refreshed = candidate.clone();
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &lyrics, context());
        assert_eq!(candidate, refreshed);
        assert_safe(&candidate, DURATION);
    }

    #[test]
    fn arrangement_refresh_reprojects_lyrics_with_incomplete_analysis() {
        let (a, b) = pair();
        for (a_analysis, b_analysis) in [(None, None), (Some(&a), None), (None, Some(&b))] {
            let mut candidate =
                search(&a, &b).candidate(TransitionStrategy::SmoothEnergyFade, 231.0, 238.0, 2.0);
            candidate.a_vocal_duck_spans = vec![(0.392, 0.616)];
            candidate.a_vocal_duck_db = -6.5;
            refresh_plan_arrangement(
                &mut candidate,
                a_analysis,
                b_analysis,
                &[(6.0, 8.0)],
                context(),
            );
            assert_eq!(candidate.a_vocal_duck_spans.len(), 1);
            assert!((candidate.a_vocal_duck_spans[0].0 - 3.92 / 7.0).abs() < 1e-6);
            assert!((candidate.a_vocal_duck_spans[0].1 - 6.16 / 7.0).abs() < 1e-6);
            assert_eq!(candidate.a_vocal_duck_db, -6.5);
        }
    }

    #[test]
    fn replay_gain_update_recalibrates_low_trim_after_residual_level_match() {
        let (mut a, mut b) = pair();
        a.low_band_rms_db = -24.0;
        b.low_band_rms_db = -24.0;
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.2);
        let rg_a = 10.0_f32.powf(-14.0 / 20.0);
        update_plan_replay_gain(&mut candidate, rg_a, 1.0);
        refresh_plan_arrangement(
            &mut candidate,
            Some(&a),
            Some(&b),
            &[],
            PlanContext {
                a_replay_gain_db: -14.0,
                ..context()
            },
        );
        assert_eq!(candidate.level_match_source_db, Some(0.0));
        assert_eq!(candidate.low_band_source_diff_db, Some(0.0));
        assert_eq!(candidate.b_level_match_db, -6.0);
        assert!((candidate.b_low_trim_db + 4.875).abs() < 1e-6);
        update_plan_replay_gain(&mut candidate, 1.0, 1.0);
        assert_eq!(candidate.b_level_match_db, 0.0);
        assert_eq!(candidate.b_low_trim_db, 0.0);

        candidate.level_match_source_db = None;
        candidate.b_low_trim_db = -3.0;
        update_plan_replay_gain(&mut candidate, rg_a, 1.0);
        assert_eq!(candidate.b_low_trim_db, -6.0);
        candidate.low_band_source_diff_db = None;
        update_plan_replay_gain(&mut candidate, rg_a, 1.0);
        assert_eq!(candidate.b_low_trim_db, 0.0);
    }

    #[test]
    fn low_trim_only_attenuates_valid_loud_low_bands_and_caps_at_six_db() {
        for (a_low, b_low, expected) in [
            (-24.0, -23.0, 0.0),
            (-24.0, -22.5, 0.0),
            (-24.0, -30.0, 0.0),
            (-40.0, -10.0, -6.0),
            (-70.0, -10.0, 0.0),
            (-55.0, -10.0, 0.0),
            (-24.0, -55.0, 0.0),
            (f32::NAN, -10.0, 0.0),
            (-24.0, f32::INFINITY, 0.0),
        ] {
            let (mut a, mut b) = pair();
            a.low_band_rms_db = a_low;
            b.low_band_rms_db = b_low;
            let search = search(&a, &b);
            let mut candidate =
                search.candidate(TransitionStrategy::SmoothEnergyFade, 230.0, 238.0, 0.2);
            search.arrange(&mut candidate);
            assert_eq!(candidate.b_low_trim_db, expected, "{a_low}/{b_low}");
            assert_safe(&candidate, DURATION);
        }
    }

    #[test]
    fn corrupt_optional_features_preserve_legacy_behavior_and_safe_defaults() {
        let (mut a, mut b) = pair();
        let legacy = plan(&a, &b);
        for analysis in [&mut a, &mut b] {
            analysis.bar_chromas = vec![(f64::NAN, [f32::NAN; 12])];
            analysis.drum_activity_10hz = vec![f32::NAN; 320];
            analysis.bass_activity_10hz = vec![f32::NAN; 320];
            analysis.vocal_activity_10hz = vec![f32::NAN; 320];
            analysis.low_band_rms_db = f32::NAN;
            analysis.phrase_boundaries_sec = vec![f64::NAN, f64::INFINITY, -1.0];
        }
        assert_eq!(plan(&a, &b), legacy);
        assert_eq!(legacy.echo_feedback, 0.36);
        assert_eq!(legacy.handoff_profile, HandoffTimelineProfile::Balanced);
        assert_eq!(legacy.a_vocal_duck_db, 0.0);
        assert_eq!(legacy.b_spatial_entry, 0.0);
        assert_eq!(legacy.b_low_trim_db, 0.0);
    }

    #[test]
    fn validator_rejects_invalid_tier_one_parameters_and_duck_intervals() {
        let (a, b) = pair();
        let valid = plan(&a, &b);
        for (field, value) in [
            (0, -8.51),
            (0, 0.01),
            (1, -0.01),
            (1, 0.71),
            (2, -6.01),
            (2, 0.01),
            (3, 0.23),
            (3, 0.45),
        ] {
            let mut invalid = valid.clone();
            match field {
                0 => invalid.a_vocal_duck_db = value,
                1 => invalid.b_spatial_entry = value,
                2 => invalid.b_low_trim_db = value,
                _ => invalid.echo_feedback = value,
            }
            assert!(!plan_is_safe(&invalid, DURATION));
        }
        for spans in [
            vec![(f32::NAN, 0.5)],
            vec![(0.1, f32::INFINITY)],
            vec![(-0.1, 0.2)],
            vec![(0.8, 1.1)],
            vec![(0.5, 0.5)],
            vec![(0.4, 0.2)],
            vec![(0.2, 0.6), (0.5, 0.8)],
            vec![(0.7, 0.8), (0.2, 0.3)],
        ] {
            let mut invalid = valid.clone();
            invalid.a_vocal_duck_spans = spans;
            assert!(!plan_is_safe(&invalid, DURATION));
        }
    }

    #[test]
    fn bass_swap_does_not_mistake_a_late_punch_for_bass_on_the_beat() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.bass_activity_10hz = vec![0.8; 320];
        b.bass_activity_10hz = vec![0.0; 320];
        b.bass_activity_10hz[61..65].fill(1.0);
        b.bass_activity_10hz[65..].fill(0.5);
        let search = search(&a, &b);
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
        search.arrange(&mut candidate);
        let source = 2.0 + candidate.bass_swap_center * 8.0;
        assert!((source - 6.5).abs() < 1e-6, "{source}");
    }

    #[test]
    fn brief_strong_drum_opening_blocks_spatial_bed_despite_quiet_intro_mean() {
        let (a, mut b) = pair();
        b.drum_activity_10hz = vec![0.05; 320];
        b.drum_activity_10hz[2..8].fill(1.0);
        let search = search(&a, &b);
        let mut candidate =
            search.candidate(TransitionStrategy::SmartReverbFade, 230.0, 238.0, 0.2);
        search.arrange(&mut candidate);
        assert_eq!(candidate.b_spatial_entry, 0.0);
    }

    #[test]
    fn enriched_public_plan_keeps_vocal_safety_low_trim_and_determinism() {
        let (mut a, mut b) = pair();
        a.bar_chromas = vec![(208.0, pitch(0))];
        b.bar_chromas = vec![(0.0, pitch(0))];
        a.drum_activity_10hz = vec![0.9; 320];
        b.drum_activity_10hz = vec![0.2; 320];
        a.bass_activity_10hz = vec![0.8; 320];
        b.bass_activity_10hz = vec![0.8; 320];
        a.low_band_rms_db = -24.0;
        b.low_band_rms_db = -16.0;
        a.phrase_boundaries_sec = vec![230.0, 238.0];
        b.phrase_boundaries_sec = vec![0.5, 8.5];
        let lyrics = [(5.0, 12.0)];
        let result = plan_automix_with_vocals(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            config(),
            context(),
            &[],
            &lyrics,
        );
        assert_ne!(result.strategy, TransitionStrategy::Gapless);
        assert!(!result.a_vocal_duck_spans.is_empty(), "{result:?}");
        assert_eq!(result.a_vocal_duck_db, -4.5);
        assert_eq!(result.b_low_trim_db, -4.875);
        assert!(compute_vocal_overlap_sec(&a, &b, &result, &[], &lyrics) < 1.0);
        assert_eq!(result.handoff_profile, HandoffTimelineProfile::BassLast);
        assert_safe(&result, DURATION);
        assert_eq!(
            result,
            plan_automix_with_vocals(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                config(),
                context(),
                &[],
                &lyrics,
            )
        );
    }

    #[test]
    fn overlap_bpm_uses_stable_local_beats_and_falls_back_for_sparse_or_unstable_grids() {
        let mut a = segment(SegmentKind::Outro, 117.0, 8, false);
        a.beats_sec = vec![220.0, 220.5, 221.0, 221.5, 222.0, 222.5];
        assert_eq!(local_overlap_bpm(&a, 220.5, 222.0), Some(120.0));
        assert_eq!(local_overlap_bpm(&a, 230.0, 238.0), Some(117.0));
        a.beats_sec = vec![220.0, 220.3, 221.1, 221.4, 222.2];
        assert_eq!(local_overlap_bpm(&a, 220.0, 222.2), Some(117.0));
        a.beats_sec = vec![220.0, 221.0, 220.5, 221.5];
        assert_eq!(local_overlap_bpm(&a, 220.0, 222.0), Some(117.0));
        a.bpm = f32::NAN;
        assert_eq!(local_overlap_bpm(&a, 230.0, 238.0), None);
    }

    #[test]
    fn local_overlap_pulse_overrides_drifting_global_bpm_before_matching_and_gliding() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 123.0, 8, false);
        a.bpm = 113.0;
        b.bpm = 130.0;
        assert!(best_tempo_match_ratio(a.bpm, b.bpm).is_none());
        let result = plan(&a, &b);
        assert!(result.strategy.is_beatmatched(), "{result:?}");
        assert_eq!(result.a_bpm, Some(120.0));
        assert_eq!(result.b_bpm, Some(123.0));
        assert!((result.b_start_tempo_ratio - 120.0 / 123.0).abs() < 1e-12);
        assert!((result.a_end_tempo_ratio - 123.0 / 120.0).abs() < 1e-12);
        for i in 0..=100 {
            let p = f64::from(i) / 100.0;
            assert!(
                (120.0 * result.deck_a_tempo_at(p) - 123.0 * result.deck_b_tempo_at(p)).abs()
                    < 1e-10
            );
        }
        assert_safe(&result, DURATION);
    }

    fn bridge_pair(shift: i8) -> (SegmentAnalysis, SegmentAnalysis) {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.chroma = pitch(0);
        b.chroma = shifted_chroma(&a.chroma, -shift);
        b.camelot_key = a.camelot_key.map(|k| k.transposed(-shift));
        a.bar_chromas = vec![(208.0, a.chroma)];
        b.bar_chromas = vec![(0.0, b.chroma)];
        b.vocal_boundary_sec = 8.0;
        b.vocal_spans = vec![(8.0, 32.0)];
        (a, b)
    }

    #[test]
    fn harmonic_pitch_bridge_uses_either_semitone_and_returns_before_the_first_vocal() {
        for shift in [-1, 1] {
            let (a, b) = bridge_pair(shift);
            let result = plan(&a, &b);
            assert_eq!(
                result.b_pitch_shift_semitones,
                f32::from(shift),
                "{result:?}"
            );
            let timeline = OverlapTimeline::new(&result);
            let vocal_p = first_b_vocal_progress(&b, &[], &result, &timeline).unwrap_or(1.0);
            assert!((0.52..=1.0).contains(&vocal_p));
            assert!(result.b_pitch_return_ratio <= vocal_p - 0.04 + 1e-6);
            assert!(result.b_pitch_return_ratio <= 0.90);
            assert!(result.b_pitch_return_ratio - result.b_pitch_hold_ratio >= 0.18);
            assert_eq!(result.deck_b_pitch_semitones_at(vocal_p), 0.0);
            assert_eq!(result.deck_b_pitch_semitones_at(1.0), 0.0);
            assert!(local_harmonic_compatibility(&a, &b, &result).unwrap() > 0.99);
            assert_safe(&result, DURATION);
            let mut with_vocal =
                search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
            search(&a, &b).arrange(&mut with_vocal);
            assert_eq!(with_vocal.b_pitch_shift_semitones, f32::from(shift));
            assert!((with_vocal.b_pitch_return_ratio - 0.71).abs() < 1e-6);
            assert_eq!(with_vocal.deck_b_pitch_semitones_at(0.75), 0.0);
        }
    }

    #[test]
    fn pitch_bridge_requires_local_chroma_evidence_when_keys_are_missing() {
        let (mut a, mut b) = bridge_pair(-1);
        a.camelot_key = None;
        b.camelot_key = None;
        assert_eq!(plan(&a, &b).b_pitch_shift_semitones, -1.0);
        a.bar_chromas.clear();
        b.bar_chromas.clear();
        assert_eq!(plan(&a, &b).b_pitch_shift_semitones, 0.0);
    }

    #[test]
    fn pitch_bridge_protects_immediate_vocals_adlibs_and_smooth_style() {
        let (a, mut b) = bridge_pair(-1);
        let smooth = plan_automix(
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
        assert_eq!(smooth.b_pitch_shift_semitones, 0.0);
        b.vocal_boundary_sec = 0.0;
        b.vocal_spans = vec![(0.0, 32.0)];
        assert_eq!(plan(&a, &b).b_pitch_shift_semitones, 0.0);
        b.vocal_spans = vec![(2.0, 2.2), (8.0, 32.0)];
        let search = search(&a, &b);
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
        search.arrange(&mut candidate);
        assert_eq!(candidate.b_pitch_shift_semitones, 0.0);
    }

    #[test]
    fn natural_key_match_retains_a_score_advantage_over_pitch_bridging() {
        let (a, mut b) = bridge_pair(-1);
        let bridged = plan(&a, &b);
        let bridged_score = search(&a, &b).score(&bridged, 0.0, None, false).total();
        b.camelot_key = a.camelot_key;
        b.chroma = a.chroma;
        b.bar_chromas = vec![(0.0, b.chroma)];
        let native = plan(&a, &b);
        assert_eq!(native.b_pitch_shift_semitones, 0.0);
        let mut same_window = bridged;
        reset_pitch_bridge(&mut same_window);
        let native_score = search(&a, &b).score(&same_window, 0.0, None, false).total();
        assert!(native_score >= bridged_score + 0.2199);
    }

    #[test]
    fn arrangement_refresh_revokes_pitch_when_new_cue_exposes_early_vocals() {
        let (a, b) = bridge_pair(-1);
        let mut candidate = plan(&a, &b);
        assert_eq!(candidate.b_pitch_shift_semitones, -1.0);
        candidate.mix_duration_sec = 4.0;
        candidate.a_mix_start_sec = candidate.a_mix_end_sec - 4.0;
        candidate.b_start_sec = 7.0;
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
        assert_eq!(candidate.b_pitch_shift_semitones, 0.0);
        assert_safe(&candidate, DURATION);
    }

    #[test]
    fn pitch_bridge_keeps_boundary_vocal_protection_without_valid_spans_or_track_duration() {
        let (a, mut b) = bridge_pair(-1);
        b.vocal_spans = vec![(f64::NAN, 12.0)];
        b.vocal_boundary_sec = 0.0;
        b.track_duration_sec = 0.0;
        assert_eq!(plan(&a, &b).b_pitch_shift_semitones, 0.0);
        b.camelot_key = Some(CamelotKey {
            number: 0,
            is_major: false,
        });
        assert_safe(&plan(&a, &b), DURATION);
    }

    fn short_loop_pair() -> (SegmentAnalysis, SegmentAnalysis) {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let mut b = segment(SegmentKind::Intro, 124.0, 8, false);
        a.vocal_boundary_sec = 236.0;
        a.vocal_spans = vec![(208.0, 236.0)];
        a.loop_units = vec![crate::audio::automix_types::LoopUnit {
            start_sec: 236.0,
            end_sec: 238.0,
            beats: 4,
            confidence: 0.9,
        }];
        b.effective_boundary_sec = 0.0;
        b.vocal_boundary_sec = 0.0;
        b.vocal_spans = vec![(0.0, 32.0)];
        (a, b)
    }

    #[test]
    fn clean_short_outro_loop_avoids_vocals_and_integrates_real_glide_duration() {
        let (a, b) = short_loop_pair();
        let result = plan(&a, &b);
        let extension = result
            .a_loop_extension
            .expect("short clean runway should loop");
        assert!((1..=2).contains(&extension.repeat_count));
        assert_eq!(extension.crossfade_ms, 16.0);
        assert!(result.a_mix_start_sec >= 236.0);
        assert_eq!(result.a_mix_end_sec, 238.0);
        assert!(result.mix_duration_sec > result.a_mix_end_sec - result.a_mix_start_sec);
        assert!((result.mix_duration_sec - (2.0 + extension.extra_duration_sec())).abs() > 0.01);
        assert_eq!(compute_vocal_overlap_sec(&a, &b, &result, &[], &[]), 0.0);
        let timeline = OverlapTimeline::new(&result);
        for i in 0..=100 {
            let source = timeline.source_at(&result, false, f64::from(i) / 100.0);
            assert!((236.0 - 1e-6..=238.0 + 1e-6).contains(&source), "{source}");
        }
        assert_safe(&result, DURATION);
    }

    #[test]
    fn single_repeat_integrates_prefix_and_refresh_cancels_unneeded_extension_safely() {
        let (a, b) = short_loop_pair();
        let search = search(&a, &b);
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 234.0, 238.0, 0.0);
        candidate.a_loop_extension = Some(LoopExtensionPlan {
            loop_start_sec: 236.0,
            loop_end_sec: 238.0,
            repeat_count: 1,
            crossfade_ms: 16.0,
        });
        candidate.mix_duration_sec += 2.0;
        search.configure_beatmatch_tempo(&mut candidate).unwrap();
        assert_safe(&candidate, DURATION);
        let timeline = OverlapTimeline::new(&candidate);
        assert!((timeline.a[32] - 240.0).abs() < 1e-5);
        assert!((timeline.source_at(&candidate, false, 1.0) - 238.0).abs() < 1e-5);
        candidate.a_mix_start_sec = 235.0;
        candidate.mix_duration_sec = 3.0;
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
        assert!(candidate.a_loop_extension.is_none());
        assert!(candidate.strategy.is_beatmatched());
        assert_eq!(candidate.a_mix_end_sec, 238.0);
        assert_safe(&candidate, DURATION);
    }

    #[test]
    fn long_native_outro_and_smooth_style_never_loop() {
        let (mut a, b) = short_loop_pair();
        let smooth = plan_automix(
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
        assert!(smooth.a_loop_extension.is_none());
        a.vocal_boundary_sec = 220.0;
        a.vocal_spans = vec![(208.0, 220.0)];
        for ending in [MixEndingKind::Unknown, MixEndingKind::Hard] {
            a.ending_kind = ending;
            assert!(plan(&a, &b).a_loop_extension.is_none());
        }
    }

    #[test]
    fn loop_rejects_vocals_low_confidence_and_late_start_constraints() {
        let (a, b) = short_loop_pair();
        for mutation in 0..4 {
            let mut a = a.clone();
            match mutation {
                0 => a.loop_units[0].confidence = 0.54,
                1 => a.vocal_spans.push((237.0, 237.1)),
                2 => a.loop_units[0].end_sec = 239.0,
                _ => a.loop_units[0].start_sec = 235.9,
            }
            assert!(plan(&a, &b).a_loop_extension.is_none(), "case {mutation}");
        }
        let with_lyrics = plan_automix_with_vocals(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            config(),
            context(),
            &[(237.0, 237.1)],
            &[],
        );
        assert!(with_lyrics.a_loop_extension.is_none());
        let late = plan_automix_from_earliest_start(
            Some(&a),
            Some(&b),
            DURATION,
            DURATION,
            config(),
            context(),
            &[],
            &[],
            236.1,
        );
        assert!(late.a_loop_extension.is_none());
        assert!(late.strategy == TransitionStrategy::Gapless || late.a_mix_start_sec >= 236.1);
    }

    #[test]
    fn arrangement_refresh_clears_loops_after_shortening_or_passing_loop_entry() {
        let (a, b) = short_loop_pair();
        for after_loop_start in [false, true] {
            let mut candidate = plan(&a, &b);
            assert!(candidate.a_loop_extension.is_some());
            candidate.a_mix_start_sec = if after_loop_start { 236.5 } else { 236.0 };
            candidate.mix_duration_sec = 2.0;
            refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
            assert!(candidate.a_loop_extension.is_none());
            assert!(plan_is_safe(&candidate, DURATION));
        }
    }

    #[test]
    fn dj_beat_roll_requires_hard_drums_clean_tail_and_beatmatching() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let b = segment(SegmentKind::Intro, 120.0, 8, false);
        a.ending_kind = MixEndingKind::Hard;
        a.drum_activity_10hz = vec![0.9; 320];
        for style in [AutoMixStyle::Dj, AutoMixStyle::Auto, AutoMixStyle::Smooth] {
            let result = plan_automix(
                Some(&a),
                Some(&b),
                DURATION,
                DURATION,
                AutoMixConfig { style, ..config() },
                context(),
            );
            if style == AutoMixStyle::Dj {
                let roll = result.a_beat_roll.expect("DJ hard drum ending should roll");
                assert!((0.72..=0.84).contains(&roll.start_p));
                assert_eq!(roll.end_p, 0.93);
                assert_eq!(roll.beat_sec, 0.5);
                assert_eq!(roll.subdivisions, 2);
                assert_safe(&result, DURATION);
            } else {
                assert!(result.a_beat_roll.is_none());
            }
        }
        for mutation in 0..4 {
            let mut a = a.clone();
            match mutation {
                0 => a.ending_kind = MixEndingKind::RingOut,
                1 => a.drum_activity_10hz.fill(0.55),
                2 => a.vocal_spans.push((236.0, 239.0)),
                _ => a.bpm_confidence = 0.0,
            }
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
            assert!(result.a_beat_roll.is_none(), "case {mutation}: {result:?}");
        }
    }

    fn beat_roll_capture_pair() -> (SegmentAnalysis, SegmentAnalysis) {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        a.window_offset_sec = 0.0;
        a.effective_boundary_sec = 6.0;
        a.energy_transition_sec = 4.5;
        a.vocal_boundary_sec = 4.15;
        a.vocal_spans = vec![(0.0, 4.15)];
        a.tempo_steady_span = Some((0.0, 32.0));
        // The only beat in the 6s window's eligible roll range is at 4.50s.
        a.beats_sec = (0..=9).map(|i| f64::from(i) * 0.5).collect();
        a.ending_kind = MixEndingKind::Hard;
        a.drum_activity_10hz = vec![0.9; 320];
        (a, segment(SegmentKind::Intro, 120.0, 8, false))
    }

    #[test]
    fn beat_roll_capture_rejects_vocals_ending_before_the_old_fixed_guard() {
        for source in [
            "lyrics",
            "spans",
            "activity",
            "activity_with_spans_and_lyrics",
        ] {
            let (mut a, b) = beat_roll_capture_pair();
            let mut lyrics = Vec::new();
            match source {
                "lyrics" => lyrics.push((0.0, 4.30)),
                "spans" => {
                    a.vocal_spans = vec![(0.0, 4.30)];
                    // Clean lyrics must not hide the analyzer's vocal tail.
                    lyrics.push((0.0, 4.15));
                }
                _ => {
                    a.vocal_activity_10hz = vec![0.0; 320];
                    a.vocal_activity_10hz[42] = 0.9; // 4.20..4.30s
                    if source == "activity" {
                        a.vocal_spans.clear();
                    } else {
                        lyrics.push((0.0, 4.15));
                    }
                }
            }
            let mut candidate =
                search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 0.0, 6.0, 0.0);
            // 4.30s precedes the old 4.32s guard but overlaps capture at 4.25..4.50s.
            arrange_beat_roll(&mut candidate, &a, &lyrics);
            assert!(candidate.a_beat_roll.is_none(), "{source}: {candidate:?}");
        }
    }

    #[test]
    fn beat_roll_capture_allows_vocals_ending_safely_before_the_half_beat() {
        let (mut a, b) = beat_roll_capture_pair();
        a.vocal_activity_10hz = vec![0.0; 320];
        a.vocal_activity_10hz[..41].fill(0.9);
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 0.0, 6.0, 0.0);
        arrange_beat_roll(&mut candidate, &a, &[(0.0, 4.15)]);
        let roll = candidate.a_beat_roll.expect("4.15s vocal tail is safe");
        assert!((roll.start_p - 0.75).abs() < 1e-6);
        assert_eq!(roll.beat_sec, 0.5);
        let capture_start_sec = roll.start_p * candidate.mix_duration_sec - 0.5 * roll.beat_sec;
        assert!((capture_start_sec - 4.25).abs() < 1e-6);
    }

    #[test]
    fn beat_roll_capture_keeps_a_safety_margin_before_the_half_beat() {
        let (mut a, b) = beat_roll_capture_pair();
        a.vocal_spans = vec![(0.0, 4.24)];
        let mut candidate =
            search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 0.0, 6.0, 0.0);
        arrange_beat_roll(&mut candidate, &a, &[]);
        assert!(candidate.a_beat_roll.is_none());
    }

    #[test]
    fn beat_roll_capture_refresh_revokes_a_roll_when_shortening_exposes_vocals() {
        for curve_tail in [false, true] {
            let (mut a, b) = beat_roll_capture_pair();
            a.beats_sec.extend([6.0, 6.5, 7.0, 7.5]);
            if curve_tail {
                a.vocal_activity_10hz = vec![0.0; 320];
                a.vocal_activity_10hz[42] = 0.9;
            } else {
                a.vocal_spans = vec![(0.0, 4.30)];
            }
            let mut candidate =
                search(&a, &b).candidate(TransitionStrategy::BeatmatchBassSwap, 0.0, 8.0, 0.0);
            arrange_beat_roll(&mut candidate, &a, &[]);
            let roll = candidate
                .a_beat_roll
                .expect("8s window captures a clean beat");
            assert!(roll.start_p * candidate.mix_duration_sec - 0.5 * roll.beat_sec > 4.30);
            candidate.mix_duration_sec = 6.0;
            candidate.a_mix_end_sec = 6.0;
            refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
            assert!(candidate.a_beat_roll.is_none(), "curve_tail={curve_tail}");
        }
    }

    #[test]
    fn beat_roll_refresh_recomputes_effective_pulse_and_revokes_vocal_or_short_windows() {
        let mut a = segment(SegmentKind::Outro, 120.0, 8, false);
        let b = segment(SegmentKind::Intro, 124.0, 8, false);
        a.ending_kind = MixEndingKind::Hard;
        a.drum_activity_10hz = vec![0.9; 320];
        let mut search = search(&a, &b);
        search.style = AutoMixStyle::Dj;
        search.profile = style_profile(AutoMixStyle::Dj);
        let mut candidate =
            search.candidate(TransitionStrategy::BeatmatchBassSwap, 230.0, 238.0, 2.0);
        search.configure_beatmatch_tempo(&mut candidate).unwrap();
        search.arrange(&mut candidate);
        let roll = candidate.a_beat_roll.unwrap();
        assert!((roll.beat_sec - 60.0 / (120.0 * candidate.deck_a_tempo_at(0.82))).abs() < 1e-9);
        let original = candidate.clone();
        a.vocal_spans.push((236.0, 238.0));
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
        assert!(candidate.a_beat_roll.is_none());
        candidate = original;
        candidate.mix_duration_sec = 5.0;
        candidate.a_mix_start_sec = 233.0;
        refresh_plan_arrangement(&mut candidate, Some(&a), Some(&b), &[], context());
        assert!(candidate.a_beat_roll.is_none());
    }

    #[test]
    fn validator_rejects_unsafe_pitch_loops_and_beat_roll_parameters() {
        let (a, b) = short_loop_pair();
        let valid = plan(&a, &b);
        assert!(valid.a_loop_extension.is_some());
        for mutation in 0..9 {
            let mut invalid = valid.clone();
            let loop_plan = invalid.a_loop_extension.as_mut().unwrap();
            match mutation {
                0 => loop_plan.repeat_count = 0,
                1 => loop_plan.repeat_count = 3,
                2 => loop_plan.loop_start_sec = invalid.a_mix_start_sec - 0.1,
                3 => loop_plan.loop_end_sec = DURATION + 0.1,
                4 => loop_plan.crossfade_ms = 9.9,
                5 => loop_plan.crossfade_ms = 25.1,
                6 => loop_plan.loop_start_sec = f64::NAN,
                7 => loop_plan.crossfade_ms = f32::NAN,
                _ => invalid.mix_duration_sec -= 0.2,
            }
            assert!(!plan_is_safe(&invalid, DURATION), "loop case {mutation}");
        }
        for mutation in 0..5 {
            let mut invalid = valid.clone();
            invalid.a_beat_roll = Some(BeatRollPlan {
                start_p: 0.8,
                end_p: 0.93,
                beat_sec: 0.5,
                subdivisions: 2,
            });
            let roll = invalid.a_beat_roll.as_mut().unwrap();
            match mutation {
                0 => roll.start_p = 0.69,
                1 => roll.end_p = 0.97,
                2 => roll.beat_sec = 0.29,
                3 => roll.subdivisions = 3,
                _ => roll.beat_sec = f64::NAN,
            }
            assert!(!plan_is_safe(&invalid, DURATION), "roll case {mutation}");
        }
        for mutation in 0..5 {
            let mut invalid = valid.clone();
            invalid.b_pitch_shift_semitones = -1.0;
            match mutation {
                0 => invalid.b_pitch_shift_semitones = 1.01,
                1 => invalid.b_pitch_shift_semitones = f32::NAN,
                2 => invalid.b_pitch_hold_ratio = 0.8,
                3 => invalid.b_pitch_return_ratio = 0.91,
                _ => invalid.b_pitch_return_ratio = f64::INFINITY,
            }
            assert!(!plan_is_safe(&invalid, DURATION), "pitch case {mutation}");
        }
    }
}
