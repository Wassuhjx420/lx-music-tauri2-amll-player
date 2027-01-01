use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc as std_mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, OutputCallbackInfo, SampleFormat, SizedSample, Stream, StreamConfig};
use parking_lot::Mutex;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::{Deserialize, Serialize};
use symphonia::core::audio::{SampleBuffer, SignalSpec};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;
use tokio::sync::{mpsc as tokio_mpsc, Notify};

use crate::audio::analyzer::{analyze_audio_source, merge_vocal_spans, AnalysisCache};
use crate::audio::automix_dsp::{AutoMixPostTail, AutoMixTransitionMixer};
use crate::audio::automix_planner::{
    plan_automix, plan_automix_from_earliest_start, plan_automix_with_vocals, plan_tempo_glide,
    refresh_plan_arrangement, update_plan_replay_gain, PlanContext,
};
use crate::audio::automix_types::{
    AutoMixConfig, AutoMixPhase, AutoMixPlan, AutoMixStyle, LoopExtensionPlan, PreloadTrackMeta, SegmentAnalysis,
    SegmentKind, TransitionStrategy,
};
use crate::audio::dsp::{
    compute_replay_gain_linear, BiquadEq, FftConvolver, LookaheadPeakLimiter, ReplayGainMode,
    ResampleStage, SpectralTimeScaler, SpectrumAnalyser, StereoPanner,
};
use crate::audio::mf_decoder::{MfAudioDecoder, MfPacketResult};
use crate::audio::source::{open_audio_source, resolve_local_path, OpenedSource, StreamedMediaSource};
use crate::audio::wasapi_exclusive::WasapiExclusiveStream;
use crate::audio_proxy::AudioProxy;
use crate::http_bridge::ProxyConfig;
use crate::local_meta::{read_replay_gain, ReplayGainInfo};
use crate::storage::db::SqliteDb;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackStatus {
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub device_id: String,
    pub label: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExclusiveModeResult {
    pub exclusive_requested: bool,
    pub exclusive_active: bool,
    pub sample_rate: u32,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSnapshot {
    pub epoch: u64,
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playback_rate: f32,
    pub user_playback_rate: f32,
    pub volume: f32,
    pub muted: bool,
    pub has_source: bool,
    pub error_code: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioInternalEvent {
    LoadStart { epoch: u64 },
    LoadedData {
        epoch: u64,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    CanPlay {
        epoch: u64,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    Playing { epoch: u64 },
    Paused { epoch: u64 },
    Ended { epoch: u64 },
    GaplessTransition {
        #[serde(rename = "fromEpoch")]
        from_epoch: u64,
        #[serde(rename = "toEpoch")]
        to_epoch: u64,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    AutoMixState {
        phase: AutoMixPhase,
        strategy: Option<TransitionStrategy>,
        #[serde(rename = "fromBpm")]
        from_bpm: Option<f32>,
        #[serde(rename = "toBpm")]
        to_bpm: Option<f32>,
        #[serde(rename = "mixDurationMs")]
        mix_duration_ms: Option<u64>,
    },
    AutoMixTransition {
        #[serde(rename = "fromEpoch")]
        from_epoch: u64,
        #[serde(rename = "toEpoch")]
        to_epoch: u64,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
        #[serde(rename = "positionMs")]
        position_ms: u64,
        #[serde(rename = "effectivePlaybackRate")]
        effective_playback_rate: f32,
    },
    Waiting { epoch: u64 },
    Emptied { epoch: u64 },
    Error { epoch: u64, code: u32, message: String },
    Progress {
        epoch: u64,
        #[serde(rename = "positionMs")]
        position_ms: u64,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
        #[serde(rename = "playbackRate")]
        playback_rate: f32,
        #[serde(rename = "sentUnixMs")]
        sent_unix_ms: u64,
    },
    LowFreq { value: f32 },
    Spectrum { bins: Vec<u8> },
    DeviceChanged,
}

#[derive(Clone, Default)]
pub struct ConvolverConfig {
    pub wav_bytes: Option<Vec<u8>>,
    pub main_gain: f32,
    pub send_gain: f32,
}

pub struct DspParams {
    pub eq_gains: [f32; 10],
    pub panner_enable: bool,
    pub panner_sound_r: f32,
    pub panner_speed: f32,
    pub convolver: ConvolverConfig,
    pub preserves_pitch: bool,
    pub pitch_factor: f32,
    pub playback_rate: f32,
    pub version: u64,
}

impl Default for DspParams {
    fn default() -> Self {
        Self {
            eq_gains: [0.0; 10],
            panner_enable: false,
            panner_sound_r: 0.5,
            panner_speed: 5.0,
            convolver: ConvolverConfig {
                wav_bytes: None,
                main_gain: 1.0,
                send_gain: 0.0,
            },
            preserves_pitch: true,
            pitch_factor: 1.0,
            playback_rate: 1.0,
            version: 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ReplayGainConfig {
    mode: ReplayGainMode,
    pre_amp_db: f32,
    prevent_clipping: bool,
}

impl Default for ReplayGainConfig {
    fn default() -> Self {
        Self { mode: ReplayGainMode::Off, pre_amp_db: 0.0, prevent_clipping: true }
    }
}

impl ReplayGainConfig {
    fn gain(&self, info: Option<&ReplayGainInfo>) -> f32 {
        compute_replay_gain_linear(self.mode, info, self.pre_amp_db, self.prevent_clipping)
    }
}

#[derive(Clone)]
struct DeckIoCancel {
    epoch: u64,
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl DeckIoCancel {
    fn new(epoch: u64) -> Self {
        Self { epoch, flag: Arc::new(AtomicBool::new(false)), notify: Arc::new(Notify::new()) }
    }

    fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }
}

#[derive(Default)]
struct DeckIoCancellations {
    next: Option<DeckIoCancel>,
    // Retain outgoing tokens until their decoder is released, so Load/Stop also
    // interrupt a read by A after the audible handoff has promoted B.
    promoted: Vec<DeckIoCancel>,
}

#[derive(Clone, Copy, Debug)]
struct PcmClockSpan {
    frames: u64,
    rate: f32,
}

#[derive(Clone, Default)]
struct ClockedPcm {
    samples: VecDeque<f32>,
    clock: VecDeque<PcmClockSpan>,
}

impl ClockedPcm {
    fn is_empty(&self) -> bool { self.samples.is_empty() }
    fn len(&self) -> usize { self.samples.len() }

    fn push_span(&mut self, span: PcmClockSpan) {
        if span.frames == 0 { return; }
        if let Some(last) = self.clock.back_mut().filter(|last| last.rate == span.rate) {
            last.frames += span.frames;
        } else {
            self.clock.push_back(span);
        }
    }

    fn extend(&mut self, pcm: Vec<f32>, rate: f32) {
        self.push_span(PcmClockSpan { frames: (pcm.len() / 2) as u64, rate });
        self.samples.extend(pcm);
    }

    fn append(&mut self, other: Self) {
        self.samples.extend(other.samples);
        for span in other.clock { self.push_span(span); }
    }

    fn take(&mut self, samples: usize) -> Self {
        let count = samples.min(self.len()) & !1;
        let mut result = Self { samples: self.samples.drain(..count).collect(), clock: VecDeque::new() };
        let mut frames = (count / 2) as u64;
        while frames > 0 {
            let mut span = self.clock.pop_front().expect("PCM must retain its clock mapping");
            let take = frames.min(span.frames);
            result.push_span(PcmClockSpan { frames: take, rate: span.rate });
            span.frames -= take;
            frames -= take;
            if span.frames > 0 { self.clock.push_front(span); }
        }
        result
    }

    fn prepend(&mut self, mut prefix: Self) {
        prefix.append(std::mem::take(self));
        *self = prefix;
    }

    fn discard(&mut self, samples: usize) {
        let count = samples.min(self.len()) & !1;
        self.samples.drain(..count);
        let mut frames = (count / 2) as u64;
        while frames > 0 {
            let span = self.clock.front_mut().expect("PCM must retain its clock mapping");
            let take = frames.min(span.frames);
            span.frames -= take;
            frames -= take;
            if span.frames == 0 { self.clock.pop_front(); }
        }
    }

    // Retain both already-clocked output and the scaler's unread lookahead. The
    // next decoded packet bridges back to unity; only real EOF flushes it.
    fn finish_tempo(&mut self, pipeline: &mut DspPipeline) {
        pipeline.set_pitch_override_semitones(0.0);
        pipeline.set_tempo_override(1.0);
    }
}

#[derive(Clone, Debug)]
struct PendingBoundary {
    sequence: u64,
    at_frame: u64,
    kind: BoundaryKind,
}

#[derive(Clone, Debug)]
enum BoundaryKind {
    GaplessHandoff {
        from_epoch: u64,
        to_epoch: u64,
        next_duration_ms: u64,
        next_rg_gain: f32,
        next_replay_gain: Option<ReplayGainInfo>,
    },
    AutoMixStart {
        from_epoch: u64,
        to_epoch: u64,
        rg_gain: f32,
        strategy: TransitionStrategy,
        mix_duration_ms: u64,
        from_bpm: Option<f32>,
        to_bpm: Option<f32>,
    },
    AutoMixHandoff {
        from_epoch: u64,
        to_epoch: u64,
        next_duration_ms: u64,
        next_position_us: u64,
        next_rg_gain: f32,
        next_replay_gain: Option<ReplayGainInfo>,
        effective_playback_rate: f32,
    },
    AutoMixEnd { epoch: u64, level_match_linear: f32, level_release_sec: f32, rendered_b_rg: f32 },
    // Clock changes must follow audible PCM, not the decoder's two-second lead.
    AutoMixRate { from_epoch: u64, to_epoch: u64, a_rate: f32, b_rate: f32 },
    // Clock-only boundaries also survive a cancelled mix, independently of RG.
    PlaybackRate { epoch: u64, rate: f32 },
}

const BOUNDARY_CAPACITY: usize = 4096;

// Only control/decoder threads lock this editable shadow. The hardware thread
// consumes the SPSC copy and acknowledges entries with a single atomic store.
#[derive(Default)]
struct BoundaryQueue {
    entries: Mutex<VecDeque<PendingBoundary>>,
    consumed_sequence: AtomicU64,
    next_sequence: AtomicU64,
}

impl BoundaryQueue {
    fn lock(&self) -> parking_lot::MutexGuard<'_, VecDeque<PendingBoundary>> {
        let mut entries = self.entries.lock();
        let consumed = self.consumed_sequence.load(Ordering::Acquire);
        while entries.front().is_some_and(|entry| entry.sequence <= consumed) {
            entries.pop_front();
        }
        entries
    }
}

struct PcmConsumer {
    pcm: Option<HeapCons<f32>>,
    boundaries: HeapCons<PendingBoundary>,
    events: HeapProd<AudioInternalEvent>,
}

impl std::ops::Deref for PcmConsumer {
    type Target = Option<HeapCons<f32>>;
    fn deref(&self) -> &Self::Target { &self.pcm }
}
impl std::ops::DerefMut for PcmConsumer {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.pcm }
}

trait AudioEventSink {
    fn is_realtime(&self) -> bool { false }
    fn send(&self, event: AudioInternalEvent);
}

impl AudioEventSink for tokio_mpsc::UnboundedSender<AudioInternalEvent> {
    fn send(&self, event: AudioInternalEvent) { let _ = tokio_mpsc::UnboundedSender::send(self, event); }
}

struct RealtimeEvents<'a>(RefCell<&'a mut HeapProd<AudioInternalEvent>>);
impl AudioEventSink for RealtimeEvents<'_> {
    fn is_realtime(&self) -> bool { true }
    fn send(&self, event: AudioInternalEvent) {
        // Capacity is checked before the callback consumes any PCM/boundaries.
        let result = self.0.borrow_mut().try_push(event);
        debug_assert!(result.is_ok());
    }
}

// A bounded shadow of the not-yet-audible overlap. Queue edits can replace mixed
// samples with the original deck, including on non-seekable network sources.
// Publishers maintain the shadow under prod -> mix_rollback.
// Rare control rewrites take prod -> cons -> boundary shadow -> boundary producer.
struct MixRollback {
    from_epoch: u64,
    to_epoch: u64,
    start_frame: u64,
    first_backup_frame: u64,
    a_pcm: ClockedPcm,
    b_pcm: ClockedPcm,
    mix_pcm: VecDeque<f32>,
    b_mix_pcm: VecDeque<f32>,
    b_corrections: VecDeque<f32>,
    previous_b_correction: f32,
    replay_gain: Option<MixReplayGain>,
}

struct MixReplayGain {
    plan: AutoMixPlan,
    a_info: Option<ReplayGainInfo>,
    b_info: Option<ReplayGainInfo>,
    base_b_gain: f32,
    correction: f32,
    target: f32,
    step: f32,
}

impl MixReplayGain {
    fn update(&mut self, config: ReplayGainConfig) {
        let a = config.gain(self.a_info.as_ref());
        let b = config.gain(self.b_info.as_ref());
        update_plan_replay_gain(&mut self.plan, a, b);
        self.target = b / a.max(1e-6) * self.plan.b_level_match_linear() / self.base_b_gain.max(1e-6);
    }

    fn next(&mut self) -> f32 {
        self.correction += (self.target - self.correction) * self.step;
        self.correction
    }
}

impl MixRollback {
    fn prune(&mut self, consumed: u64) {
        let frames = consumed.saturating_sub(self.first_backup_frame).min((self.a_pcm.len() / 2) as u64) as usize;
        self.a_pcm.discard(frames * 2);
        self.b_pcm.discard(frames * 2);
        self.mix_pcm.drain(..(frames * 2).min(self.mix_pcm.len()));
        self.b_mix_pcm.drain(..(frames * 2).min(self.b_mix_pcm.len()));
        if let Some(last) = self.b_corrections.drain(..frames.min(self.b_corrections.len())).last() {
            self.previous_b_correction = last;
        }
        self.first_backup_frame += frames as u64;
    }
}

// Decoder/control-thread shadow only. Retain just the unread wet return, bounded
// by the PCM ring plus one in-flight callback scratch block; never lock it from
// the hardware callback. The A gain is baked, but B's bus compensation is not.
struct PostTailShadow {
    epoch: u64,
    first_frame: u64,
    tail_pcm: VecDeque<f32>,
    published_b_rg: f32,
    initial_level_match_ln: f32,
    release_total_frames: u64,
    first_elapsed_frame: u64,
}

impl PostTailShadow {
    fn prune(&mut self, consumed: u64) {
        let frames = consumed.saturating_sub(self.first_frame).min((self.tail_pcm.len() / 2) as u64);
        self.tail_pcm.drain(..frames as usize * 2);
        self.first_frame += frames;
        self.first_elapsed_frame += frames;
    }

    // Caller freezes prod_pcm + cons_pcm, so even a wrap between channels can
    // be edited without moving the queue or invalidating absolute frame indices.
    fn rewrite(&mut self, cons: &mut HeapCons<f32>, consumed: u64, new_b_rg: Option<f32>, new_level: Option<(f32, u64)>) {
        self.prune(consumed);
        let (next_level_ln, next_release_frames) = new_level.unwrap_or((self.initial_level_match_ln, self.release_total_frames));
        let offset = self.first_frame.saturating_sub(consumed) as usize * 2;
        let (front, back) = cons.as_mut_slices();
        let output = front.iter_mut().chain(back.iter_mut()).skip(offset);
        for (index, (sample, tail)) in output.zip(&self.tail_pcm).enumerate() {
            let level = post_mix_level_at(self.initial_level_match_ln,
                self.first_elapsed_frame + (index / 2) as u64, self.release_total_frames);
            let old_inverse = post_tail_b_scale(self.published_b_rg, level).recip();
            let new_inverse = new_b_rg.map_or(0.0, |gain| {
                let level = post_mix_level_at(next_level_ln, self.first_elapsed_frame + (index / 2) as u64, next_release_frames);
                post_tail_b_scale(gain, level).recip()
            });
            *sample += tail * (new_inverse - old_inverse);
        }
        if let Some(gain) = new_b_rg { self.published_b_rg = gain; }
        self.initial_level_match_ln = next_level_ln;
        self.release_total_frames = next_release_frames;
    }
}

#[derive(Clone, Default)]
struct StagedNextSpec {
    for_epoch: u64,
    next_epoch: u64,
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    meta: PreloadTrackMeta,
    plan: Option<AutoMixPlan>,
    a_analysis: Option<SegmentAnalysis>,
    b_analysis: Option<SegmentAnalysis>,
    duration_a_sec: f64,
    duration_b_sec: f64,
    b_vocals_revised: bool,
}

struct AnalysisResult {
    for_epoch: u64,
    next_epoch: u64,
    plan: Result<AutoMixPlan, String>,
    a_analysis: Option<SegmentAnalysis>,
    b_analysis: Option<SegmentAnalysis>,
    duration_a_sec: f64,
    duration_b_sec: f64,
}

struct AtomicTransaction<'a>(&'a AtomicBool);
impl Drop for AtomicTransaction<'_> {
    fn drop(&mut self) { self.0.store(false, Ordering::Release); }
}

pub struct AudioShared {
    volume_bits: AtomicU32,
    muted: AtomicBool,
    playback_rate_bits: AtomicU32,
    playing: AtomicBool,
    has_source: AtomicBool,
    loading: AtomicBool,
    seeking: AtomicBool,
    decode_eof: AtomicBool,
    eof_handoff_transaction: AtomicBool,
    ended_emitted: AtomicBool,
    waiting_emitted: AtomicBool,
    status_code: AtomicU8, // maps PlaybackStatus
    error_code: AtomicU32,
    load_epoch: AtomicU64,
    // Audible and decoding epochs differ while B is queued behind A's tail.
    decode_epoch: AtomicU64,
    next_epoch_counter: AtomicU64,
    next_preload_epoch: AtomicU64,
    gapless_enabled: AtomicBool,
    boundary_queue: BoundaryQueue,
    prod_boundaries: Mutex<HeapProd<PendingBoundary>>,
    cons_rt_events: Mutex<HeapCons<AudioInternalEvent>>,
    deck_io: Mutex<DeckIoCancellations>,
    next_boundary_frame: AtomicU64,
    published_frames_total: AtomicU64,
    rendered_frames_total: AtomicU64,
    // Unlike load_epoch, this changes on same-track seeks, never on handoffs.
    pcm_reset_seq: AtomicU64,
    // Source-clock rate at the published tail, not the decode-ahead audible rate.
    // Written only while prod_pcm is held, like published_frames_total.
    published_rate_bits: AtomicU32,
    mix_rollback: Mutex<Option<MixRollback>>,
    post_tail_shadow: Mutex<Option<PostTailShadow>>,
    mix_rg_override: AtomicBool,
    // Mixed PCM is relative to A's RG, so live edits also affect queued audio.
    mix_rg_epoch: AtomicU64,
    mix_rg_gain_bits: AtomicU32,
    mix_effective_rate_bits: AtomicU32,
    post_mix_level_bits: AtomicU32,
    post_mix_release_frames: AtomicU64,
    automix_phase: AtomicU8,
    next_decode_eof: AtomicBool,
    rg_gain_bits: AtomicU32,
    rg_config: Mutex<ReplayGainConfig>,
    track_replay_gains: Mutex<VecDeque<(u64, Option<ReplayGainInfo>)>>,
    duration_ms: AtomicU64,
    position_us: AtomicU64,
    out_sample_rate: AtomicU32,
    spectrum_low_freq: AtomicBool,
    spectrum_full_bins: AtomicBool,
    dsp_dirty: AtomicU64,
    dsp: Mutex<DspParams>,
    cons_pcm: Mutex<PcmConsumer>,
    prod_spectrum: Mutex<HeapProd<f32>>,
    cons_spectrum: Mutex<HeapCons<f32>>,
    stream_needs_rebuild: AtomicBool,
    last_activity_ms: AtomicU64,
}

impl AudioShared {
    fn status(&self) -> PlaybackStatus {
        match self.status_code.load(Ordering::Relaxed) {
            1 => PlaybackStatus::Loading,
            2 => PlaybackStatus::Playing,
            3 => PlaybackStatus::Paused,
            4 => PlaybackStatus::Ended,
            5 => PlaybackStatus::Error,
            _ => PlaybackStatus::Idle,
        }
    }

    fn set_status(&self, s: PlaybackStatus) {
        let code = match s {
            PlaybackStatus::Idle => 0,
            PlaybackStatus::Loading => 1,
            PlaybackStatus::Playing => 2,
            PlaybackStatus::Paused => 3,
            PlaybackStatus::Ended => 4,
            PlaybackStatus::Error => 5,
        };
        self.status_code.store(code, Ordering::Release);
    }

    fn remember_replay_gain(&self, epoch: u64, info: Option<ReplayGainInfo>) {
        let mut tracks = self.track_replay_gains.lock();
        if let Some((_, value)) = tracks.iter_mut().find(|(stored, _)| *stored == epoch) {
            *value = info;
        } else {
            tracks.push_back((epoch, info));
        }
        let protected = [self.load_epoch.load(Ordering::Acquire), self.decode_epoch.load(Ordering::Acquire), self.next_preload_epoch.load(Ordering::Acquire)];
        while tracks.len() > 16 {
            if let Some(index) = tracks.iter().position(|(stored, _)| !protected.contains(stored)) { tracks.remove(index); }
            else { break; }
        }
    }

    fn replay_gain_for(&self, epoch: u64) -> Option<ReplayGainInfo> {
        self.track_replay_gains.lock().iter().find(|(stored, _)| *stored == epoch)
            .and_then(|(_, info)| info.clone())
    }

    fn set_track_replay_gain(&self, epoch: u64, info: Option<ReplayGainInfo>) {
        let _consumer = self.cons_pcm.lock();
        self.remember_replay_gain(epoch, info.clone());
        if self.load_epoch.load(Ordering::Acquire) == epoch {
            let gain = self.rg_config.lock().gain(info.as_ref());
            self.rg_gain_bits.store(gain.to_bits(), Ordering::Release);
        }
        if self.mix_rg_override.load(Ordering::Acquire) && self.mix_rg_epoch.load(Ordering::Relaxed) == epoch {
            let gain = self.rg_config.lock().gain(info.as_ref());
            self.mix_rg_gain_bits.store(gain.to_bits(), Ordering::Release);
        }
    }

    fn flush_realtime_events(&self, event_tx: &impl AudioEventSink) {
        let mut events = self.cons_rt_events.lock();
        while let Some(event) = events.try_pop() { let _ = event_tx.send(event); }
    }

    // Serialize EOF publication with the render callback committing a handoff.
    fn set_decoder_eof(&self, epoch: u64, eof: bool) {
        let _consumer = self.cons_pcm.lock();
        if self.decode_epoch.load(Ordering::Acquire) != epoch {
            return;
        }
        if self.load_epoch.load(Ordering::Acquire) != epoch {
            self.next_decode_eof.store(eof, Ordering::Release);
        } else {
            self.decode_eof.store(eof, Ordering::Release);
        }
    }

    fn try_finish_if_drained(&self, event_tx: &impl AudioEventSink) -> bool {
        // One nonblocking atomic claim serializes EOF with successor publication.
        // The callback never waits for the decoder's transaction.
        if self.eof_handoff_transaction.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() { return false; }
        let _transaction = AtomicTransaction(&self.eof_handoff_transaction);
        if self.decode_epoch.load(Ordering::Acquire) != self.load_epoch.load(Ordering::Acquire) { return false; }
        if !self.decode_eof.load(Ordering::Acquire)
            || self.published_frames_total.load(Ordering::Acquire) != self.rendered_frames_total.load(Ordering::Relaxed)
            || self.ended_emitted.swap(true, Ordering::AcqRel)
        { return false; }
        self.playing.store(false, Ordering::Release);
        self.set_status(PlaybackStatus::Ended);
        let dur_us = self.duration_ms.load(Ordering::Relaxed) * 1000;
        if dur_us > 0 { self.position_us.store(dur_us, Ordering::Relaxed); }
        let epoch = self.load_epoch.load(Ordering::Relaxed);
        let _ = event_tx.send(AudioInternalEvent::Ended { epoch });
        true
    }

    fn effective_playback_rate(&self) -> f32 {
        f32::from_bits(self.playback_rate_bits.load(Ordering::Relaxed))
            * f32::from_bits(self.mix_effective_rate_bits.load(Ordering::Relaxed))
    }

    fn automix_state(
        &self,
        phase: AutoMixPhase,
        plan: Option<&AutoMixPlan>,
        event_tx: &impl AudioEventSink,
    ) {
        if !event_tx.is_realtime() { self.flush_realtime_events(event_tx); }
        let code = match phase {
            AutoMixPhase::Idle => 0,
            AutoMixPhase::Analyzing => 1,
            AutoMixPhase::Ready => 2,
            AutoMixPhase::Mixing => 3,
        };
        if self.automix_phase.swap(code, Ordering::AcqRel) == code && phase != AutoMixPhase::Ready {
            return;
        }
        let _ = event_tx.send(AudioInternalEvent::AutoMixState {
            phase,
            strategy: plan.map(|p| p.strategy),
            from_bpm: plan.and_then(|p| p.a_bpm),
            to_bpm: plan.and_then(|p| p.b_bpm),
            mix_duration_ms: plan.map(|p| (p.mix_duration_sec * 1000.0).round() as u64),
        });
    }

    fn finish_mix(&self, event_tx: &impl AudioEventSink) {
        self.mix_rg_override.store(false, Ordering::Release);
        self.automix_state(AutoMixPhase::Idle, None, event_tx);
    }

    fn reset_mix(&self, event_tx: &impl AudioEventSink) {
        self.post_mix_level_bits.store(1.0_f32.to_bits(), Ordering::Release);
        self.post_mix_release_frames.store(0, Ordering::Release);
        self.mix_effective_rate_bits.store(1.0_f32.to_bits(), Ordering::Release);
        self.finish_mix(event_tx);
    }

    // The rollback publishes cancellation last with Release, after removing all
    // old handoffs under cons_pcm. Acquire makes this owner final without taking
    // the consumer guard on every steady-state decoder iteration.
    fn cancelled_mix_owner(&self, next_epoch: u64) -> Option<u64> {
        (self.next_preload_epoch.load(Ordering::Acquire) != next_epoch)
            .then(|| self.load_epoch.load(Ordering::Acquire))
    }

    // Callback caller owns cons_pcm; no blocking locks or heap allocation here.
    fn commit_boundary(
        &self,
        boundary: BoundaryKind,
        event_tx: &impl AudioEventSink,
    ) {
        match boundary {
            BoundaryKind::GaplessHandoff { from_epoch, to_epoch, next_duration_ms, next_rg_gain, next_replay_gain } => {
                if !self.commit_track_handoff(from_epoch, to_epoch, next_duration_ms, 0, next_rg_gain, next_replay_gain) {
                    return;
                }
                let _ = event_tx.send(AudioInternalEvent::GaplessTransition {
                    from_epoch, to_epoch, duration_ms: next_duration_ms,
                });
            }
            BoundaryKind::AutoMixStart { from_epoch, to_epoch, rg_gain, strategy, mix_duration_ms, from_bpm, to_bpm } => {
                let decoding = self.decode_epoch.load(Ordering::Acquire);
                if self.load_epoch.load(Ordering::Acquire) != from_epoch || (decoding != from_epoch && decoding != to_epoch) {
                    return;
                }
                self.mix_rg_epoch.store(from_epoch, Ordering::Relaxed);
                self.mix_rg_gain_bits.store(rg_gain.to_bits(), Ordering::Relaxed);
                self.mix_rg_override.store(true, Ordering::Release);
                self.automix_phase.store(3, Ordering::Release);
                let _ = event_tx.send(AudioInternalEvent::AutoMixState {
                    phase: AutoMixPhase::Mixing,
                    strategy: Some(strategy), from_bpm, to_bpm, mix_duration_ms: Some(mix_duration_ms),
                });
            }
            BoundaryKind::AutoMixHandoff { from_epoch, to_epoch, next_duration_ms, next_position_us, next_rg_gain, next_replay_gain, effective_playback_rate } => {
                if !self.commit_track_handoff(from_epoch, to_epoch, next_duration_ms, next_position_us, next_rg_gain, next_replay_gain) {
                    return;
                }
                self.mix_effective_rate_bits.store(effective_playback_rate.to_bits(), Ordering::Release);
                let _ = event_tx.send(AudioInternalEvent::AutoMixTransition {
                    from_epoch, to_epoch, duration_ms: next_duration_ms,
                    position_ms: next_position_us / 1000,
                    effective_playback_rate: self.effective_playback_rate(),
                });
            }
            BoundaryKind::AutoMixEnd { epoch, level_match_linear, level_release_sec, rendered_b_rg } => {
                if self.load_epoch.load(Ordering::Acquire) == epoch {
                    // The mixed endpoint is relative to A's current bus gain.
                    // Preserve that exact total while returning to solo B's RG.
                    let current_rg = f32::from_bits(self.rg_gain_bits.load(Ordering::Acquire)).max(1e-6);
                    let mix_rg = f32::from_bits(self.mix_rg_gain_bits.load(Ordering::Acquire));
                    self.post_mix_level_bits.store((level_match_linear * rendered_b_rg * mix_rg / current_rg).clamp(1e-6, 1024.0).to_bits(), Ordering::Release);
                    let out_sr = self.out_sample_rate.load(Ordering::Relaxed);
                    self.post_mix_release_frames.store((level_release_sec.clamp(0.0, 12.0) * out_sr as f32).round() as u64, Ordering::Release);
                    // Rate settlement is a separate same-frame PlaybackRate boundary;
                    // a post-mix glide must retain B's non-unity endpoint here.
                    self.finish_mix(event_tx);
                }
            }
            BoundaryKind::PlaybackRate { epoch, rate } => {
                if self.load_epoch.load(Ordering::Acquire) == epoch {
                    self.mix_effective_rate_bits.store(rate.to_bits(), Ordering::Release);
                }
            }
            BoundaryKind::AutoMixRate { from_epoch, to_epoch, a_rate, b_rate } => {
                let audible = self.load_epoch.load(Ordering::Acquire);
                if self.mix_rg_override.load(Ordering::Acquire) && (audible == from_epoch || audible == to_epoch) {
                    self.mix_effective_rate_bits.store(if audible == from_epoch { a_rate } else { b_rate }.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }

    fn commit_track_handoff(
        &self,
        from_epoch: u64,
        to_epoch: u64,
        duration_ms: u64,
        position_us: u64,
        rg_gain: f32,
        replay_gain: Option<ReplayGainInfo>,
    ) -> bool {
        if self.load_epoch.load(Ordering::Acquire) != from_epoch || self.decode_epoch.load(Ordering::Acquire) != to_epoch {
            return false;
        }
        self.position_us.store(position_us, Ordering::Release);
        self.duration_ms.store(duration_ms, Ordering::Release);
        let _ = replay_gain; // Metadata is registered off the realtime thread before publication.
        self.rg_gain_bits.store(rg_gain.to_bits(), Ordering::Release);
        self.decode_eof.store(self.next_decode_eof.load(Ordering::Acquire), Ordering::Release);
        self.ended_emitted.store(false, Ordering::Release);
        self.waiting_emitted.store(false, Ordering::Release);
        self.load_epoch.store(to_epoch, Ordering::Release);
        true
    }

    // Call with prod_pcm held. The consumer can drain concurrently: this tail
    // index includes every published frame, including callback scratch data.
    fn push_pcm(&self, prod: &mut HeapProd<f32>, samples: &[f32]) -> usize {
        let pushed = prod.push_slice(samples);
        debug_assert_eq!(pushed % 2, 0, "PCM publication must contain whole stereo frames");
        self.published_frames_total.fetch_add((pushed / 2) as u64, Ordering::Release);
        pushed
    }

    // Publish the boundary before exposing its PCM. Equal-frame entries retain
    // insertion order (Start -> Rate, Handoff -> Rate, End -> PlaybackRate).
    fn enqueue_boundary_at(
        &self,
        queue: &mut VecDeque<PendingBoundary>,
        at_frame: u64,
        kind: BoundaryKind,
        event_tx: &impl AudioEventSink,
    ) {
        match &kind {
            BoundaryKind::GaplessHandoff { to_epoch, next_replay_gain, .. }
            | BoundaryKind::AutoMixHandoff { to_epoch, next_replay_gain, .. } => self.remember_replay_gain(*to_epoch, next_replay_gain.clone()),
            _ => {}
        }
        let sequence = self.boundary_queue.next_sequence.fetch_add(1, Ordering::Relaxed) + 1;
        let boundary = PendingBoundary { sequence, at_frame, kind };
        debug_assert!(queue.back().is_none_or(|last| last.at_frame <= at_frame), "boundaries must precede their ordered PCM");
        // Publishers reserve enough slots before mutating PCM/decoder state.
        self.prod_boundaries.lock().try_push(boundary.clone()).expect("reserved boundary capacity");
        queue.push_back(boundary);
        self.next_boundary_frame.fetch_min(at_frame, Ordering::AcqRel);
        let _ = event_tx;
    }

    // Only reset/rollback/RG edits call this, holding prod_pcm + cons_pcm.
    fn rewrite_boundaries(&self, consumer: &mut PcmConsumer, queue: &VecDeque<PendingBoundary>) {
        consumer.boundaries.clear();
        let mut prod = self.prod_boundaries.lock();
        for boundary in queue { prod.try_push(boundary.clone()).expect("bounded boundary rewrite"); }
        self.next_boundary_frame.store(queue.front().map_or(u64::MAX, |b| b.at_frame), Ordering::Release);
    }

    fn commit_due_boundaries(
        &self,
        consumer: &mut PcmConsumer,
        through_frame: u64,
    ) {
        while consumer.boundaries.first().is_some_and(|boundary| boundary.at_frame <= through_frame) {
            let boundary = consumer.boundaries.try_pop().unwrap();
            self.commit_boundary(boundary.kind, &RealtimeEvents(RefCell::new(&mut consumer.events)));
            self.boundary_queue.consumed_sequence.store(boundary.sequence, Ordering::Release);
        }
        self.next_boundary_frame.store(consumer.boundaries.first().map_or(u64::MAX, |b| b.at_frame), Ordering::Release);
    }

    pub fn touch_activity(&self) {
        self.last_activity_ms
            .store(monotonic_ms(), Ordering::Relaxed);
    }
}

fn monotonic_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

enum DecodeCmd {
    Load {
        epoch: u64,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        auto_play: bool,
        cancel: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
    },
    PreloadNext {
        for_epoch: u64,
        next_epoch: u64,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        meta: PreloadTrackMeta,
    },
    UpdateNextVocalSpans {
        next_epoch: u64,
        b_vocal_spans: Vec<(f64, f64)>,
    },
    ClearNext,
    Seek {
        epoch: u64,
        sec: f64,
    },
    Stop {
        epoch: u64,
    },
    Wake,
    Shutdown,
}

enum OutputBackend {
    Cpal(Stream),
    WasapiExclusive(WasapiExclusiveStream),
}

impl OutputBackend {
    fn play(&self) -> Result<(), String> {
        match self {
            Self::Cpal(stream) => stream
                .play()
                .map_err(|e| format!("failed to start WASAPI stream: {e}")),
            Self::WasapiExclusive(stream) => stream.play(),
        }
    }

    fn pause(&self) -> Result<(), String> {
        match self {
            Self::Cpal(stream) => stream
                .pause()
                .map_err(|e| format!("failed to pause WASAPI stream: {e}")),
            Self::WasapiExclusive(stream) => stream.pause(),
        }
    }
}

struct StreamHolder {
    stream: Option<OutputBackend>,
    device_id: String,
    max_channels: bool,
    out_sr: u32,
    is_playing_hw: bool,
    exclusive_mode: bool,
    exclusive_active: bool,
    last_fallback_reason: Option<String>,
}

pub struct AudioEngine {
    shared: Arc<AudioShared>,
    audio_proxy: Arc<AudioProxy>,
    decode_tx: std_mpsc::Sender<DecodeCmd>,
    active_cancel: Mutex<(Arc<AtomicBool>, Arc<Notify>)>,
    automix_config: Mutex<AutoMixConfig>,
    analysis_cache: Arc<AnalysisCache>,
    analysis_cancel: Mutex<(Arc<AtomicBool>, Arc<Notify>)>,
    prod_pcm: Mutex<Option<HeapProd<f32>>>,
    stream_holder: Mutex<StreamHolder>,
    event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    #[cfg(test)]
    test_without_device: bool,
}

impl AudioEngine {
    // Compatibility constructor for callers without persistent storage. Device-free
    // tests build their own fixture instead of starting hardware/background threads.
    #[allow(dead_code)]
    pub fn new(
        audio_proxy: Arc<AudioProxy>,
        event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) -> Arc<Self> {
        Self::new_with_db(audio_proxy, None, event_tx)
    }

    pub fn new_with_db(
        audio_proxy: Arc<AudioProxy>,
        db: Option<Arc<SqliteDb>>,
        event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) -> Arc<Self> {
        let (spec_prod, spec_cons) = HeapRb::<f32>::new(8192).split();
        let (boundary_prod, boundary_cons) = HeapRb::new(BOUNDARY_CAPACITY).split();
        let (event_prod, event_cons) = HeapRb::new(BOUNDARY_CAPACITY + 16).split();
        let shared = Arc::new(AudioShared {
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            muted: AtomicBool::new(false),
            playback_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
            playing: AtomicBool::new(false),
            has_source: AtomicBool::new(false),
            loading: AtomicBool::new(false),
            seeking: AtomicBool::new(false),
            decode_eof: AtomicBool::new(false),
            eof_handoff_transaction: AtomicBool::new(false),
            ended_emitted: AtomicBool::new(false),
            waiting_emitted: AtomicBool::new(false),
            status_code: AtomicU8::new(0),
            error_code: AtomicU32::new(0),
            load_epoch: AtomicU64::new(0),
            decode_epoch: AtomicU64::new(0),
            next_epoch_counter: AtomicU64::new(0),
            next_preload_epoch: AtomicU64::new(0),
            gapless_enabled: AtomicBool::new(true),
            boundary_queue: BoundaryQueue::default(),
            prod_boundaries: Mutex::new(boundary_prod),
            cons_rt_events: Mutex::new(event_cons),
            deck_io: Mutex::new(DeckIoCancellations::default()),
            next_boundary_frame: AtomicU64::new(u64::MAX),
            published_frames_total: AtomicU64::new(0),
            rendered_frames_total: AtomicU64::new(0),
            pcm_reset_seq: AtomicU64::new(0),
            published_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
            mix_rollback: Mutex::new(None),
            post_tail_shadow: Mutex::new(None),
            mix_rg_override: AtomicBool::new(false),
            mix_rg_epoch: AtomicU64::new(0),
            mix_rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            mix_effective_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
            post_mix_level_bits: AtomicU32::new(1.0_f32.to_bits()),
            post_mix_release_frames: AtomicU64::new(0),
            automix_phase: AtomicU8::new(0),
            next_decode_eof: AtomicBool::new(false),
            rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            rg_config: Mutex::new(ReplayGainConfig::default()),
            track_replay_gains: Mutex::new(VecDeque::new()),
            duration_ms: AtomicU64::new(0),
            position_us: AtomicU64::new(0),
            out_sample_rate: AtomicU32::new(48000),
            spectrum_low_freq: AtomicBool::new(false),
            spectrum_full_bins: AtomicBool::new(false),
            dsp_dirty: AtomicU64::new(0),
            dsp: Mutex::new(DspParams::default()),
            cons_pcm: Mutex::new(PcmConsumer { pcm: None, boundaries: boundary_cons, events: event_prod }),
            prod_spectrum: Mutex::new(spec_prod),
            cons_spectrum: Mutex::new(spec_cons),
            stream_needs_rebuild: AtomicBool::new(false),
            last_activity_ms: AtomicU64::new(monotonic_ms()),
        });

        let (decode_tx, decode_rx) = std_mpsc::channel::<DecodeCmd>();
        let engine = Arc::new(Self {
            shared: Arc::clone(&shared),
            audio_proxy,
            decode_tx,
            active_cancel: Mutex::new((Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()))),
            automix_config: Mutex::new(AutoMixConfig::default()),
            analysis_cache: Arc::new(db.map_or_else(|| AnalysisCache::new(64), |db| AnalysisCache::with_db(64, db))),
            analysis_cancel: Mutex::new((Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()))),
            prod_pcm: Mutex::new(None),
            stream_holder: Mutex::new(StreamHolder {
                stream: None,
                device_id: "default".to_string(),
                max_channels: false,
                out_sr: 48000,
                is_playing_hw: false,
                exclusive_mode: false,
                exclusive_active: false,
                last_fallback_reason: None,
            }),
            event_tx,
            #[cfg(test)]
            test_without_device: false,
        });

        // Probe initial output sample rate quietly without starting audio callback until first play
        if let Some(sr) = probe_default_sample_rate() {
            shared.out_sample_rate.store(sr, Ordering::Relaxed);
            engine.stream_holder.lock().out_sr = sr;
        }
        engine.allocate_ring_buffer(shared.out_sample_rate.load(Ordering::Relaxed));

        let eng_dec = Arc::downgrade(&engine);
        std::thread::Builder::new()
            .name("lx-audio-decode".to_string())
            .spawn(move || decode_thread_main(eng_dec, decode_rx))
            .expect("failed to spawn lx-audio-decode thread");

        let eng_evt = Arc::downgrade(&engine);
        std::thread::Builder::new()
            .name("lx-audio-tick".to_string())
            .spawn(move || event_tick_loop(eng_evt))
            .expect("failed to spawn lx-audio-tick thread");

        engine
    }

    fn allocate_ring_buffer(&self, out_sr: u32) {
        // Resolve/rewind any decoded-ahead gapless or AutoMix handoff before
        // discarding buffered PCM and boundary records so a subsequent resync
        // seek still targets the audible track rather than stranding decode_epoch.
        let had_pending = self.shared.next_preload_epoch.load(Ordering::Acquire) != 0
            || !self.shared.boundary_queue.lock().is_empty()
            || self.shared.mix_rollback.lock().is_some();
        self.cancel_analysis();
        self.clear_pending_handoff();
        if had_pending {
            let _ = self.decode_tx.send(DecodeCmd::ClearNext);
        }

        // 2000ms stereo f32 ring buffer (~768 KiB at 48kHz) cushions decode/resampling & HTTP chunk jitter
        let frames = ((out_sr as usize) * 2).max(16384);
        let rb = HeapRb::<f32>::new(frames * 2);
        let (prod, cons) = rb.split();
        let mut producer = self.prod_pcm.lock();
        let mut consumer = self.shared.cons_pcm.lock();
        let mut boundaries = self.shared.boundary_queue.lock();
        *producer = Some(prod);
        consumer.pcm = Some(cons);
        boundaries.clear();
        consumer.boundaries.clear();
        self.shared.next_boundary_frame.store(u64::MAX, Ordering::Release);
        self.shared.published_frames_total.store(0, Ordering::Release);
        self.shared.rendered_frames_total.store(0, Ordering::Release);
        self.shared.pcm_reset_seq.fetch_add(1, Ordering::Release);
        self.shared.published_rate_bits.store(1.0_f32.to_bits(), Ordering::Release);
        self.shared.mix_rollback.lock().take();
        self.shared.post_tail_shadow.lock().take();
        self.shared.reset_mix(&self.event_tx);
    }

    fn ensure_stream_prepared(&self) -> Result<(), String> {
        #[cfg(test)]
        if self.test_without_device { return Ok(()); }
        let mut holder = self.stream_holder.lock();
        let needs_rebuild =
            self.shared.stream_needs_rebuild.swap(false, Ordering::AcqRel) || holder.stream.is_none();
        let mut need_resync_seek = false;
        if needs_rebuild {
            // Drop old stream cleanly before allocating new one
            holder.stream = None;
            holder.is_playing_hw = false;
            let preferred_sr = {
                let sr = self.shared.out_sample_rate.load(Ordering::Relaxed);
                if sr == 0 {
                    48000
                } else {
                    sr
                }
            };
            let (stream, sr, exclusive_active, fallback_reason) = open_output_backend(
                &holder.device_id,
                holder.max_channels,
                holder.exclusive_mode,
                preferred_sr,
                Arc::clone(&self.shared),
                self.event_tx.clone(),
            )?;
            holder.exclusive_active = exclusive_active;
            holder.last_fallback_reason = fallback_reason;
            let prev_sr = holder.out_sr;
            need_resync_seek = prev_sr != 0
                && prev_sr != sr
                && self.shared.has_source.load(Ordering::Acquire)
                && !self.shared.loading.load(Ordering::Acquire)
                && !self.shared.seeking.load(Ordering::Acquire)
                && !self.shared.ended_emitted.load(Ordering::Acquire);
            holder.out_sr = sr;
            self.shared
                .out_sample_rate
                .store(sr, Ordering::Release);
            if prev_sr != sr {
                self.allocate_ring_buffer(sr);
                self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
                let _ = self.decode_tx.send(DecodeCmd::Wake);
            }
            holder.stream = Some(stream);
        }
        // Seeking can wake the decoder and re-enter stream preparation; never hold
        // stream_holder while resynchronizing discarded, old-rate buffered PCM.
        drop(holder);
        if need_resync_seek {
            let pos_sec = self.shared.position_us.load(Ordering::Acquire) as f64 / 1_000_000.0;
            self.seek(pos_sec);
        }
        Ok(())
    }

    fn ensure_stream_active(&self) -> Result<(), String> {
        self.ensure_stream_prepared()?;
        let mut holder = self.stream_holder.lock();
        if !holder.is_playing_hw {
            if let Some(ref stream) = holder.stream {
                stream.play()?;
                holder.is_playing_hw = true;
            }
        }
        Ok(())
    }

    fn pause_hw_stream_if_idle(&self) {
        let mut holder = self.stream_holder.lock();
        if holder.is_playing_hw {
            if let Some(ref stream) = holder.stream {
                let _ = stream.pause();
            }
            holder.is_playing_hw = false;
        }
    }

    fn cancel_active_load(&self) {
        let mut guard = self.active_cancel.lock();
        guard.0.store(true, Ordering::Relaxed);
        guard.1.notify_waiters();
        *guard = (Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()));
        drop(guard);
        let _consumer = self.shared.cons_pcm.lock();
        let mut io = self.shared.deck_io.lock();
        if let Some(next) = io.next.take() { next.cancel(); }
        for promoted in io.promoted.drain(..) { promoted.cancel(); }
    }

    fn next_deck_io(&self, spec: &StagedNextSpec) -> Result<DeckIoCancel, String> {
        let _consumer = self.shared.cons_pcm.lock();
        if self.shared.next_preload_epoch.load(Ordering::Acquire) != spec.next_epoch
            || self.shared.load_epoch.load(Ordering::Acquire) != spec.for_epoch {
            return Err("successor canceled".into());
        }
        let mut io = self.shared.deck_io.lock();
        if let Some(next) = io.next.as_ref().filter(|next| next.epoch == spec.next_epoch) {
            return Ok(next.clone());
        }
        if let Some(previous) = io.next.take() {
            if previous.epoch == self.shared.load_epoch.load(Ordering::Acquire) { io.promoted.push(previous); }
            else { previous.cancel(); }
        }
        let next = DeckIoCancel::new(spec.next_epoch);
        io.next = Some(next.clone());
        Ok(next)
    }

    fn cancel_analysis(&self) {
        let mut guard = self.analysis_cancel.lock();
        guard.0.store(true, Ordering::Release);
        guard.1.notify_waiters();
        *guard = (Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()));
    }

    pub fn load(
        &self,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        auto_play: bool,
    ) -> u64 {
        self.cancel_active_load();
        self.shared.loading.store(true, Ordering::Release);
        self.clear_next();
        let epoch = self.shared.next_epoch_counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.load_epoch.store(epoch, Ordering::Release);
        self.shared.decode_epoch.store(epoch, Ordering::Release);
        self.shared.set_track_replay_gain(epoch, None);
        self.shared.has_source.store(!src.is_empty(), Ordering::Release);
        self.shared.loading.store(true, Ordering::Release);
        self.shared.seeking.store(false, Ordering::Release);
        self.shared.decode_eof.store(false, Ordering::Release);
        self.shared.ended_emitted.store(false, Ordering::Release);
        self.shared.waiting_emitted.store(false, Ordering::Release);
        self.shared.error_code.store(0, Ordering::Relaxed);
        self.shared.position_us.store(0, Ordering::Release);
        self.shared.duration_ms.store(0, Ordering::Release);
        self.shared.playing.store(auto_play, Ordering::Release);
        self.shared.set_status(PlaybackStatus::Loading);
        self.shared.touch_activity();

        self.discard_pcm_and_boundaries();
        let (cancel, cancel_notify) = {
            let g = self.active_cancel.lock();
            (Arc::clone(&g.0), Arc::clone(&g.1))
        };

        let _ = self.event_tx.send(AudioInternalEvent::LoadStart { epoch });
        let _ = self.decode_tx.send(DecodeCmd::Load {
            epoch,
            src,
            proxy,
            headers,
            auto_play,
            cancel,
            cancel_notify,
        });
        epoch
    }

    pub fn play(&self) -> Result<(), String> {
        self.shared.touch_activity();
        if !self.shared.has_source.load(Ordering::Acquire) {
            return Ok(());
        }
        if self.shared.status() == PlaybackStatus::Ended {
            self.seek(0.0);
        }
        self.ensure_stream_active()?;
        let was_playing = self.shared.playing.swap(true, Ordering::AcqRel);
        if !self.shared.loading.load(Ordering::Acquire) {
            self.shared.set_status(PlaybackStatus::Playing);
            if !was_playing {
                let epoch = self.shared.load_epoch.load(Ordering::Relaxed);
                let _ = self.event_tx.send(AudioInternalEvent::Playing { epoch });
            }
        }
        let _ = self.decode_tx.send(DecodeCmd::Wake);
        Ok(())
    }

    pub fn pause(&self) {
        self.shared.touch_activity();
        let was_playing = self.shared.playing.swap(false, Ordering::AcqRel);
        if self.shared.has_source.load(Ordering::Acquire)
            && !matches!(self.shared.status(), PlaybackStatus::Ended | PlaybackStatus::Error)
        {
            self.shared.set_status(PlaybackStatus::Paused);
        }
        if was_playing {
            let epoch = self.shared.load_epoch.load(Ordering::Relaxed);
            let _ = self.event_tx.send(AudioInternalEvent::Paused { epoch });
        }
    }

    pub fn stop(&self) {
        self.cancel_active_load();
        self.shared.playing.store(false, Ordering::Release);
        self.clear_next();
        let epoch = self.shared.next_epoch_counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.load_epoch.store(epoch, Ordering::Release);
        self.shared.decode_epoch.store(epoch, Ordering::Release);
        self.shared.set_track_replay_gain(epoch, None);
        let was_has = self.shared.has_source.swap(false, Ordering::AcqRel);
        self.shared.playing.store(false, Ordering::Release);
        self.shared.loading.store(false, Ordering::Release);
        self.shared.seeking.store(false, Ordering::Release);
        self.shared.decode_eof.store(false, Ordering::Release);
        self.shared.ended_emitted.store(false, Ordering::Release);
        self.shared.position_us.store(0, Ordering::Release);
        self.shared.duration_ms.store(0, Ordering::Release);
        self.shared.error_code.store(0, Ordering::Relaxed);
        self.shared.set_status(PlaybackStatus::Idle);
        self.discard_pcm_and_boundaries();
        // Do not freeze/pause the WASAPI stream here: pausing leaves 10-40ms of stale
        // driver-buffered frames that flush as a fast blip on the next play. Keeping the
        // stream running lets the output callback emit silence (with micro-fadeout) until
        // `event_tick_loop` suspends the hardware after 3s of idle.
        self.shared.touch_activity();
        let _ = self.decode_tx.send(DecodeCmd::Stop { epoch });
        if was_has {
            let _ = self.event_tx.send(AudioInternalEvent::Emptied { epoch });
        }
    }

    pub fn seek(&self, sec: f64) {
        self.shared.touch_activity();
        if !sec.is_finite() || !self.shared.has_source.load(Ordering::Acquire) {
            return;
        }
        self.shared.seeking.store(true, Ordering::Release);
        self.clear_next();
        self.shared.reset_mix(&self.event_tx);
        let dur_sec = self.shared.duration_ms.load(Ordering::Relaxed) as f64 / 1000.0;
        let clamped = if dur_sec > 0.0 {
            sec.clamp(0.0, dur_sec)
        } else {
            sec.max(0.0)
        };
        let epoch = self.shared.load_epoch.load(Ordering::Relaxed);
        self.shared.seeking.store(true, Ordering::Release);
        self.shared.decode_eof.store(false, Ordering::Release);
        self.shared.ended_emitted.store(false, Ordering::Release);
        if self.shared.status() == PlaybackStatus::Ended {
            let next = if self.shared.playing.load(Ordering::Relaxed) {
                PlaybackStatus::Playing
            } else {
                PlaybackStatus::Paused
            };
            self.shared.set_status(next);
        }
        // NOTE: do NOT overwrite `position_us` here. `apply_active_seek` owns the
        // authoritative update and only commits it when the decoder actually seeks;
        // a failed seek must keep reporting the true playback position.
        let _ = self.decode_tx.send(DecodeCmd::Seek {
            epoch,
            sec: clamped,
        });
    }

    pub fn set_gapless(&self, enabled: bool) {
        self.shared.gapless_enabled.store(enabled, Ordering::Release);
        if !enabled && !self.automix_config.lock().enabled {
            self.clear_next();
        }
    }

    pub fn set_automix(&self, enabled: bool, style: String, skip_same_album: bool) {
        let config = AutoMixConfig { enabled, style: AutoMixStyle::parse(&style), skip_same_album };
        *self.automix_config.lock() = config;
        eprintln!("[lx-audio] AutoMix {} ({})", if enabled { "enabled" } else { "disabled" }, config.style.as_str());
        if !enabled {
            self.clear_next();
            self.analysis_cache.clear();
        }
    }

    pub fn set_replay_gain(&self, mode: String, pre_amp_db: f32, prevent_clipping: bool) {
        // Rare control edit: freeze PCM and the SPSC consumer together while
        // updating gains and rebuilding pending handoffs. No callback locks RG.
        let _producer = self.prod_pcm.lock();
        let mut consumer = self.shared.cons_pcm.lock();
        let mut boundaries = self.shared.boundary_queue.lock();
        let mut config = self.shared.rg_config.lock();
        *config = ReplayGainConfig {
            mode: ReplayGainMode::parse(&mode),
            pre_amp_db: if pre_amp_db.is_nan() { 0.0 } else { pre_amp_db.clamp(-12.0, 12.0) },
            prevent_clipping,
        };
        let audible = self.shared.load_epoch.load(Ordering::Acquire);
        self.shared.rg_gain_bits.store(config.gain(self.shared.replay_gain_for(audible).as_ref()).to_bits(), Ordering::Release);
        if self.shared.mix_rg_override.load(Ordering::Acquire) {
            let from_epoch = self.shared.mix_rg_epoch.load(Ordering::Relaxed);
            let gain = config.gain(self.shared.replay_gain_for(from_epoch).as_ref());
            self.shared.mix_rg_gain_bits.store(gain.to_bits(), Ordering::Release);
        }
        for boundary in boundaries.iter_mut() {
            match &mut boundary.kind {
                BoundaryKind::AutoMixStart { from_epoch, rg_gain, .. } => {
                    *rg_gain = config.gain(self.shared.replay_gain_for(*from_epoch).as_ref());
                }
                BoundaryKind::GaplessHandoff { next_rg_gain, next_replay_gain, .. }
                | BoundaryKind::AutoMixHandoff { next_rg_gain, next_replay_gain, .. } => {
                    *next_rg_gain = config.gain(next_replay_gain.as_ref());
                }
                _ => {}
            }
        }
        if let Some(shadow) = self.shared.mix_rollback.lock().as_mut() {
            shadow.prune(self.shared.rendered_frames_total.load(Ordering::Acquire));
            if let Some(rg) = shadow.replay_gain.as_mut() {
                rg.update(*config);
                if !shadow.mix_pcm.is_empty() {
                    if let Some(cons) = consumer.as_mut() {
                        let consumed = self.shared.rendered_frames_total.load(Ordering::Relaxed);
                        let offset = (shadow.first_backup_frame - consumed) as usize * 2;
                        // Both endpoints are frozen: edit occupied samples in place,
                        // including a ring wrap between the two stereo channels.
                        let (front, back) = cons.as_mut_slices();
                        let mut output = front.iter_mut().chain(back.iter_mut()).skip(offset);
                        rg.correction = shadow.previous_b_correction;
                        for (frame, correction) in shadow.b_corrections.iter_mut().enumerate() {
                            *correction = rg.next();
                            for ch in 0..2 {
                                let i = frame * 2 + ch;
                                *output.next().expect("queued mix shadow must match unread PCM") =
                                    shadow.mix_pcm[i] + shadow.b_mix_pcm[i] * (*correction - 1.0);
                            }
                        }
                        // The absolute frame tail is unchanged by this control rewrite.
                        let end_frame = shadow.first_backup_frame + shadow.b_corrections.len() as u64;
                        for boundary in boundaries.iter_mut().filter(|boundary| boundary.at_frame == end_frame) {
                            if let BoundaryKind::AutoMixEnd { level_match_linear, level_release_sec, rendered_b_rg, .. } = &mut boundary.kind {
                                *rendered_b_rg = rg.base_b_gain * rg.correction / *level_match_linear;
                                *level_release_sec = rg.plan.b_level_release_sec as f32;
                            }
                        }
                    }
                }
            }
        }
        if let Some(shadow) = self.shared.post_tail_shadow.lock().as_mut() {
            if let Some(cons) = consumer.as_mut() {
                let new_b_rg = config.gain(self.shared.replay_gain_for(shadow.epoch).as_ref());
                // A queued End can acquire a different level-match endpoint
                // during the overlap rewrite above. Match that same release in
                // both queued tail PCM and subsequent decoder publications.
                let mix_rg = boundaries.iter().find_map(|boundary| match boundary.kind {
                    BoundaryKind::AutoMixStart { to_epoch, rg_gain, .. } if to_epoch == shadow.epoch => Some(rg_gain),
                    _ => None,
                }).unwrap_or_else(|| f32::from_bits(self.shared.mix_rg_gain_bits.load(Ordering::Acquire)));
                let new_level = boundaries.iter().find_map(|boundary| match boundary.kind {
                    BoundaryKind::AutoMixEnd { epoch, level_match_linear, level_release_sec, rendered_b_rg } if epoch == shadow.epoch => {
                        let initial = (level_match_linear * rendered_b_rg * mix_rg / new_b_rg.max(1e-6)).clamp(1e-6, 1024.0);
                        let frames = (level_release_sec.clamp(0.0, 12.0) * self.shared.out_sample_rate.load(Ordering::Relaxed) as f32).round() as u64;
                        Some((initial.ln(), frames))
                    }
                    _ => None,
                });
                shadow.rewrite(cons, self.shared.rendered_frames_total.load(Ordering::Acquire), Some(new_b_rg), new_level);
            }
        }
        self.shared.rewrite_boundaries(&mut consumer, &boundaries);
    }

    // Backward-compatible Rust entry point retained for existing callers/tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn preload_next(
        &self,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
    ) -> u64 {
        self.preload_next_with_meta(src, proxy, headers, PreloadTrackMeta::default())
    }

    pub fn preload_next_with_meta(
        &self,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        meta: PreloadTrackMeta,
    ) -> u64 {
        // Queue edits replace even a successor that has already been decoded.
        self.clear_next();
        let next_epoch = self.shared.next_epoch_counter.fetch_add(1, Ordering::AcqRel) + 1;
        let for_epoch = {
            let _consumer = self.shared.cons_pcm.lock();
            self.shared.next_preload_epoch.store(next_epoch, Ordering::Release);
            self.shared.load_epoch.load(Ordering::Acquire)
        };
        let _ = self.decode_tx.send(DecodeCmd::PreloadNext { for_epoch, next_epoch, src, proxy, headers, meta });
        next_epoch
    }

    pub fn clear_next(&self) -> u64 {
        self.cancel_analysis();
        let audible = self.clear_pending_handoff();
        let _ = self.decode_tx.send(DecodeCmd::ClearNext);
        audible
    }

    pub fn update_next_vocal_spans(&self, next_epoch: u64, b_vocal_spans: Vec<(f64, f64)>) {
        let _ = self.decode_tx.send(DecodeCmd::UpdateNextVocalSpans { next_epoch, b_vocal_spans });
    }

    fn clear_pending_handoff(&self) -> u64 {
        self.clear_pending_handoff_if(None)
    }

    fn clear_pending_handoff_if(&self, expected_next_epoch: Option<u64>) -> u64 {
        // Rare exclusive rewrite: prod -> cons -> boundaries. Neither cancellation
        // nor decoder-owner selection may be visible while a callback can commit B.
        let mut producer = self.prod_pcm.lock();
        let mut consumer = self.shared.cons_pcm.lock();
        let mut boundaries = self.shared.boundary_queue.lock();
        if expected_next_epoch.is_some_and(|epoch| self.shared.next_preload_epoch.load(Ordering::Acquire) != epoch) {
            return self.shared.load_epoch.load(Ordering::Acquire);
        }
        let consumed = self.shared.rendered_frames_total.load(Ordering::Acquire);
        let audible = self.shared.load_epoch.load(Ordering::Acquire);
        if let Some(mut shadow) = self.shared.post_tail_shadow.lock().take() {
            if let Some(cons) = consumer.as_mut() { shadow.rewrite(cons, consumed, None, None); }
        }
        let cancelled_overlap = self.shared.mix_rg_override.load(Ordering::Acquire)
            || boundaries.iter().any(|boundary| matches!(boundary.kind,
                BoundaryKind::AutoMixStart { .. } | BoundaryKind::AutoMixHandoff { .. } | BoundaryKind::AutoMixEnd { .. }));
        let current_rate = f32::from_bits(self.shared.mix_effective_rate_bits.load(Ordering::Acquire));
        let mut rates = vec![(0_u64, 0_u8, current_rate)];
        for boundary in boundaries.iter() {
            if let BoundaryKind::PlaybackRate { epoch, rate } = boundary.kind {
                if epoch == audible { rates.push((boundary.at_frame.saturating_sub(consumed), 2, rate)); }
            }
        }
        if let Some(rollback) = self.shared.mix_rollback.lock().take() {
            if let (Some(prod), Some(cons)) = (producer.as_mut(), consumer.as_mut()) {
                let leading_frames = rollback.start_frame.saturating_sub(consumed).min((cons.occupied_len() / 2) as u64);
                let mut keep = vec![0.0; leading_frames as usize * 2];
                cons.pop_slice(&mut keep);
                let overlap_start = consumed.max(rollback.start_frame);
                let skip = overlap_start.saturating_sub(rollback.first_backup_frame) as usize * 2;
                let backup = if audible == rollback.from_epoch { &rollback.a_pcm } else { &rollback.b_pcm };
                let overlap_samples = backup.len().saturating_sub(skip).min(cons.occupied_len());
                let overlap_end = overlap_start + (overlap_samples / 2) as u64;
                rates.retain(|(frame, priority, _)| *priority != 2 || *frame < leading_frames || *frame >= overlap_end.saturating_sub(consumed));
                let mut frame = rollback.first_backup_frame;
                for span in &backup.clock {
                    let end = frame + span.frames;
                    if end > overlap_start && frame < overlap_end {
                        rates.push((frame.max(overlap_start) - consumed, 3, span.rate));
                    }
                    frame = end;
                }
                if cancelled_overlap { rates.push((overlap_end.saturating_sub(consumed), 1, 1.0)); }
                let crossfade_frames = (self.shared.out_sample_rate.load(Ordering::Relaxed) as usize / 50).max(1);
                let crossfade = leading_frames == 0 && self.shared.mix_rg_override.load(Ordering::Acquire);
                let rg = f32::from_bits(self.shared.rg_gain_bits.load(Ordering::Acquire)).max(1e-6);
                let mix_rg = f32::from_bits(self.shared.mix_rg_gain_bits.load(Ordering::Acquire));
                for (index, original) in backup.samples.iter().skip(skip).take(overlap_samples).enumerate() {
                    let mixed = cons.try_pop().unwrap_or(0.0);
                    let p = ((index / 2 + 1) as f32 / crossfade_frames as f32).min(1.0);
                    keep.push(if crossfade { mixed * mix_rg / rg * (1.0 - p) + original * p } else { *original });
                }
                if audible == rollback.to_epoch {
                    while let Some(sample) = cons.try_pop() { keep.push(sample); }
                } else {
                    cons.clear();
                    self.shared.decode_epoch.store(rollback.from_epoch, Ordering::Release);
                    self.shared.decode_eof.store(false, Ordering::Release);
                }
                debug_assert!(keep.len() <= prod.vacant_len());
                self.shared.push_pcm(prod, &keep);
            }
        } else if let Some((from_epoch, keep_frames)) = boundaries.iter().find_map(|b| match b.kind {
            BoundaryKind::GaplessHandoff { from_epoch, .. } => Some((from_epoch, b.at_frame.saturating_sub(consumed))),
            _ => None,
        }) {
            if audible == from_epoch {
                self.shared.decode_epoch.store(from_epoch, Ordering::Release);
                if let (Some(prod), Some(cons)) = (producer.as_mut(), consumer.as_mut()) {
                    let keep_samples = (keep_frames.min((cons.occupied_len() / 2) as u64) as usize) * 2;
                    let mut tail = vec![0.0; keep_samples];
                    cons.pop_slice(&mut tail);
                    cons.clear();
                    self.shared.push_pcm(prod, &tail);
                }
                self.shared.decode_eof.store(true, Ordering::Release);
            }
        }
        boundaries.clear();
        consumer.boundaries.clear();
        self.shared.next_boundary_frame.store(u64::MAX, Ordering::Release);
        let kept_frames = producer.as_ref().map_or(0, |prod| (prod.occupied_len() / 2) as u64);
        self.shared.published_frames_total.store(consumed + kept_frames, Ordering::Release);
        rates.retain(|(frame, _, _)| *frame <= kept_frames);
        // Merely staging the next song must not snap an active post-mix glide.
        // Only an actual overlap rollback needs a unity continuation boundary.
        if cancelled_overlap { rates.push((kept_frames, 1, 1.0)); }
        rates.sort_by_key(|(frame, priority, _)| (*frame, *priority));
        let mut previous_rate = current_rate;
        for (frame, _, rate) in rates {
            if (rate - previous_rate).abs() > 1e-4 || (rate == 1.0 && previous_rate != 1.0) {
                self.shared.enqueue_boundary_at(&mut boundaries, consumed + frame, BoundaryKind::PlaybackRate { epoch: audible, rate }, &self.event_tx);
                previous_rate = rate;
            }
        }
        self.shared.published_rate_bits.store(previous_rate.to_bits(), Ordering::Release);
        self.shared.next_decode_eof.store(false, Ordering::Release);
        self.shared.finish_mix(&self.event_tx);
        let mut io = self.shared.deck_io.lock();
        if let Some(next) = io.next.take() {
            if next.epoch == audible { io.promoted.push(next); } else { next.cancel(); }
        }
        // Publish last, with PCM, epochs, clock boundaries and I/O ownership final.
        self.shared.next_preload_epoch.store(0, Ordering::Release);
        audible
    }

    fn discard_pcm_and_boundaries(&self) {
        let _producer = self.prod_pcm.lock();
        let mut consumer = self.shared.cons_pcm.lock();
        let mut boundaries = self.shared.boundary_queue.lock();
        if let Some(cons) = consumer.as_mut() { cons.clear(); }
        boundaries.clear();
        consumer.boundaries.clear();
        self.shared.next_boundary_frame.store(u64::MAX, Ordering::Release);
        self.shared.published_frames_total.store(0, Ordering::Release);
        self.shared.rendered_frames_total.store(0, Ordering::Release);
        self.shared.pcm_reset_seq.fetch_add(1, Ordering::Release);
        self.shared.published_rate_bits.store(1.0_f32.to_bits(), Ordering::Release);
        self.shared.mix_rollback.lock().take();
        self.shared.post_tail_shadow.lock().take();
        self.shared.reset_mix(&self.event_tx);
    }

    pub fn set_volume(&self, volume: f32) {
        let clamped = if volume.is_nan() {
            0.0
        } else {
            volume.clamp(0.0, 1.0)
        };
        self.shared
            .volume_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
    }

    pub fn set_mute(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_playback_rate(&self, rate: f32) {
        let clamped = if rate.is_nan() { 1.0 } else { rate.clamp(0.5, 2.0) };
        self.shared
            .playback_rate_bits
            .store(clamped.to_bits(), Ordering::Relaxed);
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.playback_rate = clamped;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn set_preserves_pitch(&self, preserves: bool) {
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.preserves_pitch = preserves;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn set_pitch_shifter(&self, val: f32) {
        let clamped = if val.is_nan() { 1.0 } else { val.clamp(0.5, 1.5) };
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.pitch_factor = clamped;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn set_eq(&self, gains: [f32; 10]) {
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.eq_gains = gains;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn set_panner(&self, enabled: bool, sound_r: f32, speed: f32) {
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.panner_enable = enabled;
            dsp.panner_sound_r = sound_r;
            dsp.panner_speed = speed;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn set_convolution(&self, wav_bytes: Option<Vec<u8>>, main_gain: f32, send_gain: f32) {
        {
            let mut dsp = self.shared.dsp.lock();
            if wav_bytes.is_some() {
                dsp.convolver.wav_bytes = wav_bytes;
            } else if send_gain == 0.0 && main_gain == 1.0 {
                // caller can pass None with main=1, send=0 to clear, or Some vs gain-only
            }
            dsp.convolver.main_gain = main_gain;
            dsp.convolver.send_gain = send_gain;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn clear_convolution(&self) {
        {
            let mut dsp = self.shared.dsp.lock();
            dsp.convolver.wav_bytes = None;
            dsp.convolver.main_gain = 1.0;
            dsp.convolver.send_gain = 0.0;
            dsp.version += 1;
        }
        self.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        let _ = self.decode_tx.send(DecodeCmd::Wake);
    }

    pub fn list_devices(&self) -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.description().ok().map(|desc| desc.name().to_string()))
            .unwrap_or_default();
        let mut list = vec![AudioDeviceInfo {
            device_id: "default".to_string(),
            label: "默认设备".to_string(),
            is_default: true,
        }];
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                let label = d
                    .description()
                    .map(|desc| desc.name().to_string())
                    .unwrap_or_else(|_| d.to_string());
                let id_str = d
                    .id()
                    .map(|id| format!("{id:?}"))
                    .unwrap_or_else(|_| label.clone());
                list.push(AudioDeviceInfo {
                    device_id: if label.is_empty() { id_str } else { label.clone() },
                    is_default: !default_name.is_empty() && label == default_name,
                    label,
                });
            }
        }
        list
    }

    pub fn set_device(&self, device_id_or_label: String) -> Result<(), String> {
        let next = if device_id_or_label.trim().is_empty() {
            "default".to_string()
        } else {
            device_id_or_label
        };
        let mut holder = self.stream_holder.lock();
        if holder.device_id == next
            && !self.shared.stream_needs_rebuild.load(Ordering::Acquire)
            && holder.stream.is_some()
        {
            return Ok(());
        }
        holder.device_id = next;
        let was_active = holder.is_playing_hw;
        holder.stream = None;
        holder.is_playing_hw = false;
        drop(holder);

        if was_active || self.shared.playing.load(Ordering::Relaxed) {
            self.ensure_stream_active()?;
        }
        Ok(())
    }

    pub fn set_exclusive_mode(&self, enabled: bool) -> Result<ExclusiveModeResult, String> {
        let was_active;
        {
            let mut holder = self.stream_holder.lock();
            holder.exclusive_mode = enabled;
            was_active = holder.is_playing_hw;
            // Drop the old backend completely before creating the new one so the exclusive
            // device handle is fully released (Drop joins the output thread) before reopening.
            holder.stream = None;
            holder.is_playing_hw = false;
            holder.exclusive_active = false;
            holder.last_fallback_reason = None;
        }

        if was_active || self.shared.playing.load(Ordering::Relaxed) {
            self.ensure_stream_active()?;
        }

        let holder = self.stream_holder.lock();
        Ok(ExclusiveModeResult {
            exclusive_requested: holder.exclusive_mode,
            exclusive_active: holder.exclusive_active,
            sample_rate: holder.out_sr,
            fallback_reason: holder.last_fallback_reason.clone(),
        })
    }

    pub fn set_max_channels(&self, enable: bool) -> Result<(), String> {
        let mut holder = self.stream_holder.lock();
        if holder.max_channels == enable {
            return Ok(());
        }
        holder.max_channels = enable;
        let was_active = holder.is_playing_hw;
        holder.stream = None;
        holder.is_playing_hw = false;
        drop(holder);
        if was_active || self.shared.playing.load(Ordering::Relaxed) {
            self.ensure_stream_active()?;
        }
        Ok(())
    }

    pub fn set_spectrum_mode(&self, low_freq: bool, full_bins: bool) {
        self.shared
            .spectrum_low_freq
            .store(low_freq, Ordering::Relaxed);
        self.shared
            .spectrum_full_bins
            .store(full_bins, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> AudioSnapshot {
        let err = self.shared.error_code.load(Ordering::Relaxed);
        AudioSnapshot {
            epoch: self.shared.load_epoch.load(Ordering::Acquire),
            status: self.shared.status(),
            position_ms: self.shared.position_us.load(Ordering::Acquire) / 1000,
            duration_ms: self.shared.duration_ms.load(Ordering::Acquire),
            playback_rate: self.shared.effective_playback_rate(),
            user_playback_rate: f32::from_bits(self.shared.playback_rate_bits.load(Ordering::Relaxed)),
            volume: f32::from_bits(self.shared.volume_bits.load(Ordering::Relaxed)),
            muted: self.shared.muted.load(Ordering::Relaxed),
            has_source: self.shared.has_source.load(Ordering::Acquire),
            error_code: if err == 0 { None } else { Some(err) },
        }
    }

    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
            && matches!(self.shared.status(), PlaybackStatus::Playing | PlaybackStatus::Loading)
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.cancel_active_load();
        self.cancel_analysis();
        let _ = self.decode_tx.send(DecodeCmd::Shutdown);
        self.pause_hw_stream_if_idle();
        self.stream_holder.lock().stream = None;
    }
}

fn find_cpal_device(device_id_or_label: &str) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    if device_id_or_label == "default" || device_id_or_label.is_empty() {
        return host
            .default_output_device()
            .ok_or_else(|| "no default audio output device".to_string());
    }
    if let Ok(devs) = host.output_devices() {
        let mut by_prefix = None;
        for d in devs {
            let label = d
                .description()
                .map(|desc| desc.name().to_string())
                .unwrap_or_else(|_| d.to_string());
            let id_dbg = d
                .id()
                .map(|id| format!("{id:?}"))
                .unwrap_or_default();
            if label == device_id_or_label || id_dbg == device_id_or_label {
                return Ok(d);
            }
            if by_prefix.is_none()
                && !label.is_empty()
                && (label.contains(device_id_or_label) || device_id_or_label.contains(&label))
            {
                by_prefix = Some(d);
            }
        }
        if let Some(d) = by_prefix {
            return Ok(d);
        }
    }
    host.default_output_device()
        .ok_or_else(|| "no audio output device available".to_string())
}

fn probe_default_sample_rate() -> Option<u32> {
    let host = cpal::default_host();
    let dev = host.default_output_device()?;
    let cfg = dev.default_output_config().ok()?;
    Some(cfg.sample_rate())
}

fn build_cpal_output_stream(
    device_id: &str,
    max_channels: bool,
    shared: Arc<AudioShared>,
    event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
) -> Result<(Stream, u32), String> {
    let device = find_cpal_device(device_id)?;
    let default_cfg = device
        .default_output_config()
        .map_err(|e| format!("failed to query default output config: {e}"))?;
    let sample_format = default_cfg.sample_format();
    let sample_rate = default_cfg.sample_rate();
    let channels = if max_channels {
        default_cfg.channels().max(2)
    } else {
        default_cfg.channels().min(2).max(1)
    };
    let config = StreamConfig {
        channels,
        sample_rate,
        buffer_size: cpal::BufferSize::Default,
    };

    let err_shared = Arc::clone(&shared);
    let err_tx = event_tx.clone();
    let err_cb = move |err: cpal::Error| {
        eprintln!("[lx-audio] stream error: {err}");
        err_shared
            .stream_needs_rebuild
            .store(true, Ordering::Release);
        let _ = err_tx.send(AudioInternalEvent::DeviceChanged);
    };

    let stream = match sample_format {
        SampleFormat::F32 => build_typed_stream::<f32>(&device, config, channels, sample_rate, shared, event_tx, err_cb),
        SampleFormat::I16 => build_typed_stream::<i16>(&device, config, channels, sample_rate, shared, event_tx, err_cb),
        SampleFormat::U16 => build_typed_stream::<u16>(&device, config, channels, sample_rate, shared, event_tx, err_cb),
        SampleFormat::I32 => build_typed_stream::<i32>(&device, config, channels, sample_rate, shared, event_tx, err_cb),
        other => Err(format!("unsupported sample format: {other:?}")),
    }?;
    Ok((stream, sample_rate))
}

/// Opens the requested output backend: WASAPI exclusive when enabled (with seamless fallback
/// to the cpal shared-mode stream on any failure), otherwise the cpal shared-mode stream.
///
/// Returns `(backend, sample_rate, exclusive_active, fallback_reason)`.
fn open_output_backend(
    device_id: &str,
    max_channels: bool,
    exclusive_mode: bool,
    preferred_sr: u32,
    shared: Arc<AudioShared>,
    event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
) -> Result<(OutputBackend, u32, bool, Option<String>), String> {
    if !exclusive_mode {
        let (stream, sr) =
            build_cpal_output_stream(device_id, max_channels, shared, event_tx)?;
        return Ok((OutputBackend::Cpal(stream), sr, false, None));
    }

    let preferred_sr = if preferred_sr == 0 { 48000 } else { preferred_sr };
    // Filled in once `open` reports the negotiated hardware rate; the stream starts paused
    // so the render callback cannot run before we store it.
    let negotiated_sr = Arc::new(AtomicU32::new(0));
    let fill_sr = Arc::clone(&negotiated_sr);
    let fill_shared = Arc::clone(&shared);
    let fill_tx = event_tx.clone();
    let mut render_state: Option<StereoRenderState> = None;
    let fill = move |out_stereo: &mut [f32]| {
        let sr = fill_sr.load(Ordering::Acquire);
        let state = render_state.get_or_insert_with(|| {
            StereoRenderState::new(if sr == 0 { preferred_sr } else { sr })
        });
        state.render_stereo_f32(out_stereo, &fill_shared, &fill_tx);
    };

    let invalid_shared = Arc::clone(&shared);
    let invalid_tx = event_tx.clone();
    let on_invalidated = move |msg: String| {
        eprintln!("[lx-audio] WASAPI exclusive stream invalidated: {msg}");
        invalid_shared
            .stream_needs_rebuild
            .store(true, Ordering::Release);
        let _ = invalid_tx.send(AudioInternalEvent::DeviceChanged);
    };

    match WasapiExclusiveStream::open(device_id, preferred_sr, fill, on_invalidated) {
        Ok((stream, sr)) => {
            negotiated_sr.store(sr, Ordering::Release);
            Ok((OutputBackend::WasapiExclusive(stream), sr, true, None))
        }
        Err(err) => {
            eprintln!("[lx-audio] WASAPI exclusive failed ({err}), falling back to shared mode");
            let (stream, sr) =
                build_cpal_output_stream(device_id, max_channels, shared, event_tx)?;
            Ok((OutputBackend::Cpal(stream), sr, false, Some(err)))
        }
    }
}

/// Shared stereo PCM render state machine used by both the cpal shared-mode callback and the
/// WASAPI exclusive-mode callback, guaranteeing identical fade/underrun/clock/event behavior.
struct StereoRenderState {
    sample_rate: u32,
    gain_cur: f32,
    limiter: LookaheadPeakLimiter,
    limiter_pending_frames: usize,
    level_match_cur: f32,
    level_match_start_ln: f32,
    level_match_total_frames: u64,
    level_match_remaining: u64,
    pcm_reset_seq: u64,
    last_out_l: f32,
    last_out_r: f32,
    underrun_frames_acc: usize,
    waiting_hysteresis_frames: usize,
    frac_ns: f64,
    clock_epoch: u64,
    mix_rg_was_overridden: bool,
    tap_scratch: Vec<f32>,
    pop_scratch: Vec<f32>,
}

/// Maps UI linear volume `[0.0, 1.0]` to a psychoacoustic perceptual gain `[0.0, 1.0]`.
/// Quadratic power law (`v^2`) puts 50% at `-12 dB` (~perceived half-loudness),
/// 20% at `-28 dB`, 10% at `-40 dB`, and preserves bit-exact `1.0` at 100%.
#[inline]
fn perceptual_volume_gain(vol: f32) -> f32 {
    if vol.is_nan() {
        return 0.0;
    }
    let v = vol.clamp(0.0, 1.0);
    if v <= 0.0001 {
        0.0
    } else if v >= 0.9999 {
        1.0
    } else {
        v * v
    }
}

impl StereoRenderState {
    fn new(sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(1);
        Self {
            sample_rate,
            gain_cur: 0.0_f32,
            limiter: LookaheadPeakLimiter::new(sample_rate),
            limiter_pending_frames: 0,
            level_match_cur: 1.0,
            level_match_start_ln: 0.0,
            level_match_total_frames: 0,
            level_match_remaining: 0,
            pcm_reset_seq: u64::MAX,
            last_out_l: 0.0_f32,
            last_out_r: 0.0_f32,
            underrun_frames_acc: 0usize,
            waiting_hysteresis_frames: (sample_rate as usize / 10).max(512),
            frac_ns: 0.0_f64,
            clock_epoch: u64::MAX,
            mix_rg_was_overridden: false,
            tap_scratch: Vec::with_capacity(8192),
            pop_scratch: vec![0.0; 8192],
        }
    }

    fn reset_level_match_release(&mut self) {
        self.level_match_cur = 1.0;
        self.level_match_start_ln = 0.0;
        self.level_match_total_frames = 0;
        self.level_match_remaining = 0;
    }

    fn start_level_match_release(&mut self, initial_level: f32, total_frames: u64) {
        if total_frames == 0 || !initial_level.is_finite() || initial_level <= 0.0
            || (initial_level - 1.0).abs() <= 1e-6 {
            self.reset_level_match_release();
            return;
        }
        // Keep the exact mixed endpoint for the first solo frame; ln/exp need
        // not round-trip bit-exactly. Progress advances only after rendering.
        self.level_match_cur = initial_level;
        self.level_match_start_ln = initial_level.ln();
        self.level_match_total_frames = total_frames;
        self.level_match_remaining = total_frames;
    }

    #[inline]
    fn advance_level_match_release(&mut self) {
        let previous_level = self.level_match_cur;
        self.level_match_remaining = self.level_match_remaining.saturating_sub(1);
        if self.level_match_total_frames == 0 || self.level_match_remaining == 0 {
            self.reset_level_match_release();
        } else {
            let elapsed = self.level_match_total_frames.saturating_sub(self.level_match_remaining);
            // Double-precision progress avoids tiny backward steps near unity
            // when long releases quantize the smoothstep polynomial to f32.
            self.level_match_cur = post_mix_level_at(self.level_match_start_ln, elapsed, self.level_match_total_frames);
        }
        // Rebase AFTER this frame so the dB-domain S curve is not smoothed a
        // second time by the common volume/ReplayGain envelope.
        self.gain_cur *= self.level_match_cur / previous_level;
    }

    fn advance_position(&mut self, shared: &AudioShared, frames: usize) {
        let rate = shared.effective_playback_rate() as f64;
        self.frac_ns += (frames as f64 / self.sample_rate as f64) * rate * 1_000_000_000.0;
        if self.frac_ns >= 1000.0 {
            let add_us = (self.frac_ns / 1000.0).floor() as u64;
            self.frac_ns -= (add_us as f64) * 1000.0;
            let dur_us = shared.duration_ms.load(Ordering::Relaxed).saturating_mul(1000);
            let prev = shared.position_us.fetch_add(add_us, Ordering::Relaxed);
            if dur_us > 0 && prev.saturating_add(add_us) > dur_us {
                shared.position_us.store(dur_us, Ordering::Relaxed);
            }
        }
    }

    fn commit_boundaries_through(
        &mut self,
        shared: &AudioShared,
        through_frame: u64,
        consumer: &mut PcmConsumer,
    ) {
        shared.commit_due_boundaries(consumer, through_frame);
        let epoch = shared.load_epoch.load(Ordering::Acquire);
        if self.clock_epoch != epoch {
            self.frac_ns = 0.0;
            self.clock_epoch = epoch;
        }
    }

    fn sync_pcm_reset(&mut self, shared: &AudioShared) {
        let seq = shared.pcm_reset_seq.load(Ordering::Acquire);
        if self.pcm_reset_seq != seq {
            if self.pcm_reset_seq != u64::MAX {
                self.gain_cur = 0.0;
                self.mix_rg_was_overridden = false;
            }
            self.pcm_reset_seq = seq;
            self.frac_ns = 0.0;
            self.reset_level_match_release();
            self.limiter.reset();
            self.limiter_pending_frames = 0;
        }
    }

    /// Renders arbitrarily sized callbacks using fixed, preallocated scratch.
    fn render_stereo_f32(
        &mut self,
        out_stereo: &mut [f32],
        shared: &AudioShared,
        event_tx: &tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) {
        let even_len = out_stereo.len() & !1;
        for chunk in out_stereo[..even_len].chunks_mut(8192) {
            self.render_stereo_chunk(chunk, shared, event_tx);
        }
        out_stereo[even_len..].fill(0.0);
    }

    fn render_stereo_chunk(
        &mut self,
        out_stereo: &mut [f32],
        shared: &AudioShared,
        _event_tx: &tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) {
        let frames_total = out_stereo.len() / 2;
        if frames_total == 0 {
            return;
        }

        let reset_level_envelope = shared.loading.load(Ordering::Acquire)
            || shared.seeking.load(Ordering::Acquire)
            || shared.ended_emitted.load(Ordering::Acquire);
        let is_playing = shared.playing.load(Ordering::Acquire) && !reset_level_envelope;
        let vol = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
        let muted = shared.muted.load(Ordering::Relaxed);
        let volume_gain = if is_playing && !muted {
            perceptual_volume_gain(vol)
        } else {
            0.0
        };
        self.sync_pcm_reset(shared);
        let audible_epoch = shared.load_epoch.load(Ordering::Acquire);
        if self.clock_epoch != audible_epoch {
            self.clock_epoch = audible_epoch;
            self.frac_ns = 0.0;
        }

        if !is_playing {
            let fade = frames_total.min(32);
            if fade > 0 && (self.last_out_l.abs() > 1e-5 || self.last_out_r.abs() > 1e-5) {
                for frame_idx in 0..fade {
                    let k = 1.0 - ((frame_idx + 1) as f32 / fade as f32);
                    out_stereo[frame_idx * 2] = self.last_out_l * k;
                    out_stereo[frame_idx * 2 + 1] = self.last_out_r * k;
                }
                for s in &mut out_stereo[fade * 2..] {
                    *s = 0.0;
                }
            } else {
                out_stereo.fill(0.0);
            }
            self.last_out_l = 0.0;
            self.last_out_r = 0.0;
            self.gain_cur = 0.0;
            if reset_level_envelope {
                self.reset_level_match_release();
            }
            self.limiter.reset();
            self.limiter_pending_frames = 0;
            self.underrun_frames_acc = 0;
            return;
        }

        let mut frames_popped = 0usize;
        let mut ring_empty_after = false;
        self.tap_scratch.clear();
        let need_spectrum = shared.spectrum_low_freq.load(Ordering::Relaxed)
            || shared.spectrum_full_bins.load(Ordering::Relaxed);

        // Only rare reset/rollback transactions contend with this guard. Keep it
        // through clock updates so those transactions include in-flight scratch.
        // Steady-state publishers never acquire cons_pcm.
        let mut cons_guard = shared.cons_pcm.try_lock();
        // Reserve outbox space for every possible boundary before consuming PCM.
        if cons_guard.as_ref().is_some_and(|guard| guard.events.vacant_len() < guard.boundaries.occupied_len() + 4) {
            cons_guard = None;
        }
        if let Some(cons) = cons_guard.as_mut().and_then(|guard| guard.as_mut()) {
            // A seek may have completed between the initial snapshot and this guard.
            self.sync_pcm_reset(shared);
            let avail_frames = cons.occupied_len() / 2;
            let take_frames = avail_frames.min(frames_total);
            if take_frames > 0 {
                let needed_samples = take_frames * 2;
                let popped = cons.pop_slice(&mut self.pop_scratch[..needed_samples]);
                frames_popped = popped / 2;
            }
            ring_empty_after = cons.is_empty();
        }

        let mut frame_start = 0;
        loop {
            let cur = shared.rendered_frames_total.load(Ordering::Relaxed);
            let next_b = cons_guard.as_ref().and_then(|guard| guard.boundaries.first()).map_or(u64::MAX, |boundary| boundary.at_frame);
            if cons_guard.is_some() && next_b != u64::MAX && next_b <= cur {
                self.commit_boundaries_through(shared, cur, cons_guard.as_mut().unwrap());
                continue;
            }
            if frame_start == frames_popped { break; }
            let segment_frames = if next_b != u64::MAX {
                (frames_popped - frame_start).min(next_b.saturating_sub(cur) as usize)
            } else {
                frames_popped - frame_start
            };
            let overridden = shared.mix_rg_override.load(Ordering::Acquire);
            let track_rg = f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire));
            if overridden != self.mix_rg_was_overridden {
                // A and the normalized mix share one smoothed RG envelope. Only
                // the B-relative endpoint needs rebasing when returning to solo PCM.
                if overridden {
                    self.reset_level_match_release();
                } else {
                    let initial_level = f32::from_bits(shared.post_mix_level_bits.swap(1.0_f32.to_bits(), Ordering::AcqRel));
                    let total_frames = shared.post_mix_release_frames.swap(0, Ordering::AcqRel);
                    self.start_level_match_release(initial_level, total_frames);
                    let mix_rg = f32::from_bits(shared.mix_rg_gain_bits.load(Ordering::Acquire)).max(1e-6);
                    self.gain_cur *= track_rg * self.level_match_cur / mix_rg;
                }
                self.mix_rg_was_overridden = overridden;
            }
            let rg_gain = if overridden { f32::from_bits(shared.mix_rg_gain_bits.load(Ordering::Acquire)) } else { track_rg };
            for frame_idx in frame_start..frame_start + segment_frames {
                let target_gain = volume_gain * rg_gain * self.level_match_cur;
                let l = self.pop_scratch[frame_idx * 2];
                let r = self.pop_scratch[frame_idx * 2 + 1];
                // Smooth volume AND ReplayGain, including transitions inside a callback.
                self.gain_cur += (target_gain - self.gain_cur) * 0.015;
                if (target_gain - self.gain_cur).abs() < 1e-5 {
                    self.gain_cur = target_gain;
                }
                let (out_l, out_r) = self.limiter.process_frame(l * self.gain_cur, r * self.gain_cur);
                self.last_out_l = out_l;
                self.last_out_r = out_r;
                out_stereo[frame_idx * 2] = out_l;
                out_stereo[frame_idx * 2 + 1] = out_r;
                if need_spectrum {
                    let vis_g = if muted { 0.0 } else { vol * rg_gain * self.level_match_cur };
                    self.tap_scratch.push(l * vis_g);
                    self.tap_scratch.push(r * vis_g);
                }
                if !overridden && (self.level_match_remaining > 0 || self.level_match_cur != 1.0) {
                    self.advance_level_match_release();
                }
            }
            self.advance_position(shared, segment_frames);
            let after = shared.rendered_frames_total.fetch_add(segment_frames as u64, Ordering::Release) + segment_frames as u64;
            frame_start += segment_frames;
            if next_b != u64::MAX && after >= next_b {
                // Boundaries and PCM share the same nonblocking consumer guard.
                self.commit_boundaries_through(shared, after, cons_guard.as_mut().unwrap());
            }
        }

        if frames_popped > 0 { self.limiter_pending_frames = self.limiter.latency_frames(); }
        let mut frames_written = frames_popped;
        if frames_written < frames_total && self.limiter_pending_frames > 0 {
            // Emit the delayed limiter lookahead before underrun/contention fadeout
            // or EOF, without advancing the source clock for the limiter's latency.
            let drain = self.limiter_pending_frames.min(frames_total - frames_written);
            let tail = &mut out_stereo[frames_written * 2..(frames_written + drain) * 2];
            tail.fill(0.0);
            self.limiter.process_interleaved(tail);
            if let Some(last) = tail.chunks_exact(2).last() {
                self.last_out_l = last[0];
                self.last_out_r = last[1];
            }
            self.limiter_pending_frames -= drain;
            frames_written += drain;
        }
        if frames_written < frames_total {
            // Micro-fadeout over up to 32 frames on underrun/EOF so discontinuity never clicks
            let rem = frames_total - frames_written;
            let fade = rem.min(32);
            if fade > 0 && (self.last_out_l.abs() > 1e-5 || self.last_out_r.abs() > 1e-5) {
                for step in 0..fade {
                    let k = 1.0 - ((step + 1) as f32 / fade as f32);
                    let frame_idx = frames_written + step;
                    out_stereo[frame_idx * 2] = self.last_out_l * k;
                    out_stereo[frame_idx * 2 + 1] = self.last_out_r * k;
                }
                for s in &mut out_stereo[(frames_written + fade) * 2..] {
                    *s = 0.0;
                }
            } else {
                for s in &mut out_stereo[frames_written * 2..] {
                    *s = 0.0;
                }
            }
            self.last_out_l = 0.0;
            self.last_out_r = 0.0;
            self.gain_cur = 0.0;
            self.limiter.reset();
            self.limiter_pending_frames = 0;
        }

        if need_spectrum && !self.tap_scratch.is_empty() {
            if let Some(mut sp) = shared.prod_spectrum.try_lock() {
                let _ = sp.push_slice(&self.tap_scratch);
            }
        }

        if frames_popped > 0 {
            self.underrun_frames_acc = 0;
            if shared.waiting_emitted.swap(false, Ordering::AcqRel) {
                shared.set_status(PlaybackStatus::Playing);
                let epoch = shared.load_epoch.load(Ordering::Relaxed);
                if let Some(guard) = cons_guard.as_mut() { RealtimeEvents(RefCell::new(&mut guard.events)).send(AudioInternalEvent::Playing { epoch }); }
            }
        } else if shared.decode_eof.load(Ordering::Acquire) && ring_empty_after {
            if self.limiter_pending_frames == 0 {
                if let Some(guard) = cons_guard.as_mut() {
                    if guard.boundaries.is_empty() { shared.try_finish_if_drained(&RealtimeEvents(RefCell::new(&mut guard.events))); }
                }
            }
        } else if !shared.decode_eof.load(Ordering::Acquire) {
            self.underrun_frames_acc = self.underrun_frames_acc.saturating_add(frames_total);
            if self.underrun_frames_acc >= self.waiting_hysteresis_frames
                && !shared.waiting_emitted.swap(true, Ordering::AcqRel)
            {
                let epoch = shared.load_epoch.load(Ordering::Relaxed);
                if let Some(guard) = cons_guard.as_mut() { RealtimeEvents(RefCell::new(&mut guard.events)).send(AudioInternalEvent::Waiting { epoch }); }
            }
        }
    }
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: u16,
    sample_rate: u32,
    shared: Arc<AudioShared>,
    event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    err_cb: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let out_ch = channels as usize;
    let mut render_state = StereoRenderState::new(sample_rate);
    let mut stereo_scratch = vec![0.0_f32; 8192];

    device
        .build_output_stream(
            config,
            move |output: &mut [T], _: &OutputCallbackInfo| {
                for output_chunk in output.chunks_mut(out_ch.max(1) * 4096) {
                    let frames = output_chunk.len() / out_ch.max(1);
                    render_state.render_stereo_f32(&mut stereo_scratch[..frames * 2], &shared, &event_tx);
                    for frame in 0..frames {
                        write_stereo_frame(output_chunk, out_ch, frame, stereo_scratch[frame * 2], stereo_scratch[frame * 2 + 1]);
                    }
                }
            },
            err_cb,
            None,
        )
        .map_err(|e| format!("failed to build WASAPI output stream: {e}"))
}

#[inline]
fn write_stereo_frame<T>(output: &mut [T], out_ch: usize, frame_idx: usize, out_l: f32, out_r: f32)
where
    T: SizedSample + FromSample<f32>,
{
    let base = frame_idx * out_ch;
    if out_ch == 1 {
        output[base] = T::from_sample(0.5 * (out_l + out_r));
    } else {
        output[base] = T::from_sample(out_l);
        output[base + 1] = T::from_sample(out_r);
        for ch in 2..out_ch {
            output[base + ch] = T::EQUILIBRIUM;
        }
    }
}

fn decode_thread_main(engine_weak: std::sync::Weak<AudioEngine>, rx: std_mpsc::Receiver<DecodeCmd>) {
    let mut current_cmd: Option<DecodeCmd> = None;

    loop {
        let cmd = match current_cmd.take() {
            Some(c) => c,
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            },
        };
        let Some(engine) = engine_weak.upgrade() else {
            break;
        };

        match cmd {
            DecodeCmd::Shutdown => break,
            DecodeCmd::Stop { .. } | DecodeCmd::Wake | DecodeCmd::Seek { .. }
            | DecodeCmd::PreloadNext { .. } | DecodeCmd::UpdateNextVocalSpans { .. } | DecodeCmd::ClearNext => continue,
            DecodeCmd::Load {
                epoch,
                src,
                proxy,
                headers,
                auto_play,
                cancel,
                cancel_notify,
            } => {
                if src.is_empty() || engine.shared.load_epoch.load(Ordering::Acquire) != epoch {
                    continue;
                }
                let next = run_track_session(
                    &engine,
                    &rx,
                    epoch,
                    src,
                    proxy,
                    headers,
                    auto_play,
                    cancel,
                    cancel_notify,
                );
                current_cmd = next;
            }
        }
    }
}

enum DecoderRead {
    Samples { sample_rate: u32, position_sec: Option<f64> },
    Eof,
    Interrupted,
    Fatal(String),
}

enum ActiveDecoder {
    Symphonia {
        format: Box<dyn symphonia::core::formats::FormatReader>,
        decoder: Box<dyn symphonia::core::codecs::Decoder>,
        track_id: u32,
        sample_buf: Option<SampleBuffer<f32>>,
        sample_spec: Option<SignalSpec>,
        fallback_sr: u32,
    },
    MediaFoundation {
        decoder: MfAudioDecoder,
        scratch: Vec<f32>,
    },
}

struct CuedPcm {
    position_sec: f64,
    sample_rate: u32,
    pcm: Vec<f32>,
}

// Keep the suffix of the packet containing the cue, at an exact stereo frame.
fn trim_cue_chunk(pcm: &mut Vec<f32>, start_sec: f64, target_sec: f64, sr: u32) -> Result<Option<f64>, String> {
    let sr = sr.max(1) as f64;
    if !start_sec.is_finite() || !target_sec.is_finite() || start_sec > target_sec + 1.0 / sr {
        return Err("cue overshot target".into());
    }
    let discard = ((target_sec - start_sec).max(0.0) * sr).round() as usize;
    if discard >= pcm.len() / 2 { pcm.clear(); return Ok(None); }
    pcm.drain(..discard * 2);
    Ok(Some(start_sec + discard as f64 / sr))
}

impl ActiveDecoder {
    fn next_stereo_chunk(&mut self, stereo_out: &mut Vec<f32>, cancel: &AtomicBool) -> DecoderRead {
        stereo_out.clear();
        match self {
            ActiveDecoder::Symphonia {
                format,
                decoder,
                track_id,
                sample_buf,
                sample_spec,
                fallback_sr,
            } => loop {
                if cancel.load(Ordering::Relaxed) {
                    return DecoderRead::Interrupted;
                }
                match format.next_packet() {
                    Ok(packet) => {
                        if packet.track_id() != *track_id {
                            continue;
                        }
                        match decoder.decode(&packet) {
                            Ok(decoded) => {
                                let spec = *decoded.spec();
                                let sr = if spec.rate > 0 { spec.rate } else { *fallback_sr }.max(8000);
                                let ch_cnt = spec.channels.count().max(1);
                                let cap_frames = decoded.capacity().max(decoded.frames());
                                let need_new = sample_buf
                                    .as_ref()
                                    .is_none_or(|sb| sb.capacity() < cap_frames * ch_cnt)
                                    || sample_spec.as_ref() != Some(&spec);
                                if need_new {
                                    *sample_buf =
                                        Some(SampleBuffer::<f32>::new(cap_frames as u64, spec));
                                    *sample_spec = Some(spec);
                                }
                                let sb = sample_buf.as_mut().unwrap();
                                sb.copy_interleaved_ref(decoded);
                                push_interleaved_to_stereo(sb.samples(), ch_cnt, stereo_out);
                                if stereo_out.is_empty() {
                                    continue;
                                }
                                // A reset decoder may consume packets without producing
                                // PCM (Vorbis overlap priming). Timestamp the packet that
                                // actually produced this buffer, never seeked.actual_ts.
                                let position_sec = format.tracks().iter().find(|track| track.id == *track_id)
                                    .and_then(|track| {
                                        let ts = packet.ts().checked_sub(track.codec_params.start_ts)?;
                                        let time = track.codec_params.time_base?.calc_time(ts);
                                        Some(time.seconds as f64 + time.frac)
                                    });
                                return DecoderRead::Samples { sample_rate: sr, position_sec };
                            }
                            Err(SymphoniaError::DecodeError(_)) => {
                                if cancel.load(Ordering::Relaxed) {
                                    return DecoderRead::Interrupted;
                                }
                                continue;
                            }
                            Err(SymphoniaError::IoError(ref io_err))
                                if matches!(
                                    io_err.kind(),
                                    std::io::ErrorKind::Interrupted
                                        | std::io::ErrorKind::ConnectionAborted
                                ) || cancel.load(Ordering::Relaxed) =>
                            {
                                return DecoderRead::Interrupted;
                            }
                            Err(SymphoniaError::IoError(ref io_err))
                                if io_err.kind() == std::io::ErrorKind::UnexpectedEof =>
                            {
                                return DecoderRead::Eof;
                            }
                            Err(e) => {
                                if cancel.load(Ordering::Relaxed) {
                                    return DecoderRead::Interrupted;
                                }
                                return DecoderRead::Fatal(format!("symphonia decode err: {e}"));
                            }
                        }
                    }
                    Err(SymphoniaError::IoError(ref io_err))
                        if matches!(
                            io_err.kind(),
                            std::io::ErrorKind::Interrupted
                                | std::io::ErrorKind::ConnectionAborted
                        ) || cancel.load(Ordering::Relaxed) =>
                    {
                        return DecoderRead::Interrupted;
                    }
                    Err(SymphoniaError::IoError(ref io_err))
                        if io_err.kind() == std::io::ErrorKind::UnexpectedEof =>
                    {
                        return DecoderRead::Eof;
                    }
                    Err(SymphoniaError::ResetRequired) => {
                        if cancel.load(Ordering::Relaxed) {
                            return DecoderRead::Interrupted;
                        }
                        decoder.reset();
                    }
                    Err(e) => {
                        if cancel.load(Ordering::Relaxed) {
                            return DecoderRead::Interrupted;
                        }
                        return DecoderRead::Fatal(format!("symphonia packet err: {e}"));
                    }
                }
            },
            ActiveDecoder::MediaFoundation { decoder, scratch } => {
                if cancel.load(Ordering::Relaxed) {
                    return DecoderRead::Interrupted;
                }
                match decoder.read_packet(scratch) {
                    Ok(MfPacketResult::Samples {
                        sample_rate,
                        channels,
                        ..
                    }) => {
                        push_interleaved_to_stereo(scratch, channels.max(1), stereo_out);
                        DecoderRead::Samples {
                            sample_rate: sample_rate.max(8000),
                            position_sec: None,
                        }
                    }
                    Ok(MfPacketResult::Eof) => DecoderRead::Eof,
                    Err(e) => {
                        if cancel.load(Ordering::Relaxed) {
                            DecoderRead::Interrupted
                        } else {
                            DecoderRead::Fatal(e)
                        }
                    }
                }
            }
        }
    }

    fn cue_to(&mut self, target_sec: f64, cancel: &AtomicBool) -> Result<CuedPcm, String> {
        if !target_sec.is_finite() || target_sec < 0.0 || cancel.load(Ordering::Acquire) {
            return Err("invalid or canceled AutoMix cue".into());
        }
        const MAX_PREROLL_SEC: f64 = 0.5;
        let mut pcm = Vec::new();
        // A second, earlier seek supplies overlap state when a direct seek's
        // first *output* packet is already beyond the cue. Both attempts remain
        // inside one bounded window; unverified timestamps fail closed to gapless.
        for seek_sec in [target_sec, (target_sec - MAX_PREROLL_SEC).max(0.0)] {
            match self {
                ActiveDecoder::Symphonia { format, decoder, track_id, .. } => {
                    let params = &format.tracks().iter().find(|track| track.id == *track_id)
                        .ok_or("cue track unavailable")?.codec_params;
                    let time_base = params.time_base.ok_or("cue timestamp time base unavailable")?;
                    let time = Time::new(seek_sec.trunc() as u64, seek_sec.fract());
                    let ts = time_base.calc_timestamp(time).checked_add(params.start_ts).ok_or("cue timestamp overflow")?;
                    let seek_to = || SeekTo::TimeStamp { ts, track_id: *track_id };
                    format.seek(SeekMode::Accurate, seek_to())
                        .or_else(|_| format.seek(SeekMode::Coarse, seek_to()))
                        .map_err(|e| format!("AutoMix cue seek failed: {e}"))?;
                    decoder.reset();
                }
                ActiveDecoder::MediaFoundation { .. } => {
                    return Err("Media Foundation precise cue timestamp unavailable; use gapless".into());
                }
            }
            let mut previous_end: Option<f64> = None;
            let mut decoded_sec = 0.0;
            for _ in 0..4096 {
                if cancel.load(Ordering::Acquire) { return Err("AutoMix cue canceled".into()); }
                match self.next_stereo_chunk(&mut pcm, cancel) {
                    DecoderRead::Samples { sample_rate, position_sec } => {
                        let start = position_sec.filter(|sec| sec.is_finite()).ok_or("cue PCM timestamp unavailable")?;
                        let tolerance = 1.0 / sample_rate.max(1) as f64;
                        if start > target_sec + tolerance { break; }
                        if target_sec - start > MAX_PREROLL_SEC + tolerance
                            || previous_end.is_some_and(|end| (start - end).abs() > tolerance)
                        {
                            return Err("AutoMix cue outside bounded or continuous preroll".into());
                        }
                        let duration = pcm.len() as f64 / 2.0 / sample_rate.max(1) as f64;
                        previous_end = Some(start + duration);
                        if let Some(position_sec) = trim_cue_chunk(&mut pcm, start, target_sec, sample_rate)? {
                            return Ok(CuedPcm { position_sec, sample_rate, pcm });
                        }
                        decoded_sec += duration;
                        if decoded_sec > MAX_PREROLL_SEC + tolerance { break; }
                    }
                    DecoderRead::Eof => return Err("AutoMix cue reached EOF".into()),
                    DecoderRead::Interrupted => return Err("AutoMix cue interrupted".into()),
                    DecoderRead::Fatal(message) => return Err(message),
                }
            }
        }
        Err("AutoMix cue preroll limit exceeded".into())
    }

    fn seek(&mut self, sec: f64) -> bool {
        match self {
            ActiveDecoder::Symphonia {
                format,
                decoder,
                track_id,
                ..
            } => {
                let s_whole = sec.trunc().max(0.0) as u64;
                let s_frac = sec.max(0.0).fract();
                let ok = format
                    .seek(
                        SeekMode::Accurate,
                        SeekTo::Time {
                            time: Time::new(s_whole, s_frac),
                            track_id: Some(*track_id),
                        },
                    )
                    .is_ok()
                    || format
                        .seek(
                            SeekMode::Coarse,
                            SeekTo::Time {
                                time: Time::new(s_whole, s_frac),
                                track_id: Some(*track_id),
                            },
                        )
                        .is_ok();
                if ok {
                    decoder.reset();
                }
                ok
            }
            ActiveDecoder::MediaFoundation { decoder, .. } => decoder.seek(sec).is_ok(),
        }
    }
}

fn push_interleaved_to_stereo(raw: &[f32], ch_cnt: usize, stereo_buf: &mut Vec<f32>) {
    stereo_buf.clear();
    if ch_cnt == 1 {
        stereo_buf.reserve(raw.len() * 2);
        for &s in raw {
            stereo_buf.push(s);
            stereo_buf.push(s);
        }
    } else if ch_cnt == 2 {
        stereo_buf.extend_from_slice(raw);
    } else {
        stereo_buf.reserve((raw.len() / ch_cnt) * 2);
        for frame in raw.chunks_exact(ch_cnt) {
            stereo_buf.push(frame[0]);
            stereo_buf.push(frame[1]);
        }
    }
}

struct OpenedDecoder {
    decoder: ActiveDecoder,
    in_sr: u32,
    duration_ms: u64,
    first_pcm: Vec<f32>,
    first_eof: bool,
}

fn open_raw_media_source(
    src: &str,
    proxy: &Option<ProxyConfig>,
    headers: &Option<HashMap<String, String>>,
    engine: &Arc<AudioEngine>,
    cancel: &Arc<AtomicBool>,
    cancel_notify: &Arc<Notify>,
) -> Result<(Box<dyn symphonia::core::io::MediaSource>, Option<String>), (u32, String)> {
    let ap = Arc::clone(&engine.audio_proxy);
    let cancel_cl = Arc::clone(cancel);
    let notify_cl = Arc::clone(cancel_notify);
    let opened = tauri::async_runtime::block_on(async {
        let notified = cancel_notify.notified();
        tokio::pin!(notified);
        if cancel.load(Ordering::Acquire) {
            return Err("stream canceled".to_string());
        }
        tokio::select! {
            r = open_audio_source(
                src,
                proxy.clone(),
                headers.clone(),
                ap,
                cancel_cl,
                notify_cl,
            ) => r,
            _ = &mut notified => Err("stream canceled".to_string()),
        }
    })
    .map_err(|e| (4u32, e))?;

    match opened {
        OpenedSource::Local { path, ext_hint } => {
            let file = File::open(&path)
                .map_err(|_| (4u32, format!("open failed: {}", path.display())))?;
            let len = file.metadata().map(|m| m.len()).unwrap_or(0);
            Ok((Box::new(StreamedMediaSource::from_file(file, len)), ext_hint))
        }
        OpenedSource::Stream { source, ext_hint } => Ok((Box::new(source), ext_hint)),
    }
}

fn try_open_symphonia_primed(
    media_source: Box<dyn symphonia::core::io::MediaSource>,
    ext_hint: Option<&str>,
    cancel: &AtomicBool,
) -> Result<OpenedDecoder, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("stream canceled".to_string());
    }
    let mss = MediaSourceStream::new(media_source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = ext_hint {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| {
            if cancel.load(Ordering::Relaxed) {
                "stream canceled".to_string()
            } else {
                format!("probe failed ({}): {e}", ext_hint.unwrap_or("none"))
            }
        })?;

    let format = probed.format;
    let Some(track) = format
        .default_track()
        .filter(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        .or_else(|| {
            format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec != symphonia::core::codecs::CODEC_TYPE_NULL)
        })
        .cloned()
    else {
        return Err("no decodable audio track".to_string());
    };

    let track_id = track.id;
    let in_sr = track.codec_params.sample_rate.unwrap_or(44100).max(8000);
    let duration_ms = track
        .codec_params
        .n_frames
        .and_then(|nf| {
            track
                .codec_params
                .time_base
                .map(|tb| tb.calc_time(nf))
                .map(|t| t.seconds * 1000 + ((t.frac * 1000.0).round() as u64))
        })
        .or_else(|| {
            track
                .codec_params
                .n_frames
                .map(|nf| ((nf as f64 / in_sr.max(1) as f64) * 1000.0).round() as u64)
        })
        .unwrap_or(0);

    let decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("decoder init failed: {e}"))?;

    let mut active = ActiveDecoder::Symphonia {
        format,
        decoder,
        track_id,
        sample_buf: None,
        sample_spec: None,
        fallback_sr: in_sr,
    };

    let mut first_pcm = Vec::with_capacity(4096);
    match active.next_stereo_chunk(&mut first_pcm, cancel) {
        DecoderRead::Samples { sample_rate, .. } => Ok(OpenedDecoder {
            decoder: active,
            in_sr: sample_rate,
            duration_ms,
            first_pcm,
            first_eof: false,
        }),
        DecoderRead::Eof => Ok(OpenedDecoder {
            decoder: active,
            in_sr,
            duration_ms,
            first_pcm: Vec::new(),
            first_eof: true,
        }),
        DecoderRead::Interrupted => Err("interrupted".to_string()),
        DecoderRead::Fatal(e) => Err(e),
    }
}

fn try_open_mf_primed(
    media_source: Box<dyn symphonia::core::io::MediaSource>,
    ext_hint: Option<&str>,
    cancel: &AtomicBool,
) -> Result<OpenedDecoder, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("stream canceled".to_string());
    }
    let mf = MfAudioDecoder::open(media_source, ext_hint).map_err(|e| {
        if cancel.load(Ordering::Relaxed) {
            "stream canceled".to_string()
        } else {
            e
        }
    })?;
    let in_sr = mf.sample_rate().max(8000);
    let duration_ms = mf.duration_ms().unwrap_or(0);
    let mut active = ActiveDecoder::MediaFoundation {
        decoder: mf,
        scratch: Vec::with_capacity(4096),
    };
    let mut first_pcm = Vec::with_capacity(4096);
    match active.next_stereo_chunk(&mut first_pcm, cancel) {
        DecoderRead::Samples { sample_rate, .. } => Ok(OpenedDecoder {
            decoder: active,
            in_sr: sample_rate,
            duration_ms,
            first_pcm,
            first_eof: false,
        }),
        DecoderRead::Eof => Ok(OpenedDecoder {
            decoder: active,
            in_sr,
            duration_ms,
            first_pcm: Vec::new(),
            first_eof: true,
        }),
        DecoderRead::Interrupted => Err("interrupted".to_string()),
        DecoderRead::Fatal(e) => Err(e),
    }
}

struct DspPipeline {
    in_sr: u32,
    out_sr: u32,
    eq: BiquadEq,
    panner: StereoPanner,
    convolver: FftConvolver,
    scaler: SpectralTimeScaler,
    resampler: ResampleStage,
    last_dsp_ver: u64,
    loaded_ir_ptr: Option<(usize, usize)>,
    tempo_override: f64,
    pitch_override_semitones: f32,
    base_scaler_speed: f64,
    resampler_frames_in: u64,
    output_frames_out: u64,
}

impl DspPipeline {
    fn new(in_sr: u32, out_sr: u32) -> Self {
        Self {
            in_sr: in_sr.max(8000),
            out_sr: out_sr.max(8000),
            eq: BiquadEq::new(in_sr),
            panner: StereoPanner::new(out_sr),
            convolver: FftConvolver::new(),
            scaler: SpectralTimeScaler::new(in_sr),
            resampler: ResampleStage::new(in_sr, out_sr),
            last_dsp_ver: u64::MAX,
            loaded_ir_ptr: None,
            tempo_override: 1.0,
            pitch_override_semitones: 0.0,
            base_scaler_speed: 1.0,
            resampler_frames_in: 0,
            output_frames_out: 0,
        }
    }

    fn set_tempo_override(&mut self, tempo: f64) {
        self.tempo_override = if tempo.is_finite() { tempo.clamp(0.5, 2.0) } else { 1.0 };
        self.scaler.set_speed(self.base_scaler_speed * self.tempo_override);
    }

    fn set_pitch_override_semitones(&mut self, semitones: f32) {
        self.pitch_override_semitones = if semitones.is_finite() { semitones.clamp(-2.0, 2.0) } else { 0.0 };
        self.scaler.set_transpose_semitones(self.pitch_override_semitones);
    }

    fn reset(&mut self) {
        self.resampler_frames_in = 0;
        self.output_frames_out = 0;
        self.set_pitch_override_semitones(0.0);
        self.eq.reset();
        self.scaler.reset();
        self.resampler.reset();
        self.convolver.reset();
        self.panner.reset();
    }

    fn handle_input_sample_rate(&mut self, next_in_sr: u32, engine: &Arc<AudioEngine>) {
        let sr = next_in_sr.max(8000);
        if sr != self.in_sr {
            self.resampler_frames_in = 0;
            self.output_frames_out = 0;
            self.in_sr = sr;
            self.eq.set_sample_rate(sr);
            self.scaler = SpectralTimeScaler::new(sr);
            self.last_dsp_ver = u64::MAX; // force re-applying speed/rate settings cleanly
            self.sync_params(engine);
            self.scaler.set_transpose_semitones(self.pitch_override_semitones);
        }
    }

    fn sync_params(&mut self, engine: &Arc<AudioEngine>) {
        let cur_out_sr = engine.shared.out_sample_rate.load(Ordering::Relaxed);
        let dsp_ver = engine.shared.dsp_dirty.load(Ordering::Acquire);
        if dsp_ver == self.last_dsp_ver && cur_out_sr == self.out_sr {
            return;
        }
        if cur_out_sr != self.out_sr {
            self.resampler_frames_in = 0;
            self.output_frames_out = 0;
        }
        self.out_sr = cur_out_sr;
        let snapshot = {
            let g = engine.shared.dsp.lock();
            (
                g.eq_gains,
                g.panner_enable,
                g.panner_sound_r,
                g.panner_speed,
                g.convolver.main_gain,
                g.convolver.send_gain,
                g.convolver.wav_bytes.as_ref().map(|b| (b.as_ptr() as usize, b.len())),
                g.preserves_pitch,
                g.pitch_factor,
                g.playback_rate,
                g.version,
            )
        };
        self.eq.set_sample_rate(self.in_sr);
        self.eq.set_gains(snapshot.0);
        self.panner.set_sample_rate(self.out_sr);
        self.panner.set_params(snapshot.1, snapshot.2, snapshot.3);
        self.convolver.set_gains(snapshot.4, snapshot.5);
        if snapshot.6 != self.loaded_ir_ptr {
            self.loaded_ir_ptr = snapshot.6;
            let bytes_opt = engine.shared.dsp.lock().convolver.wav_bytes.clone();
            if let Some(bytes) = bytes_opt {
                let _ = self.convolver.load_wav_ir(&bytes, self.out_sr);
            } else {
                self.convolver.clear_ir();
            }
        }
        let pitch = snapshot.8.clamp(0.5, 1.5);
        let rate = snapshot.9.clamp(0.5, 2.0);
        if snapshot.7 {
            self.base_scaler_speed = (rate / pitch) as f64;
            self.resampler.set_rates(self.in_sr, self.out_sr, pitch as f64);
        } else {
            self.base_scaler_speed = 1.0;
            self.resampler.set_rates(self.in_sr, self.out_sr, rate as f64);
        }
        self.scaler.set_speed(self.base_scaler_speed * self.tempo_override);
        self.scaler.set_transpose_semitones(self.pitch_override_semitones);
        self.last_dsp_ver = snapshot.10.max(dsp_ver);
    }

    fn flush_tail(&mut self) -> Vec<f32> {
        let scaler_tail = self.scaler.process_interleaved(&[], true);
        self.resampler_frames_in += (scaler_tail.len() / 2) as u64;
        let mut tail = self.resampler.process_interleaved(&scaler_tail, true);
        self.convolver.process_interleaved(&mut tail);
        self.panner.process_interleaved(&mut tail);
        self.output_frames_out += (tail.len() / 2) as u64;
        tail
    }

    // Count Rubato input and output separately. At the unity-rate mix entry
    // this is the exact source duration retained inside the resampler; counting
    // after the scaler also avoids accumulating an earlier tempo glide's drift.
    fn buffered_source_sec(&self) -> f64 {
        (self.resampler_frames_in as f64 / f64::from(self.in_sr)
            - self.output_frames_out as f64 / f64::from(self.out_sr.max(1))).max(0.0)
    }

    fn process_chunk(&mut self, stereo_buf: &mut [f32]) -> Vec<f32> {
        self.eq.process_interleaved(stereo_buf);
        let after_scaler = self.scaler.process_interleaved(stereo_buf, false);
        self.resampler_frames_in += (after_scaler.len() / 2) as u64;
        let mut out_pcm = self.resampler.process_interleaved(&after_scaler, false);
        self.convolver.process_interleaved(&mut out_pcm);
        self.panner.process_interleaved(&mut out_pcm);
        self.output_frames_out += (out_pcm.len() / 2) as u64;
        out_pcm
    }
}

fn open_active_decoder(
    engine: &Arc<AudioEngine>,
    src: &str,
    proxy: &Option<ProxyConfig>,
    headers: &Option<HashMap<String, String>>,
    cancel: &Arc<AtomicBool>,
    cancel_notify: &Arc<Notify>,
) -> Result<OpenedDecoder, (u32, String)> {
    let (first_source, ext_hint) = open_raw_media_source(src, proxy, headers, engine, cancel, cancel_notify)?;
    let is_stream_io_failure = |msg: &str| {
        cancel.load(Ordering::Acquire)
            || ["timeout", "stream failed", "stream canceled", "connection aborted", "connect err",
                "upstream status", "unexpected content-type", "source unavailable", "interrupted"]
                .iter().any(|s| msg.contains(s))
    };
    let mut opened = try_open_symphonia_primed(first_source, ext_hint.as_deref(), cancel);
    if opened.as_ref().is_err_and(|e| !is_stream_io_failure(e)) && ext_hint.is_some() {
        if let Ok((source, _)) = open_raw_media_source(src, proxy, headers, engine, cancel, cancel_notify) {
            if let Ok(decoder) = try_open_symphonia_primed(source, None, cancel) {
                opened = Ok(decoder);
            }
        }
    }
    if opened.as_ref().is_err_and(|e| !is_stream_io_failure(e)) {
        if let Ok((source, hint)) = open_raw_media_source(src, proxy, headers, engine, cancel, cancel_notify) {
            match try_open_mf_primed(source, hint.as_deref(), cancel) {
                Ok(decoder) => {
                    eprintln!("[lx-audio] decoded via Windows Media Foundation fallback: {src}");
                    opened = Ok(decoder);
                }
                Err(mf_error) => {
                    let sym_error = opened.as_ref().err().cloned().unwrap_or_default();
                    opened = Err(format!("{sym_error}; mf fallback: {mf_error}"));
                }
            }
        }
    }
    opened.map_err(|e| (3, e))
}

fn source_replay_gain(src: &str) -> Option<ReplayGainInfo> {
    resolve_local_path(src).as_deref().and_then(read_replay_gain)
}

#[derive(Clone, Copy)]
struct SourceClock {
    decoded_base_sec: f64,
    decoded_source_frames: u64,
    decoded_source_sr: u32,
}

impl SourceClock {
    fn new(sec: f64, sample_rate: u32) -> Self {
        Self { decoded_base_sec: sec, decoded_source_frames: 0, decoded_source_sr: sample_rate.max(1) }
    }

    fn seconds(&self) -> f64 {
        self.decoded_base_sec + self.decoded_source_frames as f64 / self.decoded_source_sr as f64
    }

    fn record(&mut self, samples: usize, sample_rate: u32) {
        if sample_rate != self.decoded_source_sr {
            self.decoded_base_sec = self.seconds();
            self.decoded_source_frames = 0;
            self.decoded_source_sr = sample_rate.max(1);
        }
        self.decoded_source_frames += (samples / 2) as u64;
    }
}

// Analysis may arrive after A's planned entry. Use the first retained/unpublished
// frame, then solve output duration against A's actual source-time consumption.
fn first_unpublished_a_sec(decoded_sec: f64, retained_frames: usize, out_sr: u32) -> f64 {
    (decoded_sec - retained_frames as f64 / out_sr.max(1) as f64).max(0.0)
}

fn revalidate_mix_window(
    plan: &AutoMixPlan, decoded_sec: f64, retained_frames: usize, out_sr: u32, duration_sec: f64,
    captured_loop: Option<&DeckALoopExtender>,
) -> Option<AutoMixPlan> {
    let start = first_unpublished_a_sec(decoded_sec, retained_frames, out_sr);
    let end = plan.a_mix_end_sec.min(duration_sec);
    if !start.is_finite() || !end.is_finite() || !plan.mix_duration_sec.is_finite()
        || !plan.b_start_tempo_ratio.is_finite() || plan.b_start_tempo_ratio <= 0.0 { return None; }
    let mut result = plan.clone();
    if result.a_loop_extension.is_some_and(|ext| !retained_a_loop(&ext, start, captured_loop)) {
        result.a_loop_extension = None;
    }
    let available = end - start + result.a_loop_extension.map_or(0.0, |ext| ext.extra_duration_sec());
    if available <= 0.0 || plan.mix_duration_sec < 2.0 { return None; }
    let consume_source = |result: &mut AutoMixPlan, duration: f64| {
        (result.a_end_tempo_ratio, result.b_end_tempo_ratio, result.b_post_glide_sec) = plan_tempo_glide(plan.b_start_tempo_ratio, duration);
        result.mix_duration_sec = duration;
        let mean_rate = (0..64).map(|i| result.deck_a_tempo_at((i as f64 + 0.5) / 64.0)).sum::<f64>() / 64.0;
        duration * mean_rate
    };
    // A slowing deck can play longer than its source seconds. Start from the
    // requested output duration, then fit consumption, retaining complete loops.
    let mut duration = if result.a_loop_extension.is_some() { plan.mix_duration_sec } else { plan.mix_duration_sec.min(available) };
    if consume_source(&mut result, duration) > available {
        let (mut low, mut high) = (0.0, duration);
        for _ in 0..48 {
            let candidate = (low + high) * 0.5;
            if consume_source(&mut result, candidate) <= available { low = candidate; } else { high = candidate; }
        }
        duration = low;
    }
    if duration < 2.0 { return None; }
    consume_source(&mut result, duration);
    result.a_mix_start_sec = start;
    result.a_mix_end_sec = end;
    result.handoff_ratio = result.handoff_ratio.clamp(0.25, 0.75);
    Some(result)
}

fn retained_a_loop(plan: &LoopExtensionPlan, start_sec: f64, captured_loop: Option<&DeckALoopExtender>) -> bool {
    DeckALoopExtender::valid_plan(plan) && (start_sec <= plan.loop_start_sec
        || captured_loop.is_some_and(|capture| capture.plan == *plan && capture.has_pre_roll()))
}

fn automix_plan_context(engine: &AudioEngine, spec: &StagedNextSpec) -> PlanContext {
    let rg_config = *engine.shared.rg_config.lock();
    let a_gain = rg_config.gain(engine.shared.replay_gain_for(spec.for_epoch).as_ref());
    let b_gain = rg_config.gain(engine.shared.replay_gain_for(spec.next_epoch).as_ref());
    let dsp = engine.shared.dsp.lock();
    PlanContext { same_album: spec.meta.same_album, user_playback_rate: dsp.playback_rate, user_pitch_factor: dsp.pitch_factor,
        a_replay_gain_db: 20.0 * a_gain.max(1e-6).log10(), b_replay_gain_db: 20.0 * b_gain.max(1e-6).log10() }
}

fn replan_staged_next(engine: &AudioEngine, spec: &StagedNextSpec, earliest_sec: f64) -> AutoMixPlan {
    let config = *engine.automix_config.lock();
    let context = automix_plan_context(engine, spec);
    plan_automix_from_earliest_start(
        spec.a_analysis.as_ref(), spec.b_analysis.as_ref(), spec.duration_a_sec, spec.duration_b_sec,
        config, context,
        &spec.meta.a_vocal_spans, &spec.meta.b_vocal_spans, earliest_sec,
    )
}

fn set_staged_plan(engine: &AudioEngine, spec: &mut StagedNextSpec, plan: Option<AutoMixPlan>) {
    spec.plan = plan.filter(|plan| plan.strategy != TransitionStrategy::Gapless);
    engine.shared.automix_state(if spec.plan.is_some() { AutoMixPhase::Ready } else { AutoMixPhase::Idle },
        spec.plan.as_ref(), &engine.event_tx);
}

fn log_revised_plan(spec: &StagedNextSpec, plan: &AutoMixPlan, earliest_sec: f64) {
    eprintln!(
        "[lx-audio] AutoMix revised from_epoch={} to_epoch={} strategy={} a_start={:.3} b_start={:.3} dur_sec={:.3} first_unpublished_a_sec={earliest_sec:.3}",
        spec.for_epoch, spec.next_epoch, plan.strategy.as_str(), plan.a_mix_start_sec, plan.b_start_sec, plan.mix_duration_sec,
    );
}

fn apply_staged_analysis(engine: &AudioEngine, spec: &mut StagedNextSpec, result: AnalysisResult, earliest_sec: f64) {
    spec.a_analysis = result.a_analysis;
    spec.b_analysis = result.b_analysis;
    spec.duration_a_sec = result.duration_a_sec;
    spec.duration_b_sec = result.duration_b_sec;
    let plan = if spec.b_vocals_revised && spec.a_analysis.is_some() && spec.b_analysis.is_some() {
        let plan = replan_staged_next(engine, spec, earliest_sec);
        log_revised_plan(spec, &plan, earliest_sec);
        Some(plan)
    } else { result.plan.ok() };
    set_staged_plan(engine, spec, plan);
}

fn revise_staged_next_vocals(
    engine: &AudioEngine, staged_next: &mut Option<StagedNextSpec>, next_epoch: u64,
    b_vocal_spans: Vec<(f64, f64)>, earliest_sec: f64, can_revise: bool,
) {
    let _boundaries = engine.shared.boundary_queue.lock();
    if !can_revise || engine.shared.next_preload_epoch.load(Ordering::Acquire) != next_epoch { return; }
    let Some(spec) = staged_next.as_mut().filter(|spec| spec.next_epoch == next_epoch) else { return; };
    spec.meta.b_vocal_spans = b_vocal_spans;
    spec.b_vocals_revised = true;
    if spec.a_analysis.is_some() && spec.b_analysis.is_some() {
        let plan = replan_staged_next(engine, spec, earliest_sec);
        log_revised_plan(spec, &plan, earliest_sec);
        set_staged_plan(engine, spec, Some(plan));
    }
}

enum StagedMixWindow {
    Start(AutoMixPlan),
    Wait(AutoMixPlan),
    Gapless(&'static str),
}

fn staged_mix_window(
    engine: &AudioEngine, spec: &StagedNextSpec, decoded_sec: f64, retained_frames: usize, out_sr: u32,
    captured_loop: Option<&DeckALoopExtender>,
) -> StagedMixWindow {
    let Some(plan) = spec.plan.as_ref() else { return StagedMixWindow::Gapless("missing_plan"); };
    let context = automix_plan_context(engine, spec);
    if !engine.automix_config.lock().enabled || (context.user_playback_rate - 1.0).abs() > 0.01
        || (context.user_pitch_factor - 1.0).abs() > 0.01 { return StagedMixWindow::Gapless("playback_settings_changed"); }
    let earliest_sec = first_unpublished_a_sec(decoded_sec, retained_frames, out_sr);
    let remaining_sec = plan.a_mix_end_sec.min(spec.duration_a_sec) - earliest_sec
        + plan.a_loop_extension.filter(|ext| retained_a_loop(ext, earliest_sec, captured_loop))
            .map_or(0.0, |ext| ext.extra_duration_sec());
    let mut adjusted = revalidate_mix_window(plan, decoded_sec, retained_frames, out_sr, spec.duration_a_sec, captured_loop);
    if let Some(adjusted) = adjusted.as_mut() {
        refresh_plan_arrangement(adjusted, spec.a_analysis.as_ref(), spec.b_analysis.as_ref(), &spec.meta.b_vocal_spans, context);
    }
    if remaining_sec >= plan.mix_duration_sec * 0.70 && remaining_sec >= 4.0 {
        if let Some(adjusted) = adjusted.filter(|adjusted| adjusted.mix_duration_sec >= plan.mix_duration_sec * 0.70 && adjusted.mix_duration_sec >= 4.0) {
            return StagedMixWindow::Start(adjusted);
        }
    }
    if spec.a_analysis.is_some() && spec.b_analysis.is_some() {
        let replan = replan_staged_next(engine, spec, earliest_sec);
        if replan.strategy != TransitionStrategy::Gapless {
            eprintln!(
                "[lx-audio] AutoMix replan from_epoch={} to_epoch={} strategy={} a_start={:.3} b_start={:.3} dur_sec={:.3} first_unpublished_a_sec={earliest_sec:.3}",
                spec.for_epoch, spec.next_epoch, replan.strategy.as_str(), replan.a_mix_start_sec, replan.b_start_sec, replan.mix_duration_sec,
            );
            return if replan.a_mix_start_sec > decoded_sec + 0.05 { StagedMixWindow::Wait(replan) } else { StagedMixWindow::Start(replan) };
        }
    }
    StagedMixWindow::Gapless("late_replan_gapless")
}

// Match the callback's dB-domain smoothstep at the same post-End frame index.
fn post_mix_level_at(initial_ln: f32, elapsed_frames: u64, total_frames: u64) -> f32 {
    if total_frames == 0 || elapsed_frames >= total_frames { return 1.0; }
    let t = elapsed_frames as f64 / total_frames as f64;
    let u = (t * t * (3.0 - 2.0 * t)).clamp(0.0, 1.0) as f32;
    (initial_ln * (1.0 - u)).exp()
}

fn post_tail_b_scale(b_rg: f32, level_match: f32) -> f32 {
    let scale = b_rg * level_match;
    if scale.is_finite() && scale > 1e-6 { scale } else { 1e-6 }
}

// Decoder-owned wet return. Never moved into the hardware callback or its queue.
struct PostMixTailState {
    tail: AutoMixPostTail,
    initial_level_match_ln: f32,
    release_total_frames: u64,
    elapsed_frames: u64,
    a_rg_baked: f32,
}

impl PostMixTailState {
    fn clear(post_tail: &mut Option<Self>) { *post_tail = None; }

    fn handle_command(post_tail: &mut Option<Self>, cmd: &DecodeCmd) {
        if matches!(cmd, DecodeCmd::Seek { .. } | DecodeCmd::Stop { .. } | DecodeCmd::Load { .. } | DecodeCmd::ClearNext | DecodeCmd::Shutdown) {
            Self::clear(post_tail);
        }
    }

    fn mix_published_frames(post_tail: &mut Option<Self>, pcm: &mut ClockedPcm, count: usize, shadow: &mut PostTailShadow) {
        let Some(state) = post_tail.as_mut() else { return; };
        let mut samples = pcm.samples.iter_mut().take(count);
        while !state.tail.is_finished() {
            let (Some(l), Some(r)) = (samples.next(), samples.next()) else { break; };
            let b_level = post_mix_level_at(state.initial_level_match_ln, state.elapsed_frames, state.release_total_frames);
            let b_scale = post_tail_b_scale(shadow.published_b_rg, b_level);
            let (wet_l, wet_r) = state.tail.next_frame();
            // The transition mixer uses unity A RG; freeze its audible bus gain
            // once here, independently of B's RG and level-match release.
            let tail_l = wet_l * state.a_rg_baked;
            let tail_r = wet_r * state.a_rg_baked;
            shadow.tail_pcm.extend([tail_l, tail_r]);
            *l += tail_l / b_scale;
            *r += tail_r / b_scale;
            state.elapsed_frames += 1;
        }
        if state.tail.is_finished() { *post_tail = None; }
    }
}

struct PostMixGlide {
    plan: AutoMixPlan,
    elapsed_sec: f64,
    last_rate: f64,
}

impl PostMixGlide {
    fn required(plan: &AutoMixPlan) -> bool {
        plan.b_post_glide_sec > 0.05 && (plan.b_end_tempo_ratio - 1.0).abs() > 1e-4
    }

    fn start(plan: &AutoMixPlan, pipeline: &mut DspPipeline) -> Option<Self> {
        pipeline.set_pitch_override_semitones(0.0);
        if !Self::required(plan) { return None; }
        let last_rate = plan.deck_b_post_glide_at(0.0);
        pipeline.set_tempo_override(last_rate);
        Some(Self { plan: plan.clone(), elapsed_sec: 0.0, last_rate })
    }

    fn advance(glide: &mut Option<Self>, pipeline: &mut DspPipeline, out_frames: usize) {
        let Some(current) = glide.as_mut() else { return; };
        current.elapsed_sec += out_frames as f64 / pipeline.out_sr.max(1) as f64;
        let finished = current.elapsed_sec >= current.plan.b_post_glide_sec;
        current.last_rate = if finished { 1.0 } else { current.plan.deck_b_post_glide_at(current.elapsed_sec) };
        // The spectral scaler keeps unread lookahead and bridges to bypass at unity;
        // never flush/reset it at MixEnd or while advancing a post-mix glide.
        pipeline.set_tempo_override(current.last_rate);
        if finished { *glide = None; }
    }

    fn clear(glide: &mut Option<Self>, pipeline: &mut DspPipeline) {
        *glide = None;
        pipeline.set_pitch_override_semitones(0.0);
        pipeline.set_tempo_override(1.0);
    }
}

struct PreviousTrack {
    epoch: u64,
    io: DeckIoCancel,
    decoder: ActiveDecoder,
    pipeline: DspPipeline,
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    clock: SourceClock,
    decode_done: bool,
    clean_eof: bool,
    pending_pcm: ClockedPcm,
}

fn spawn_automix_analysis(
    engine: &AudioEngine,
    spec: &StagedNextSpec,
    src_a: &str,
    proxy_a: &Option<ProxyConfig>,
    headers_a: &Option<HashMap<String, String>>,
    duration_a_sec: f64,
) -> std_mpsc::Receiver<AnalysisResult> {
    let (tx, rx) = std_mpsc::channel();
    let config = *engine.automix_config.lock();
    let b_info = source_replay_gain(&spec.src);
    engine.shared.remember_replay_gain(spec.next_epoch, b_info.clone());
    let ctx = automix_plan_context(engine, spec);
    let (cancel, notify) = {
        let guard = engine.analysis_cancel.lock();
        (Arc::clone(&guard.0), Arc::clone(&guard.1))
    };
    let cache = Arc::clone(&engine.analysis_cache);
    let audio_proxy = Arc::clone(&engine.audio_proxy);
    let src_a = src_a.to_string();
    let proxy_a = proxy_a.clone();
    let headers_a = headers_a.clone();
    let src_b = spec.src.clone();
    let proxy_b = spec.proxy.clone();
    let headers_b = spec.headers.clone();
    let duration_b_hint = spec.meta.duration_hint_ms.map(|ms| ms as f64 / 1000.0);
    let a_lyric_spans = spec.meta.a_vocal_spans.clone();
    let b_lyric_spans = spec.meta.b_vocal_spans.clone();
    let for_epoch = spec.for_epoch;
    let next_epoch = spec.next_epoch;
    {
        let _boundaries = engine.shared.boundary_queue.lock();
        if engine.shared.next_preload_epoch.load(Ordering::Acquire) != next_epoch || cancel.load(Ordering::Acquire) {
            return rx;
        }
        engine.shared.automix_state(AutoMixPhase::Analyzing, None, &engine.event_tx);
    }
    // This is Tokio's blocking pool, entered through Tauri because the decoder
    // itself is an ordinary OS thread with no current Tokio runtime context.
    tauri::async_runtime::spawn_blocking(move || {
        let analyze = |src: &str, proxy: Option<ProxyConfig>, headers: Option<HashMap<String, String>>, kind, hint| -> Result<SegmentAnalysis, String> {
            if cancel.load(Ordering::Acquire) { return Err("audio analysis canceled".into()); }
            if let Some(cached) = cache.get(src, kind) { return Ok(cached); }
            let result = analyze_audio_source(src, proxy, headers, Arc::clone(&audio_proxy), kind, hint, Arc::clone(&cancel), Arc::clone(&notify))?;
            if cancel.load(Ordering::Acquire) { return Err("audio analysis canceled".into()); }
            cache.insert(src.to_string(), kind, result.clone());
            Ok(result)
        };
        let mut a_effective_end_sec = duration_a_sec;
        let mut a_analysis = None;
        let mut b_analysis = None;
        let mut duration_b_sec = duration_b_hint.unwrap_or(0.0);
        let result = (|| {
            // Known ineligible transitions need neither network I/O nor FFTs.
            if config.skip_same_album && ctx.same_album {
                return Ok(plan_automix(None, None, duration_a_sec, duration_b_hint.unwrap_or(0.0), config, ctx));
            }
            let outro = analyze(&src_a, proxy_a, headers_a, SegmentKind::Outro, Some(duration_a_sec))?;
            a_effective_end_sec = outro.effective_boundary_sec.max(duration_a_sec * 0.5).min(duration_a_sec);
            a_analysis = Some(outro);
            let intro = analyze(&src_b, proxy_b, headers_b, SegmentKind::Intro, duration_b_hint)?;
            if cancel.load(Ordering::Acquire) { return Err("audio analysis canceled".into()); }
            duration_b_sec = duration_b_hint.filter(|d| *d > 0.0).unwrap_or(intro.track_duration_sec);
            b_analysis = Some(intro);
            let a_vocals = merge_vocal_spans(&a_analysis.as_ref().unwrap().vocal_spans, &a_lyric_spans);
            let b_vocals = merge_vocal_spans(&b_analysis.as_ref().unwrap().vocal_spans, &b_lyric_spans);
            Ok(plan_automix_with_vocals(a_analysis.as_ref(), b_analysis.as_ref(), duration_a_sec, duration_b_sec, config, ctx, &a_vocals, &b_vocals))
        })();
        if !cancel.load(Ordering::Acquire) {
            match &result {
                Ok(plan) => eprintln!(
                    "[lx-audio] AutoMix plan from_epoch={for_epoch} to_epoch={next_epoch} style={} strategy={} a_start={:.3} a_end={:.3} cut_tail_sec={:.3} b_start={:.3} dur_sec={:.3} handoff={:.3} bpm={:?}->{:?} level_db={:.2} post_glide_sec={:.3}",
                    config.style.as_str(), plan.strategy.as_str(), plan.a_mix_start_sec, plan.a_mix_end_sec,
                    (a_effective_end_sec - plan.a_mix_end_sec).max(0.0), plan.b_start_sec, plan.mix_duration_sec,
                    plan.handoff_ratio, plan.a_bpm, plan.b_bpm, plan.b_level_match_db, plan.b_post_glide_sec,
                ),
                Err(message) => eprintln!(
                    "[lx-audio] AutoMix fallback from_epoch={for_epoch} to_epoch={next_epoch} strategy=gapless reason=analysis_failed detail={message:?}",
                ),
            }
            let _ = tx.send(AnalysisResult { for_epoch, next_epoch, plan: result, a_analysis, b_analysis, duration_a_sec, duration_b_sec });
        }
    });
    rx
}

// Decode-thread only. Retain at most eight seconds of raw stereo PCM, before
// EQ/stretch/resampling, so loop wraps never reset any of the deck's DSP state.
struct DeckALoopExtender {
    plan: LoopExtensionPlan,
    pre_roll: Vec<f32>,
    slice: Vec<f32>,
    tail_suffix: Vec<f32>,
    last_source_frame: Option<[f32; 2]>,
    sample_rate: u32,
    start_frame: u64,
    end_frame: u64,
    xfade_frames: usize,
    emitted_frames: usize,
    replay_cursor: usize,
    replay_frames_left: usize,
    tempo_guard: bool,
    eof_guard_emitted: bool,
    replaying: bool,
    done: bool,
}

impl DeckALoopExtender {
    fn valid_plan(plan: &LoopExtensionPlan) -> bool {
        plan.loop_start_sec.is_finite() && plan.loop_start_sec >= 0.0 && plan.loop_end_sec.is_finite()
            && (0.5..=8.0).contains(&(plan.loop_end_sec - plan.loop_start_sec))
            && (1..=2).contains(&plan.repeat_count)
    }

    fn new(plan: LoopExtensionPlan) -> Option<Self> {
        Self::valid_plan(&plan).then(|| Self {
            plan, pre_roll: Vec::new(), slice: Vec::new(), tail_suffix: Vec::new(),
            last_source_frame: None,
            sample_rate: 0, start_frame: 0, end_frame: 0,
            xfade_frames: 0, emitted_frames: 0, replay_cursor: 0, replay_frames_left: 0,
            tempo_guard: false, eof_guard_emitted: false, replaying: false, done: false,
        })
    }

    fn configure(&mut self, sample_rate: u32) -> Result<(), String> {
        if self.sample_rate != 0 {
            return if self.sample_rate == sample_rate { Ok(()) } else { Err("AutoMix loop source sample rate changed".into()) };
        }
        self.sample_rate = sample_rate.max(1);
        self.start_frame = (self.plan.loop_start_sec * f64::from(self.sample_rate)).round() as u64;
        self.end_frame = (self.plan.loop_end_sec * f64::from(self.sample_rate)).round() as u64;
        let frames = self.end_frame.saturating_sub(self.start_frame) as usize;
        if frames < self.sample_rate as usize / 2 || frames > self.sample_rate as usize * 8 {
            return Err("AutoMix loop exceeds its bounded capture window".into());
        }
        let ms = if self.plan.crossfade_ms.is_finite() { self.plan.crossfade_ms.clamp(10.0, 25.0) } else { 16.0 };
        self.xfade_frames = ((ms * self.sample_rate as f32 / 1000.0).round() as usize).max(2).min(frames / 4);
        self.pre_roll = Vec::with_capacity(self.xfade_frames * 2);
        self.slice = Vec::with_capacity(frames * 2);
        Ok(())
    }

    fn has_pre_roll(&self) -> bool {
        self.sample_rate > 0 && self.pre_roll.len() == self.xfade_frames * 2
    }

    // A's first retained packet may already have passed through DSP before the
    // overlap is opened. Seed its raw prefix, marking those frames as emitted.
    fn capture_chunk(&mut self, stereo: &mut Vec<f32>, clock: &SourceClock, sample_rate: u32, already_emitted: bool) -> Result<(), String> {
        self.configure(sample_rate)?;
        if let Some(last) = stereo.last_chunk::<2>() { self.last_source_frame = Some(*last); }
        let first = if clock.decoded_source_sr == sample_rate {
            ((clock.decoded_base_sec * f64::from(sample_rate)).round() as u64).saturating_add(clock.decoded_source_frames)
        } else { (clock.seconds() * f64::from(sample_rate)).round() as u64 };
        let frames = stereo.len() / 2;
        let pre_start = self.start_frame.saturating_sub(self.xfade_frames as u64);
        if self.start_frame >= self.xfade_frames as u64 && !self.has_pre_roll() {
            let expected = pre_start + (self.pre_roll.len() / 2) as u64;
            if first > expected {
                return Err("AutoMix loop capture missed its source pre-roll".into());
            }
            let from = expected.saturating_sub(first).min(frames as u64) as usize;
            let to = self.start_frame.saturating_sub(first).min(frames as u64) as usize;
            self.pre_roll.extend_from_slice(&stereo[from * 2..to * 2]);
        }
        if self.slice.is_empty() && first > self.start_frame {
            return Err("AutoMix loop capture started after its source window".into());
        }
        let prefix = self.start_frame.saturating_sub(first).min(frames as u64) as usize;
        let end = self.end_frame.saturating_sub(first).min(frames as u64) as usize;
        let count = end.saturating_sub(prefix) * 2;
        if self.slice.len() + count > (self.end_frame - self.start_frame) as usize * 2
            || self.slice.len() + count > self.sample_rate as usize * 8 * 2 {
            return Err("AutoMix loop exceeds its bounded capture window".into());
        }
        self.slice.extend_from_slice(&stereo[prefix * 2..prefix * 2 + count]);
        if end < frames { self.tail_suffix.extend_from_slice(&stereo[end * 2..]); }
        let captured = self.slice.len() / 2;
        if already_emitted {
            self.emitted_frames = captured;
            if captured > (self.end_frame - self.start_frame) as usize - self.xfade_frames {
                return Err("AutoMix loop seam was already published".into());
            }
            return Ok(());
        }
        let safe = captured.saturating_sub(self.xfade_frames).max(self.emitted_frames);
        let mut output = Vec::with_capacity(prefix * 2 + (safe - self.emitted_frames) * 2);
        output.extend_from_slice(&stereo[..prefix * 2]);
        output.extend_from_slice(&self.slice[self.emitted_frames * 2..safe * 2]);
        self.emitted_frames = safe;
        *stereo = output;
        if first.saturating_add(frames as u64) >= self.end_frame { self.begin_replay(); }
        Ok(())
    }

    fn begin_replay(&mut self) {
        let captured = self.slice.len() / 2;
        self.xfade_frames = self.xfade_frames.min(captured / 4);
        self.replay_cursor = self.emitted_frames;
        // Blend into the ORIGINAL pre-roll, then start the next pass at frame
        // zero. Every full pass is exactly L source frames, including its seam.
        // A truncated source still has the same bounded nominal supply budget.
        let nominal = (self.end_frame - self.start_frame) as usize;
        self.replay_frames_left = (nominal * (1 + usize::from(self.plan.repeat_count))).saturating_sub(self.emitted_frames);
        self.replaying = true;
    }

    fn finish_source(&mut self, output: &mut Vec<f32>) {
        if self.sample_rate > 0 && self.slice.len() / 2 >= self.sample_rate as usize / 2 {
            self.begin_replay();
        } else {
            output.extend_from_slice(&self.slice[self.emitted_frames * 2..]);
            self.emitted_frames = self.slice.len() / 2;
            self.done = true;
        }
    }

    fn replay_frame(&self, index: usize, wrap: bool) -> [f32; 2] {
        let seam_start = self.slice.len() / 2 - self.xfade_frames;
        let dry = [self.slice[index * 2], self.slice[index * 2 + 1]];
        if !wrap || index < seam_start { return dry; }
        let head = index - seam_start;
        let next = if self.has_pre_roll() { &self.pre_roll } else { &self.slice };
        // Exact endpoints preserve the natural neighbours at both joins.
        if head == 0 { return dry; }
        if head + 1 == self.xfade_frames { return [next[head * 2], next[head * 2 + 1]]; }
        let phase = head as f32 / (self.xfade_frames - 1) as f32 * std::f32::consts::FRAC_PI_2;
        let (b, a) = phase.sin_cos();
        [dry[0] * a + next[head * 2] * b, dry[1] * a + next[head * 2 + 1] * b]
    }

    fn render_repeats(&mut self, output: &mut Vec<f32>, max_frames: usize) {
        output.clear();
        let frames = self.replay_frames_left.min(max_frames);
        let slice_frames = self.slice.len() / 2;
        for _ in 0..frames {
            let index = self.replay_cursor;
            // The final repeat exits dry into loop_end and its retained suffix.
            output.extend(self.replay_frame(index, self.replay_frames_left > slice_frames - index));
            self.replay_cursor += 1;
            self.replay_frames_left -= 1;
            if self.replay_cursor == slice_frames && self.replay_frames_left > 0 {
                // Only a loop starting inside the first X frames lacks pre-roll.
                self.replay_cursor = if self.has_pre_roll() { 0 } else { self.xfade_frames };
            }
        }
        self.done = self.replay_frames_left == 0;
    }

    fn cancellation_tail(mut self) -> Vec<f32> {
        let mut output = Vec::new();
        if !self.replaying {
            output.extend_from_slice(&self.slice[self.emitted_frames * 2..]);
        } else if !self.done {
            let frames = self.slice.len() / 2;
            let remaining = frames - self.replay_cursor;
            let wrapping = self.replay_frames_left > remaining;
            if remaining <= self.xfade_frames && !wrapping {
                output.extend_from_slice(&self.slice[self.replay_cursor * 2..]);
            } else {
                // Start at the exact continuation of the queued replay, even
                // when cancellation lands inside an already blended wrap.
                let mut cursor = self.replay_cursor;
                for frame in 0..self.xfade_frames {
                    let current = self.replay_frame(cursor, wrapping);
                    let tail = (frames - self.xfade_frames + frame) * 2;
                    let phase = frame as f32 / (self.xfade_frames - 1) as f32 * std::f32::consts::FRAC_PI_2;
                    let (b, a) = phase.sin_cos();
                    output.extend(if frame == 0 { current }
                        else if frame + 1 == self.xfade_frames { [self.slice[tail], self.slice[tail + 1]] }
                        else { [current[0] * a + self.slice[tail] * b, current[1] * a + self.slice[tail + 1] * b] });
                    cursor += 1;
                    if cursor == frames { cursor = if self.has_pre_roll() { 0 } else { self.xfade_frames }; }
                }
            }
        }
        output.append(&mut self.tail_suffix);
        output
    }

    fn append_eof_guard(&mut self, output: &mut Vec<f32>) {
        if self.eof_guard_emitted { return; }
        self.eof_guard_emitted = true;
        // Finite EOF allowance for block-tempo/scaler rounding, after the dry
        // final repeat and the original suffix; it never adds another wrap.
        let last = self.last_source_frame.as_ref().or_else(|| self.slice.last_chunk::<2>());
        if let Some(last) = last {
            let frames = if self.tempo_guard { (self.sample_rate as usize / 50).max(256) + 1 } else { 1 };
            for _ in 0..frames { output.extend_from_slice(last); }
        }
    }
}

struct MixBlock {
    a: ClockedPcm,
    b: ClockedPcm,
    out: Vec<f32>,
    b_out: Vec<f32>,
    b_position_sec: f64,
}

fn quantized_loop_mix_frames(plan: &AutoMixPlan, source_sr: u32, out_sr: u32) -> u64 {
    let requested = (plan.mix_duration_sec * f64::from(out_sr)).round().max(2.0) as u64;
    let Some(ext) = plan.a_loop_extension else { return requested; };
    let source_sr = source_sr.max(1);
    let out_sr = out_sr.max(1);
    let frame_at = |sec: f64| (sec * f64::from(source_sr)).round() as u64;
    let loop_frames = frame_at(ext.loop_end_sec).saturating_sub(frame_at(ext.loop_start_sec));
    let available = frame_at(plan.a_mix_end_sec).saturating_sub(frame_at(plan.a_mix_start_sec))
        + loop_frames * u64::from(ext.repeat_count);
    if (plan.a_end_tempo_ratio - 1.0).abs() < 1e-9 {
        // Integer rational conversion cannot round the output one frame beyond
        // the quantized source budget (including 44.1 -> 48 kHz).
        return requested.min((u128::from(available) * u128::from(out_sr) / u128::from(source_sr)) as u64).max(2);
    }
    let fits = |total: u64| {
        let handoff = (total as f64 * plan.handoff_ratio).round().clamp(1.0, total.saturating_sub(1).max(1) as f64) as u64;
        let mut rendered = 0;
        let mut source = 0.0;
        while rendered < total {
            let boundary = if rendered < handoff { handoff } else { total };
            let block = ((out_sr as usize / 50).max(256) as u64).min(boundary - rendered);
            source += block as f64 * f64::from(source_sr) / f64::from(out_sr)
                * plan.deck_a_tempo_at(rendered as f64 / total as f64);
            rendered += block;
        }
        source.ceil() <= available as f64
    };
    // Match prepare_block's actual piecewise tempo, including its handoff
    // split, rather than rounding the continuous planner duration upward.
    let (mut low, mut high) = (2, requested);
    while low < high {
        let middle = low + (high - low + 1) / 2;
        if fits(middle) { low = middle; } else { high = middle - 1; }
    }
    low
}

struct DualDeckMix {
    spec: StagedNextSpec,
    plan: AutoMixPlan,
    deck_b: ActiveDecoder,
    deck_b_io: DeckIoCancel,
    deck_b_pipeline: DspPipeline,
    deck_a_q: ClockedPcm,
    a_loop_extender: Option<DeckALoopExtender>,
    deck_b_q: ClockedPcm,
    b_clock: SourceClock,
    b_eof: bool,
    b_duration_ms: u64,
    a_replay_gain: Option<ReplayGainInfo>,
    b_replay_gain: Option<ReplayGainInfo>,
    effective_b_start_sec: f64,
    b_consumed_sec: f64,
    mixer: AutoMixTransitionMixer,
    b_mixer: AutoMixTransitionMixer,
    b_relative_gain: f32,
    total_frames: u64,
    handoff_frame: u64,
    rendered_frames: u64,
    last_a_rate: f32,
    last_b_rate: f32,
    pending: Option<MixBlock>,
}

impl DualDeckMix {
    fn take_post_tail(&mut self, engine: &AudioEngine) -> Option<PostMixTailState> {
        let tail = self.mixer.take_post_tail()?;
        // Serialize this calibration with live RG rewrites of the queued End.
        let _producer = engine.prod_pcm.lock();
        let config = *engine.shared.rg_config.lock();
        let a_rg_baked = config.gain(self.a_replay_gain.as_ref());
        let b_rg = config.gain(self.b_replay_gain.as_ref()).max(1e-6);
        let shadow = engine.shared.mix_rollback.lock();
        let rg = shadow.as_ref().and_then(|shadow| shadow.replay_gain.as_ref());
        let correction = rg.map_or(1.0, |rg| rg.correction);
        let release_sec = rg.map_or(self.plan.b_level_release_sec, |rg| rg.plan.b_level_release_sec);
        let initial_level = (self.b_relative_gain * self.mixer.b_output_gain() * correction * a_rg_baked / b_rg).clamp(1e-6, 1024.0);
        Some(PostMixTailState {
            tail, initial_level_match_ln: initial_level.ln(),
            release_total_frames: ((release_sec as f32).clamp(0.0, 12.0) * self.deck_b_pipeline.out_sr as f32).round() as u64,
            elapsed_frames: 0, a_rg_baked,
        })
    }

    fn open(
        engine: &Arc<AudioEngine>,
        spec: &StagedNextSpec,
        mut plan: AutoMixPlan,
        out_sr: u32,
        a_sample_rate: u32,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if cancel.load(Ordering::Acquire) { return Err("load canceled".into()); }
        let deck_b_io = engine.next_deck_io(&spec)?;
        let mut next = open_active_decoder(engine, &spec.src, &spec.proxy, &spec.headers, &deck_b_io.flag, &deck_b_io.notify).map_err(|(_, message)| message)?;
        let b_replay_gain = source_replay_gain(&spec.src);
        let a_replay_gain = engine.shared.replay_gain_for(spec.for_epoch);
        let effective_b_start_sec = if plan.b_start_sec > 0.05 {
            let cue = next.decoder.cue_to(plan.b_start_sec, &deck_b_io.flag)?;
            next.in_sr = cue.sample_rate;
            next.first_pcm = cue.pcm;
            next.first_eof = false;
            cue.position_sec
        } else { 0.0 };
        plan.b_start_sec = effective_b_start_sec;
        let config = *engine.shared.rg_config.lock();
        let rg_a = config.gain(a_replay_gain.as_ref());
        let rg_b = config.gain(b_replay_gain.as_ref());
        update_plan_replay_gain(&mut plan, rg_a, rg_b);
        refresh_plan_arrangement(
            &mut plan, spec.a_analysis.as_ref(), spec.b_analysis.as_ref(), &spec.meta.b_vocal_spans,
            PlanContext {
                a_replay_gain_db: 20.0 * rg_a.max(1e-6).log10(),
                b_replay_gain_db: 20.0 * rg_b.max(1e-6).log10(),
                ..automix_plan_context(engine, spec)
            },
        );
        // Finalize the actual cue/arrangement before warming any pitched PCM.
        let mut deck_b_pipeline = DspPipeline::new(next.in_sr, out_sr);
        deck_b_pipeline.sync_params(engine);
        deck_b_pipeline.set_tempo_override(plan.deck_b_tempo_at(0.0));
        deck_b_pipeline.set_pitch_override_semitones(plan.deck_b_pitch_semitones_at(0.0));
        let mut b_clock = SourceClock::new(effective_b_start_sec, next.in_sr);
        b_clock.record(next.first_pcm.len(), next.in_sr);
        let mut deck_b_q = ClockedPcm::default();
        deck_b_q.extend(deck_b_pipeline.process_chunk(&mut next.first_pcm), deck_b_pipeline.tempo_override as f32);
        if next.first_eof { deck_b_q.extend(deck_b_pipeline.flush_tail(), deck_b_pipeline.tempo_override as f32); }
        let total_frames = quantized_loop_mix_frames(&plan, a_sample_rate, out_sr);
        if plan.a_loop_extension.is_some() { plan.mix_duration_sec = total_frames as f64 / f64::from(out_sr.max(1)); }
        let handoff_frame = (total_frames as f64 * plan.handoff_ratio).round().clamp(1.0, total_frames.saturating_sub(1).max(1) as f64) as u64;
        // Keep the common A gain in the realtime envelope, never baked into the
        // two-second PCM queue. Only B's relative gain belongs in the deck mixer.
        let mixer = AutoMixTransitionMixer::new(out_sr, plan.clone(), 1.0, 1.0);
        let b_mixer = AutoMixTransitionMixer::new(out_sr, plan.clone(), 1.0, 1.0);
        eprintln!(
            "[lx-audio] AutoMix exec from_epoch={} to_epoch={} style={} strategy={} profile={} a_start={:.3} a_end={:.3} b_start={:.3} exec_dur_sec={:.3} handoff={:.3} level_db={:.2} b_low_trim_db={:.2} duck_db={:.2} b_space={:.2} post_glide_sec={:.3} pitch_st={:.2} loop_rep={} beat_roll={}",
            spec.for_epoch, spec.next_epoch, engine.automix_config.lock().style.as_str(), plan.strategy.as_str(),
            plan.handoff_profile.as_str(), plan.a_mix_start_sec, plan.a_mix_end_sec, plan.b_start_sec,
            total_frames as f64 / out_sr.max(1) as f64, handoff_frame as f64 / total_frames as f64,
            plan.b_level_match_db, plan.b_low_trim_db, plan.a_vocal_duck_db, plan.b_spatial_entry,
            plan.b_post_glide_sec, plan.b_pitch_shift_semitones,
            plan.a_loop_extension.map_or(0, |ext| ext.repeat_count), plan.a_beat_roll.is_some(),
        );
        let a_loop_extender = plan.a_loop_extension.and_then(DeckALoopExtender::new);
        Ok(Self {
            spec: spec.clone(), plan, deck_b: next.decoder, deck_b_io, deck_b_pipeline,
            deck_a_q: ClockedPcm::default(), a_loop_extender, deck_b_q, b_clock, b_eof: next.first_eof,
            b_duration_ms: next.duration_ms, a_replay_gain, b_replay_gain,
            effective_b_start_sec, b_consumed_sec: 0.0,
            mixer, b_mixer, b_relative_gain: rg_b / rg_a.max(1e-6), total_frames, handoff_frame, rendered_frames: 0,
            last_a_rate: 1.0, last_b_rate: 1.0, pending: None,
        })
    }

    fn restore_pending(&mut self) {
        self.deck_b_pipeline.set_pitch_override_semitones(0.0);
        if let Some(block) = self.pending.take() {
            self.deck_a_q.prepend(block.a);
            self.deck_b_q.prepend(block.b);
        }
    }

    fn restore_a_loop_tail(&mut self, pipeline: &mut DspPipeline) {
        if let Some(ext) = self.a_loop_extender.take() {
            // The replay cursor follows queued raw input even after a full
            // wrap; emitted_frames only describes the original capture pass.
            let mut tail = ext.cancellation_tail();
            if !tail.is_empty() {
                self.deck_a_q.extend(pipeline.process_chunk(&mut tail), pipeline.tempo_override as f32);
            }
        }
    }

    // Exactly one bounded output block. Commands are handled by the enclosing
    // session between blocks, including while output is full or playback paused.
    fn prepare_block(
        &mut self,
        engine: &Arc<AudioEngine>,
        active: &mut ActiveDecoder,
        pipeline: &mut DspPipeline,
        a_clock: &mut SourceClock,
        a_eof: &mut bool,
        a_io: &DeckIoCancel,
    ) -> Result<(), String> {
        if self.pending.is_some() { return Ok(()); }
        pipeline.sync_params(engine);
        self.deck_b_pipeline.sync_params(engine);
        let p = self.rendered_frames as f64 / self.total_frames as f64;
        pipeline.set_tempo_override(self.plan.deck_a_tempo_at(p));
        pipeline.set_pitch_override_semitones(0.0);
        self.deck_b_pipeline.set_tempo_override(self.plan.deck_b_tempo_at(p));
        self.deck_b_pipeline.set_pitch_override_semitones(self.plan.deck_b_pitch_semitones_at(p));
        if let Some(ext) = self.a_loop_extender.as_mut() { ext.tempo_guard = self.plan.a_end_tempo_ratio < 1.0 - 1e-6; }
        let next_boundary = if self.rendered_frames < self.handoff_frame { self.handoff_frame } else { self.total_frames };
        let frames = ((pipeline.out_sr as usize / 50).max(256) as u64).min(next_boundary - self.rendered_frames) as usize;
        fill_deck_queue(engine, active, pipeline, &mut self.deck_a_q, a_clock, a_eof, frames * 2, &a_io.flag, self.a_loop_extender.as_mut())?;
        fill_deck_queue(engine, &mut self.deck_b, &mut self.deck_b_pipeline, &mut self.deck_b_q, &mut self.b_clock, &mut self.b_eof, frames * 2, &self.deck_b_io.flag, None)?;
        if self.deck_a_q.len() < frames * 2 || self.deck_b_q.len() < frames * 2 {
            return Err("AutoMix source ended before its validated window".into());
        }
        let a = self.deck_a_q.take(frames * 2);
        let b = self.deck_b_q.take(frames * 2);
        let a_mix: Vec<_> = a.samples.iter().copied().collect();
        let mut b_mix: Vec<_> = b.samples.iter().copied().collect();
        for sample in &mut b_mix { *sample *= self.b_relative_gain; }
        // The rollback calibration follows live RG edits. Retain the original
        // broadband match here: its change is already applied by b_corrections.
        let trim = {
            let shadow = engine.shared.mix_rollback.lock();
            shadow.as_ref()
                .filter(|shadow| shadow.from_epoch == self.spec.for_epoch && shadow.to_epoch == self.spec.next_epoch)
                .and_then(|shadow| shadow.replay_gain.as_ref())
                .map_or(self.plan.b_low_trim_db, |rg| rg.plan.b_low_trim_db)
        };
        self.plan.b_low_trim_db = trim;
        self.mixer.set_b_low_trim_db(trim);
        self.b_mixer.set_b_low_trim_db(trim);
        self.mixer.set_replay_gains(1.0, 1.0, self.plan.b_level_match_linear());
        self.b_mixer.set_replay_gains(1.0, 1.0, self.plan.b_level_match_linear());
        let mut out = vec![0.0; frames * 2];
        self.mixer.mix_interleaved(&a_mix, &b_mix, &mut out, p, 1.0 / self.total_frames as f64);
        // The transition DSP is linear and its deck paths are independent. Keep
        // B's filtered contribution so rare RG edits can smoothly rebase queued
        // PCM without resetting filter, echo or reverb histories.
        let mut b_out = vec![0.0; frames * 2];
        self.b_mixer.mix_interleaved(&[], &b_mix, &mut b_out, p, 1.0 / self.total_frames as f64);
        let end_p = (self.rendered_frames + frames as u64) as f64 / self.total_frames as f64;
        let rate = f32::from_bits(engine.shared.playback_rate_bits.load(Ordering::Relaxed)) as f64;
        let consumed = self.b_consumed_sec + frames as f64 / pipeline.out_sr as f64 * rate
            * (self.plan.deck_b_tempo_at(p) + self.plan.deck_b_tempo_at(end_p)) * 0.5;
        // The source-frame counter includes priming/read-ahead. Subtract queued
        // output and bound by the integrated tempo clock, excluding DSP latency.
        let decoded_available = self.b_clock.seconds()
            - self.deck_b_q.len() as f64 / 2.0 / pipeline.out_sr as f64 * rate * self.plan.deck_b_tempo_at(end_p);
        let b_position_sec = (self.effective_b_start_sec + consumed).min(decoded_available.max(self.effective_b_start_sec));
        self.pending = Some(MixBlock { a, b, out, b_out, b_position_sec });
        Ok(())
    }

    fn publish_block(&mut self, engine: &AudioEngine, cancel: &AtomicBool) -> bool {
        let Some(block) = self.pending.as_mut() else { return false; };
        let mut producer = engine.prod_pcm.lock();
        let shared = &engine.shared;
        let Some(prod) = producer.as_mut() else { return false; };
        let decoding = shared.decode_epoch.load(Ordering::Acquire);
        if cancel.load(Ordering::Acquire) || shared.seeking.load(Ordering::Acquire)
            || shared.next_preload_epoch.load(Ordering::Acquire) != self.spec.next_epoch
            || (decoding != self.spec.for_epoch && decoding != self.spec.next_epoch)
            || prod.vacant_len() < block.out.len()
        { return false; }
        if shared.prod_boundaries.lock().vacant_len() < 5 { return false; }
        let tail = shared.published_frames_total.load(Ordering::Relaxed);
        let frames = (block.out.len() / 2) as u64;
        let end_frame = self.rendered_frames + frames;
        let consumed = shared.rendered_frames_total.load(Ordering::Acquire);
        // Cloning, pruning and dropping the rollback shadow must not delay a
        // callback committing a boundary, and never needs the consumer lock.
        let b_correction;
        let level_release_sec;
        {
            let mut shadow = shared.mix_rollback.lock();
            if self.rendered_frames == 0 {
                shared.post_tail_shadow.lock().take();
                let mut rg = MixReplayGain {
                    plan: self.plan.clone(), a_info: self.a_replay_gain.clone(), b_info: self.b_replay_gain.clone(),
                    base_b_gain: self.b_relative_gain * self.plan.b_level_match_linear(),
                    correction: 1.0, target: 1.0,
                    step: 1.0 - (-1.0 / (self.deck_b_pipeline.out_sr.max(1) as f32 * 0.02)).exp(),
                };
                rg.update(*shared.rg_config.lock());
                *shadow = Some(MixRollback {
                    from_epoch: self.spec.for_epoch, to_epoch: self.spec.next_epoch,
                    start_frame: tail, first_backup_frame: tail,
                    a_pcm: ClockedPcm::default(), b_pcm: ClockedPcm::default(),
                    mix_pcm: VecDeque::new(), b_mix_pcm: VecDeque::new(), b_corrections: VecDeque::new(),
                    previous_b_correction: 1.0, replay_gain: Some(rg),
                });
            }
            if let Some(shadow) = shadow.as_mut() {
                shadow.prune(consumed);
                shadow.a_pcm.append(block.a.clone());
                shadow.b_pcm.append(block.b.clone());
                shadow.mix_pcm.extend(block.out.iter().copied());
                shadow.b_mix_pcm.extend(block.b_out.iter().copied());
                let rg = shadow.replay_gain.as_mut().expect("published mix retains its RG calibration");
                for (out, b) in block.out.chunks_exact_mut(2).zip(block.b_out.chunks_exact(2)) {
                    let correction = rg.next();
                    shadow.b_corrections.push_back(correction);
                    out[0] += b[0] * (correction - 1.0);
                    out[1] += b[1] * (correction - 1.0);
                }
                b_correction = rg.correction;
                level_release_sec = rg.plan.b_level_release_sec as f32;
            } else {
                return false;
            }
        }
        let handoff_rg = (end_frame == self.handoff_frame).then(|| self.b_replay_gain.clone());
        let p = self.rendered_frames as f64 / self.total_frames as f64;
        let a_rate = self.plan.deck_a_tempo_at(p) as f32;
        let b_rate = self.plan.deck_b_tempo_at(p) as f32;
        let mut boundaries = shared.boundary_queue.lock();
        if self.rendered_frames == 0 {
            shared.enqueue_boundary_at(&mut boundaries, tail, BoundaryKind::AutoMixStart {
                from_epoch: self.spec.for_epoch, to_epoch: self.spec.next_epoch,
                rg_gain: shared.rg_config.lock().gain(self.a_replay_gain.as_ref()),
                strategy: self.plan.strategy, mix_duration_ms: (self.plan.mix_duration_sec * 1000.0).round() as u64,
                from_bpm: self.plan.a_bpm, to_bpm: self.plan.b_bpm,
            }, &engine.event_tx);
        }
        if (a_rate - self.last_a_rate).abs() > 1e-4 || (b_rate - self.last_b_rate).abs() > 1e-4 {
            shared.enqueue_boundary_at(&mut boundaries, tail, BoundaryKind::AutoMixRate {
                from_epoch: self.spec.for_epoch, to_epoch: self.spec.next_epoch, a_rate, b_rate,
            }, &engine.event_tx);
            self.last_a_rate = a_rate;
            self.last_b_rate = b_rate;
        }
        if let Some(replay_gain) = handoff_rg {
            let next_rg_gain = shared.rg_config.lock().gain(replay_gain.as_ref());
            // B can end before the overlap/wet return. The session publishes EOF
            // only once every post-End carrier frame has been queued.
            shared.next_decode_eof.store(false, Ordering::Release);
            shared.decode_epoch.store(self.spec.next_epoch, Ordering::Release);
            shared.enqueue_boundary_at(&mut boundaries, tail + frames, BoundaryKind::AutoMixHandoff {
                from_epoch: self.spec.for_epoch, to_epoch: self.spec.next_epoch,
                next_duration_ms: self.b_duration_ms,
                next_position_us: (block.b_position_sec * 1_000_000.0).round() as u64,
                next_rg_gain, next_replay_gain: replay_gain,
                effective_playback_rate: self.plan.deck_b_tempo_at(end_frame as f64 / self.total_frames as f64) as f32,
            }, &engine.event_tx);
        }
        let end_rate = if PostMixGlide::required(&self.plan) { self.plan.b_end_tempo_ratio as f32 } else { 1.0 };
        if end_frame == self.total_frames {
            self.deck_b_pipeline.set_pitch_override_semitones(0.0);
            shared.enqueue_boundary_at(&mut boundaries, tail + frames, BoundaryKind::AutoMixEnd {
                epoch: self.spec.next_epoch,
                level_match_linear: self.plan.b_level_match_linear(),
                // Retain the exact rendered total while live RG/residual targets ramp.
                rendered_b_rg: self.b_relative_gain * self.mixer.b_output_gain() * b_correction / self.plan.b_level_match_linear(),
                level_release_sec,
            }, &engine.event_tx);
            // End and its endpoint rate commit together before the first solo B
            // frame, including when the decoder is two seconds ahead of playback.
            shared.enqueue_boundary_at(&mut boundaries, tail + frames, BoundaryKind::PlaybackRate {
                epoch: self.spec.next_epoch, rate: end_rate,
            }, &engine.event_tx);
            let _ = shared.next_preload_epoch.compare_exchange(self.spec.next_epoch, 0, Ordering::AcqRel, Ordering::Acquire);
        }
        let pushed = shared.push_pcm(prod, &block.out);
        debug_assert_eq!(pushed, block.out.len());
        let tail_rate = if end_frame == self.total_frames { end_rate } else if end_frame == self.handoff_frame {
            self.plan.deck_b_tempo_at(end_frame as f64 / self.total_frames as f64) as f32
        } else if end_frame > self.handoff_frame { self.last_b_rate } else { self.last_a_rate };
        shared.published_rate_bits.store(tail_rate.to_bits(), Ordering::Release);
        drop(boundaries);
        self.b_consumed_sec = block.b_position_sec - self.effective_b_start_sec;
        self.rendered_frames = end_frame;
        self.pending = None;
        true
    }
}

// Publish PCM and its source-clock spans in the same transaction. The continuation
// rate follows the final queued frame: unity after cancellation, the next planned
// rate during a post-mix glide. Never acquire cons_pcm on this publishing path.
fn publish_clocked_pcm(engine: &AudioEngine, epoch: u64, pcm: &mut ClockedPcm, cancel: &AtomicBool, tail_rate: f32, post_tail: &mut Option<PostMixTailState>) {
    let mut producer = engine.prod_pcm.lock();
    let shared = &engine.shared;
    if cancel.load(Ordering::Acquire) || shared.seeking.load(Ordering::Acquire)
        || shared.decode_epoch.load(Ordering::Acquire) != epoch { return; }
    let Some(prod) = producer.as_mut() else { return; };
    let count = prod.vacant_len().min(pcm.len()).min((shared.out_sample_rate.load(Ordering::Relaxed) as usize / 50).max(256) * 2) & !1;
    if count == 0 { return; }
    let mut covered = 0_u64;
    let needed_boundaries = pcm.clock.iter().take_while(|span| {
        let include = covered < (count / 2) as u64;
        covered += span.frames;
        include
    }).count() + 1;
    if shared.prod_boundaries.lock().vacant_len() < needed_boundaries { return; }
    let mut last_rate = f32::from_bits(shared.published_rate_bits.load(Ordering::Relaxed));
    let plain_unity = (tail_rate - 1.0).abs() <= 1e-4
        && shared.mix_effective_rate_bits.load(Ordering::Acquire) == 1.0_f32.to_bits()
        && last_rate == 1.0
        && pcm.clock.iter().all(|span| (span.rate - 1.0).abs() <= 1e-4);
    if !plain_unity {
        let mut boundaries = shared.boundary_queue.lock();
        let mut offset = shared.published_frames_total.load(Ordering::Relaxed);
        let mut frames = (count / 2) as u64;
        for span in &pcm.clock {
            if frames == 0 { break; }
            if (span.rate - last_rate).abs() > 1e-4 {
                shared.enqueue_boundary_at(&mut boundaries, offset, BoundaryKind::PlaybackRate { epoch, rate: span.rate }, &engine.event_tx);
                last_rate = span.rate;
            }
            let take = frames.min(span.frames);
            offset += take;
            frames -= take;
        }
        if count == pcm.len() && ((last_rate - tail_rate).abs() > 1e-4 || (tail_rate == 1.0 && last_rate != 1.0)) {
            shared.enqueue_boundary_at(&mut boundaries, offset, BoundaryKind::PlaybackRate { epoch, rate: tail_rate }, &engine.event_tx);
            last_rate = tail_rate;
        }
        shared.published_rate_bits.store(last_rate.to_bits(), Ordering::Release);
    }
    // Only consume the wet return after all capacity/epoch checks succeed. These
    // exact samples are removed below, so full-ring retries cannot mix twice.
    let mut tail_shadow = shared.post_tail_shadow.lock();
    if let Some(shadow) = tail_shadow.as_mut() {
        shadow.prune(shared.rendered_frames_total.load(Ordering::Acquire));
    }
    if let Some(state) = post_tail.as_mut() {
        let config = *shared.rg_config.lock();
        let b_rg = config.gain(shared.replay_gain_for(epoch).as_ref());
        let at_frame = shared.published_frames_total.load(Ordering::Relaxed);
        if tail_shadow.as_ref().is_none_or(|shadow| shadow.epoch != epoch) {
            *tail_shadow = Some(PostTailShadow {
                epoch, first_frame: at_frame, tail_pcm: VecDeque::new(), published_b_rg: b_rg,
                initial_level_match_ln: state.initial_level_match_ln, release_total_frames: state.release_total_frames,
                first_elapsed_frame: state.elapsed_frames,
            });
        }
        let shadow = tail_shadow.as_mut().unwrap();
        debug_assert_eq!(shadow.first_frame + (shadow.tail_pcm.len() / 2) as u64, at_frame);
        debug_assert_eq!(shadow.published_b_rg, b_rg);
        state.initial_level_match_ln = shadow.initial_level_match_ln;
        state.release_total_frames = shadow.release_total_frames;
        PostMixTailState::mix_published_frames(post_tail, pcm, count, shadow);
    }
    // No temporary Vec, including when the deque wraps between stereo samples.
    // Account the two slices together so an odd split cannot lose a frame.
    let (front, back) = pcm.samples.as_slices();
    let first = count.min(front.len());
    let mut pushed = prod.push_slice(&front[..first]);
    if pushed == first { pushed += prod.push_slice(&back[..count - first]); }
    debug_assert_eq!(pushed, count);
    shared.published_frames_total.fetch_add((pushed / 2) as u64, Ordering::Release);
    pcm.discard(pushed);
}

#[allow(clippy::too_many_arguments)]
fn fill_deck_queue(
    engine: &Arc<AudioEngine>,
    decoder: &mut ActiveDecoder,
    pipeline: &mut DspPipeline,
    queue: &mut ClockedPcm,
    clock: &mut SourceClock,
    eof: &mut bool,
    needed: usize,
    cancel: &AtomicBool,
    mut loop_extender: Option<&mut DeckALoopExtender>,
) -> Result<(), String> {
    let mut stereo = Vec::new();
    while queue.len() < needed && !*eof {
        if cancel.load(Ordering::Acquire) || engine.shared.seeking.load(Ordering::Acquire) { return Err("mix interrupted".into()); }
        if let Some(ext) = loop_extender.as_deref_mut().filter(|ext| ext.replaying && !ext.done) {
            ext.render_repeats(&mut stereo, (ext.sample_rate as usize / 50).max(256));
            queue.extend(pipeline.process_chunk(&mut stereo), pipeline.tempo_override as f32);
            continue;
        }
        if let Some(ext) = loop_extender.as_deref_mut().filter(|ext| ext.done && !ext.tail_suffix.is_empty()) {
            stereo = std::mem::take(&mut ext.tail_suffix);
            queue.extend(pipeline.process_chunk(&mut stereo), pipeline.tempo_override as f32);
            continue;
        }
        match decoder.next_stereo_chunk(&mut stereo, cancel) {
            DecoderRead::Samples { sample_rate, .. } => {
                let raw_samples = stereo.len();
                pipeline.handle_input_sample_rate(sample_rate, engine);
                if let Some(ext) = loop_extender.as_deref_mut() {
                    if ext.done {
                        if let Some(last) = stereo.last_chunk::<2>() { ext.last_source_frame = Some(*last); }
                    } else {
                        ext.capture_chunk(&mut stereo, clock, sample_rate, false)?;
                    }
                }
                clock.record(raw_samples, sample_rate);
                queue.extend(pipeline.process_chunk(&mut stereo), pipeline.tempo_override as f32);
            }
            DecoderRead::Eof => {
                stereo.clear();
                if let Some(ext) = loop_extender.as_deref_mut() {
                    if !ext.done {
                        ext.finish_source(&mut stereo);
                        if ext.replaying { continue; }
                    }
                    ext.append_eof_guard(&mut stereo);
                    queue.extend(pipeline.process_chunk(&mut stereo), pipeline.tempo_override as f32);
                }
                *eof = true;
                queue.extend(pipeline.flush_tail(), pipeline.tempo_override as f32);
            }
            DecoderRead::Interrupted => return Err("mix interrupted".into()),
            DecoderRead::Fatal(message) => return Err(message),
        }
    }
    Ok(())
}

/// Publish the boundary and append B's primed PCM as one short transaction.
/// Opening/probing/metadata/DSP initialization must all happen BEFORE taking these locks.
#[allow(clippy::too_many_arguments)]
fn queue_gapless_handoff(
    engine: &AudioEngine,
    spec: &StagedNextSpec,
    boundary_frames_before_open: u64,
    duration_ms: u64,
    replay_gain: Option<ReplayGainInfo>,
    first_eof: bool,
    first_pcm: &[f32],
    cancel: &AtomicBool,
) -> Option<usize> {
    let mut producer = engine.prod_pcm.lock();
    let mut boundaries = engine.shared.boundary_queue.lock();
    let shared = &engine.shared;
    let prod = producer.as_mut()?;
    while shared.eof_handoff_transaction.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        std::thread::yield_now();
    }
    let _transaction = AtomicTransaction(&shared.eof_handoff_transaction);
    if shared.prod_boundaries.lock().vacant_len() == 0 { return None; }
    if cancel.load(Ordering::Acquire)
        || shared.decode_epoch.load(Ordering::Acquire) != spec.for_epoch
        || shared.load_epoch.load(Ordering::Acquire) != spec.for_epoch
        || !shared.gapless_enabled.load(Ordering::Acquire)
        || shared.seeking.load(Ordering::Acquire)
        || shared.ended_emitted.load(Ordering::Acquire)
        || boundaries.iter().any(|boundary| matches!(boundary.kind,
            BoundaryKind::GaplessHandoff { .. } | BoundaryKind::AutoMixStart { .. }
                | BoundaryKind::AutoMixHandoff { .. } | BoundaryKind::AutoMixEnd { .. }))
        || shared.next_preload_epoch.compare_exchange(spec.next_epoch, 0, Ordering::AcqRel, Ordering::Acquire).is_err()
    {
        return None;
    }
    // Absolute publication indices include A frames already popped into an
    // in-flight callback, without excluding that callback via cons_pcm.
    debug_assert!((prod.occupied_len() / 2) as u64 <= boundary_frames_before_open);
    let at_frame = shared.published_frames_total.load(Ordering::Relaxed);
    let next_rg_gain = shared.rg_config.lock().gain(replay_gain.as_ref());
    shared.next_decode_eof.store(first_eof, Ordering::Release);
    shared.decode_epoch.store(spec.next_epoch, Ordering::Release);
    shared.enqueue_boundary_at(&mut boundaries, at_frame, BoundaryKind::GaplessHandoff {
        from_epoch: spec.for_epoch,
        to_epoch: spec.next_epoch,
        next_duration_ms: duration_ms,
        next_rg_gain,
        next_replay_gain: replay_gain,
    }, &engine.event_tx);
    Some(shared.push_pcm(prod, first_pcm))
}

#[allow(clippy::too_many_arguments)]
fn run_track_session(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    mut epoch: u64,
    mut src: String,
    mut proxy: Option<ProxyConfig>,
    mut headers: Option<HashMap<String, String>>,
    auto_play: bool,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Option<DecodeCmd> {
    // Successors never restart the device or discard the preceding deck's tail.
    let _ = engine.ensure_stream_prepared();
    let opened = match open_active_decoder(engine, &src, &proxy, &headers, &cancel, &cancel_notify) {
        Ok(opened) => opened,
        Err((code, message)) => {
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
                return drain_latest_control(rx);
            }
            emit_decode_error(engine, epoch, code, message);
            return None;
        }
    };
    let replay_gain = source_replay_gain(&src);
    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
        return drain_latest_control(rx);
    }
    engine.shared.set_track_replay_gain(epoch, replay_gain);
    let duration_ms = opened.duration_ms;
    engine.shared.duration_ms.store(duration_ms, Ordering::Release);
    let _ = engine.event_tx.send(AudioInternalEvent::LoadedData { epoch, duration_ms });
    let out_sr = engine.shared.out_sample_rate.load(Ordering::Relaxed);
    let mut active = opened.decoder;
    let mut active_io = DeckIoCancel { epoch, flag: Arc::clone(&cancel), notify: Arc::clone(&cancel_notify) };
    let mut pipeline = DspPipeline::new(opened.in_sr, out_sr);
    pipeline.sync_params(engine);
    let mut decode_done = opened.first_eof;
    let mut clean_eof = opened.first_eof;
    let mut stereo_buf = opened.first_pcm;
    let mut source_clock = SourceClock::new(0.0, opened.in_sr);
    source_clock.record(stereo_buf.len(), opened.in_sr);
    let mut staged_next: Option<StagedNextSpec> = None;
    let mut analysis_rx: Option<std_mpsc::Receiver<AnalysisResult>> = None;
    let mut overlap: Option<DualDeckMix> = None;
    let mut post_glide: Option<PostMixGlide> = None;
    let mut post_tail: Option<PostMixTailState> = None;
    let mut previous_track: Option<PreviousTrack> = None;
    let mut pending_pcm = ClockedPcm::default();
    let mut mix_entry_pcm: Vec<f32> = Vec::new();
    let mut mix_entry_loop: Option<DeckALoopExtender> = None;
    let mut pending_cmd = None;
    let mut startup = true;

    engine.discard_pcm_and_boundaries();
    if !stereo_buf.is_empty() {
        let pcm = pipeline.process_chunk(&mut stereo_buf);
        push_pcm_blocking(engine, rx, epoch, &cancel, &pcm);
    }
    if decode_done {
        flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
        engine.shared.set_decoder_eof(epoch, true);
    }

    'session: loop {
        if cancel.load(Ordering::Acquire) {
            PostMixTailState::clear(&mut post_tail);
            PostMixGlide::clear(&mut post_glide, &mut pipeline);
            engine.shared.reset_mix(&engine.event_tx);
            return drain_latest_control(rx);
        }
        // Control methods replace queued mixed PCM under the consumer lock before
        // publishing ClearNext/Seek. Restore the decoder that is actually audible.
        let cancelled_owner = overlap.as_ref().and_then(|mix| engine.shared.cancelled_mix_owner(mix.spec.next_epoch));
        if let Some(owner) = cancelled_owner {
            PostMixTailState::clear(&mut post_tail);
            let mut mix = overlap.take().unwrap();
            mix.restore_pending();
            if owner == mix.spec.next_epoch {
                mix.deck_b_q.finish_tempo(&mut mix.deck_b_pipeline);
                active = mix.deck_b;
                active_io = mix.deck_b_io;
                pipeline = mix.deck_b_pipeline;
                epoch = mix.spec.next_epoch;
                src = mix.spec.src;
                proxy = mix.spec.proxy;
                headers = mix.spec.headers;
                source_clock = mix.b_clock;
                decode_done = mix.b_eof;
                clean_eof = mix.b_eof;
                pending_pcm = mix.deck_b_q;
                previous_track = None;
            } else if owner == mix.spec.for_epoch {
                mix.deck_a_q.finish_tempo(&mut pipeline);
                mix.restore_a_loop_tail(&mut pipeline);
                pending_pcm.append(mix.deck_a_q);
            } else {
                return drain_latest_control(rx);
            }
            engine.shared.set_decoder_eof(epoch, decode_done && pending_pcm.is_empty());
            engine.shared.finish_mix(&engine.event_tx);
        }
        if let Some(previous) = previous_track.as_ref() {
            if engine.shared.load_epoch.load(Ordering::Acquire) == epoch {
                previous_track = None;
                // End may still be queued: retain the shadow until then so a queue
                // edit can remove the remaining contribution of the outgoing deck.
                if !engine.shared.mix_rg_override.load(Ordering::Acquire) {
                    engine.shared.mix_rollback.lock().take();
                }
            } else if engine.shared.decode_epoch.load(Ordering::Acquire) == previous.epoch {
                PostMixTailState::clear(&mut post_tail);
                PostMixGlide::clear(&mut post_glide, &mut pipeline);
                let mut previous = previous_track.take().unwrap();
                previous.pending_pcm.finish_tempo(&mut previous.pipeline);
                epoch = previous.epoch;
                active = previous.decoder;
                active_io = previous.io;
                pipeline = previous.pipeline;
                src = previous.src;
                proxy = previous.proxy;
                headers = previous.headers;
                source_clock = previous.clock;
                decode_done = previous.decode_done;
                clean_eof = previous.clean_eof;
                pending_pcm = previous.pending_pcm;
                engine.shared.set_decoder_eof(epoch, decode_done && pending_pcm.is_empty());
                stereo_buf.clear();
                staged_next = None;
                analysis_rx = None;
            }
        }
        if overlap.is_none() && previous_track.is_none() {
            let _boundaries = engine.shared.boundary_queue.lock();
            engine.shared.deck_io.lock().promoted.retain(|io| io.epoch == epoch);
        }
        let valid_decode_epoch = |current| current == epoch || overlap.as_ref().is_some_and(|mix| current == mix.spec.next_epoch);
        if !valid_decode_epoch(engine.shared.decode_epoch.load(Ordering::Acquire)) {
            return drain_latest_control(rx);
        }

        while let Some(cmd) = pending_cmd.take().or_else(|| rx.try_recv().ok()) {
            PostMixTailState::handle_command(&mut post_tail, &cmd);
            let decoding = engine.shared.decode_epoch.load(Ordering::Acquire);
            if decoding != epoch && overlap.is_none() {
                pending_cmd = Some(cmd);
                continue 'session;
            }
            if overlap.as_ref().is_some_and(|mix| engine.shared.next_preload_epoch.load(Ordering::Acquire) != mix.spec.next_epoch) {
                pending_cmd = Some(cmd);
                continue 'session;
            }
            match cmd {
                c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => {
                    PostMixGlide::clear(&mut post_glide, &mut pipeline);
                    engine.shared.reset_mix(&engine.event_tx);
                    return Some(c);
                }
                DecodeCmd::Stop { epoch: e } if e >= epoch => {
                    PostMixGlide::clear(&mut post_glide, &mut pipeline);
                    engine.shared.reset_mix(&engine.event_tx);
                    return None;
                }
                c @ DecodeCmd::Seek { .. } if overlap.is_some() => {
                    // A seek can race the top-of-loop cancellation check. Never
                    // swallow it while the two decoder owners are being swapped.
                    let mix = overlap.as_ref().unwrap();
                    engine.clear_pending_handoff_if(Some(mix.spec.next_epoch));
                    pending_cmd = Some(c);
                    continue 'session;
                }
                DecodeCmd::Seek { epoch: e, sec } if e == epoch && overlap.is_none() => {
                    PostMixGlide::clear(&mut post_glide, &mut pipeline);
                    staged_next = None;
                    analysis_rx = None;
                    mix_entry_pcm.clear();
                    mix_entry_loop = None;
                    if let Some(clock) = apply_active_seek(engine, rx, epoch, &active_io.flag, &mut active, sec, &mut pipeline, &mut stereo_buf, &mut decode_done) {
                        source_clock = clock;
                        pending_pcm = ClockedPcm::default();
                    }
                    clean_eof = decode_done;
                }
                DecodeCmd::PreloadNext { for_epoch, next_epoch, src: next_src, proxy: next_proxy, headers: next_headers, meta }
                    if for_epoch == epoch && overlap.is_none()
                        && (engine.shared.gapless_enabled.load(Ordering::Acquire) || engine.automix_config.lock().enabled)
                        && engine.shared.next_preload_epoch.load(Ordering::Acquire) == next_epoch =>
                {
                    let spec = StagedNextSpec {
                        for_epoch, next_epoch, src: next_src, proxy: next_proxy, headers: next_headers, meta, plan: None,
                        duration_a_sec: engine.shared.duration_ms.load(Ordering::Acquire) as f64 / 1000.0,
                        ..Default::default()
                    };
                    analysis_rx = if engine.automix_config.lock().enabled {
                        Some(spawn_automix_analysis(engine, &spec, &src, &proxy, &headers, engine.shared.duration_ms.load(Ordering::Acquire) as f64 / 1000.0))
                    } else { None };
                    staged_next = Some(spec);
                }
                DecodeCmd::UpdateNextVocalSpans { next_epoch, b_vocal_spans } => {
                    let earliest_sec = first_unpublished_a_sec(source_clock.seconds() - pipeline.buffered_source_sec(), (mix_entry_pcm.len() + pending_pcm.len()) / 2, pipeline.out_sr);
                    revise_staged_next_vocals(engine, &mut staged_next, next_epoch, b_vocal_spans, earliest_sec,
                        overlap.is_none() && previous_track.is_none());
                }
                DecodeCmd::ClearNext => {
                    if let Some(mix) = overlap.as_ref() {
                        engine.clear_pending_handoff_if(Some(mix.spec.next_epoch));
                        pending_cmd = Some(DecodeCmd::ClearNext);
                        continue 'session;
                    }
                    if !mix_entry_pcm.is_empty() {
                        pending_pcm.extend(std::mem::take(&mut mix_entry_pcm), 1.0);
                    }
                    mix_entry_loop = None;
                    staged_next = None;
                    analysis_rx = None;
                    engine.shared.set_decoder_eof(epoch, decode_done && pending_pcm.is_empty());
                }
                DecodeCmd::Seek { .. } | DecodeCmd::Stop { .. } | DecodeCmd::Wake | DecodeCmd::PreloadNext { .. } => {}
            }
        }
        if overlap.is_none() && engine.shared.decode_epoch.load(Ordering::Acquire) != epoch { continue; }
        if let Some(receiver) = analysis_rx.as_ref() {
            match receiver.try_recv() {
                Ok(result) => {
                    let _boundaries = engine.shared.boundary_queue.lock();
                    if let Some(spec) = staged_next.as_mut().filter(|spec| spec.for_epoch == result.for_epoch && spec.next_epoch == result.next_epoch
                        && engine.shared.next_preload_epoch.load(Ordering::Acquire) == result.next_epoch) {
                        let earliest_sec = first_unpublished_a_sec(source_clock.seconds() - pipeline.buffered_source_sec(), (mix_entry_pcm.len() + pending_pcm.len()) / 2, pipeline.out_sr);
                        apply_staged_analysis(engine, spec, result, earliest_sec);
                    }
                    analysis_rx = None;
                }
                Err(std_mpsc::TryRecvError::Disconnected) => {
                    let _boundaries = engine.shared.boundary_queue.lock();
                    if staged_next.as_ref().is_some_and(|spec| engine.shared.next_preload_epoch.load(Ordering::Acquire) == spec.next_epoch) {
                        engine.shared.automix_state(AutoMixPhase::Idle, None, &engine.event_tx);
                    }
                    analysis_rx = None;
                }
                Err(std_mpsc::TryRecvError::Empty) => {}
            }
        }
        pipeline.sync_params(engine);
        if let Some(shadow) = engine.shared.post_tail_shadow.lock().as_mut() {
            shadow.prune(engine.shared.rendered_frames_total.load(Ordering::Acquire));
        }
        let (vacant_samples, occupied_samples) = engine.prod_pcm.lock().as_ref()
            .map(|p| (p.vacant_len(), p.occupied_len())).unwrap_or((0, 0));

        if startup && (decode_done || occupied_samples >= (pipeline.out_sr as usize / 4) * 2) {
            if decode_done && staged_next.is_some() && engine.shared.gapless_enabled.load(Ordering::Acquire) {
                engine.shared.set_decoder_eof(epoch, false);
            }
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) { return drain_latest_control(rx); }
            engine.shared.loading.store(false, Ordering::Release);
            let _ = engine.event_tx.send(AudioInternalEvent::CanPlay { epoch, duration_ms });
            if engine.shared.playing.load(Ordering::Acquire) && auto_play {
                if let Err(e) = engine.ensure_stream_active() { emit_decode_error(engine, epoch, 4, e); return None; }
                engine.shared.set_status(PlaybackStatus::Playing);
                let _ = engine.event_tx.send(AudioInternalEvent::Playing { epoch });
            } else if engine.shared.status() == PlaybackStatus::Loading {
                engine.shared.set_status(PlaybackStatus::Paused);
            }
            startup = false;
            continue;
        }

        // Drain read-ahead restored from an aborted overlap before decoding again.
        // No blocking write: every bounded step returns to command processing.
        if !pending_pcm.is_empty() {
            if vacant_samples > 0 && !engine.shared.seeking.load(Ordering::Acquire) {
                let tail_rate = post_glide.as_ref().map_or(1.0, |glide| glide.last_rate as f32);
                publish_clocked_pcm(engine, epoch, &mut pending_pcm, &cancel, tail_rate, &mut post_tail);
                if pending_pcm.is_empty() { engine.shared.set_decoder_eof(epoch, decode_done && post_tail.is_none()); }
            } else {
                pending_cmd = rx.recv_timeout(Duration::from_millis(5)).ok();
            }
            continue;
        }

        if !mix_entry_pcm.is_empty() && (startup || decode_done || previous_track.is_some() || overlap.is_some()
            || !staged_next.as_ref().and_then(|spec| spec.plan.as_ref()).is_some_and(|plan| source_clock.seconds() - pipeline.buffered_source_sec() >= plan.a_mix_start_sec)) {
            pending_pcm.extend(std::mem::take(&mut mix_entry_pcm), 1.0);
            mix_entry_loop = None;
            continue;
        }

        // A short B must not cut the independently decaying A return. Feed at
        // most 20 ms of silent carrier per turn, then re-enter command handling
        // and the normal bounded publisher before generating another block.
        if decode_done && post_tail.is_some() {
            engine.shared.set_decoder_eof(epoch, false);
            let paused_and_buffered = !engine.shared.playing.load(Ordering::Acquire)
                && occupied_samples >= (pipeline.out_sr as usize / 4) * 2;
            if vacant_samples >= 2 && !paused_and_buffered && !engine.shared.seeking.load(Ordering::Acquire) {
                let frames = (vacant_samples / 2).min((pipeline.out_sr as usize / 50).max(1));
                let rate = pipeline.tempo_override as f32;
                pending_pcm.extend(vec![0.0; frames * 2], rate);
                PostMixGlide::advance(&mut post_glide, &mut pipeline, frames);
            } else {
                pending_cmd = rx.recv_timeout(Duration::from_millis(5)).ok();
            }
            continue;
        }

        if !startup && !decode_done && previous_track.is_none() && overlap.is_none()
            && staged_next.as_ref().and_then(|spec| spec.plan.as_ref()).is_some_and(|plan| source_clock.seconds() - pipeline.buffered_source_sec() >= plan.a_mix_start_sec) {
            let mut spec = staged_next.take().unwrap();
            let plan = spec.plan.as_ref().unwrap().clone();
            let adjusted = match staged_mix_window(engine, &spec, source_clock.seconds() - pipeline.buffered_source_sec(), mix_entry_pcm.len() / 2, pipeline.out_sr, mix_entry_loop.as_ref()) {
                StagedMixWindow::Start(adjusted) => Some(adjusted),
                StagedMixWindow::Wait(replan) => {
                    set_staged_plan(engine, &mut spec, Some(replan));
                    staged_next = Some(spec);
                    continue;
                }
                StagedMixWindow::Gapless(reason) => {
                    eprintln!(
                        "[lx-audio] AutoMix fallback from_epoch={} to_epoch={} strategy=gapless reason={reason} planned_dur_sec={:.3} exec_dur_sec=0.000 decoded_sec={:.3}",
                        spec.for_epoch, spec.next_epoch, plan.mix_duration_sec, source_clock.seconds(),
                    );
                    None
                }
            };
            if let Some(adjusted) = adjusted {
                let late_trim_sec = (plan.mix_duration_sec - adjusted.mix_duration_sec).max(0.0);
                if late_trim_sec > 0.0 {
                    eprintln!(
                        "[lx-audio] AutoMix trim from_epoch={} to_epoch={} strategy={} planned_dur_sec={:.3} exec_dur_sec={:.3} late_trim_sec={late_trim_sec:.3} a_start={:.3}",
                        spec.for_epoch, spec.next_epoch, adjusted.strategy.as_str(), plan.mix_duration_sec,
                        adjusted.mix_duration_sec, adjusted.a_mix_start_sec,
                    );
                }
                PostMixTailState::clear(&mut post_tail);
                match DualDeckMix::open(engine, &spec, adjusted, pipeline.out_sr, pipeline.in_sr, &cancel) {
                    Ok(mut mix) => {
                        PostMixGlide::clear(&mut post_glide, &mut pipeline);
                        if let Some(seed) = mix_entry_loop.take().filter(|seed| Some(seed.plan) == mix.plan.a_loop_extension) {
                            mix.a_loop_extender = Some(seed);
                        }
                        if !mix_entry_pcm.is_empty() {
                            mix.deck_a_q.extend(std::mem::take(&mut mix_entry_pcm), 1.0);
                        }
                        overlap = Some(mix);
                        continue;
                    }
                    Err(message) => eprintln!(
                        "[lx-audio] AutoMix fallback from_epoch={} to_epoch={} strategy=gapless reason=cue_or_open_failed exec_dur_sec=0.000 detail={message:?}",
                        spec.for_epoch, spec.next_epoch,
                    ),
                }
            }
            if !mix_entry_pcm.is_empty() {
                pending_pcm.extend(std::mem::take(&mut mix_entry_pcm), 1.0);
            }
            mix_entry_loop = None;
            // Preserve the successor after both late analysis and cue failure.
            spec.plan = None;
            staged_next = Some(spec);
            engine.shared.automix_state(AutoMixPhase::Idle, None, &engine.event_tx);
        }

        if let Some(mix) = overlap.as_mut() {
            let block_samples = (pipeline.out_sr as usize / 50).max(256) * 2;
            let paused_and_buffered = !engine.shared.playing.load(Ordering::Acquire) && occupied_samples >= pipeline.out_sr as usize / 2;
            if vacant_samples < block_samples || paused_and_buffered || engine.shared.seeking.load(Ordering::Acquire) {
                pending_cmd = rx.recv_timeout(Duration::from_millis(5)).ok();
                continue;
            }
            if let Err(message) = mix.prepare_block(engine, &mut active, &mut pipeline, &mut source_clock, &mut decode_done, &active_io) {
                eprintln!("[lx-audio] AutoMix overlap aborted: {message}");
                engine.clear_pending_handoff_if(Some(mix.spec.next_epoch));
                continue;
            }
            clean_eof = decode_done;
            if !mix.publish_block(engine, &cancel) { continue; }
            if mix.rendered_frames == mix.total_frames {
                let mut mix = overlap.take().unwrap();
                // A may still be audible while the completed overlap is queued.
                // Preserve its exit/suffix in PreviousTrack for a later rollback.
                mix.restore_a_loop_tail(&mut pipeline);
                mix.deck_b_pipeline.set_pitch_override_semitones(0.0);
                post_tail = mix.take_post_tail(engine);
                post_glide = PostMixGlide::start(&mix.plan, &mut mix.deck_b_pipeline);
                if post_glide.is_none() {
                    mix.deck_b_q.finish_tempo(&mut mix.deck_b_pipeline);
                } else {
                    // B's already decoded read-ahead is also post-End output.
                    PostMixGlide::advance(&mut post_glide, &mut mix.deck_b_pipeline, mix.deck_b_q.len() / 2);
                }
                previous_track = Some(PreviousTrack {
                    epoch, io: std::mem::replace(&mut active_io, mix.deck_b_io),
                    decoder: std::mem::replace(&mut active, mix.deck_b),
                    pipeline: std::mem::replace(&mut pipeline, mix.deck_b_pipeline),
                    src: std::mem::replace(&mut src, mix.spec.src),
                    proxy: std::mem::replace(&mut proxy, mix.spec.proxy),
                    headers: std::mem::replace(&mut headers, mix.spec.headers),
                    clock: source_clock, decode_done, clean_eof, pending_pcm: mix.deck_a_q,
                });
                epoch = mix.spec.next_epoch;
                // Decoder read-ahead remains in B's DSP/queue. Rebase at its true
                // source time, not zero, so the following AutoMix cue is accurate.
                source_clock = SourceClock::new(mix.b_clock.seconds(), mix.b_clock.decoded_source_sr);
                decode_done = mix.b_eof;
                clean_eof = mix.b_eof;
                pending_pcm = mix.deck_b_q; // AutoMixEnd was enqueued BEFORE this tail.
                engine.shared.set_decoder_eof(epoch, decode_done && pending_pcm.is_empty() && post_tail.is_none());
            }
            continue;
        }

        if !startup && decode_done && clean_eof && previous_track.is_none() {
            if let Some(spec) = staged_next.take() {
                engine.cancel_analysis();
                analysis_rx = None;
                engine.shared.automix_state(AutoMixPhase::Idle, None, &engine.event_tx);
                if engine.shared.gapless_enabled.load(Ordering::Acquire)
                    && engine.shared.next_preload_epoch.load(Ordering::Acquire) == spec.next_epoch
                    && !engine.shared.ended_emitted.load(Ordering::Acquire) {
                    engine.shared.set_decoder_eof(epoch, false);
                    let boundary_frames = (engine.prod_pcm.lock().as_ref().map(|p| p.occupied_len()).unwrap_or(0) / 2) as u64;
                    let next_io = match engine.next_deck_io(&spec) {
                        Ok(io) => io,
                        Err(_) => { engine.shared.set_decoder_eof(epoch, true); continue; }
                    };
                    match open_active_decoder(engine, &spec.src, &spec.proxy, &spec.headers, &next_io.flag, &next_io.notify) {
                        Ok(mut next) => {
                            let rg = source_replay_gain(&spec.src);
                            let mut next_pipeline = DspPipeline::new(next.in_sr, pipeline.out_sr);
                            next_pipeline.sync_params(engine);
                            let mut next_clock = SourceClock::new(0.0, next.in_sr);
                            next_clock.record(next.first_pcm.len(), next.in_sr);
                            let first_pcm = next_pipeline.process_chunk(&mut next.first_pcm);
                            if let Some(pushed) = queue_gapless_handoff(engine, &spec, boundary_frames, next.duration_ms, rg, next.first_eof, &first_pcm, &cancel) {
                                PostMixTailState::clear(&mut post_tail);
                                PostMixGlide::clear(&mut post_glide, &mut pipeline);
                                previous_track = Some(PreviousTrack {
                                    epoch, io: std::mem::replace(&mut active_io, next_io),
                                    decoder: std::mem::replace(&mut active, next.decoder),
                                    pipeline: std::mem::replace(&mut pipeline, next_pipeline),
                                    src: std::mem::replace(&mut src, spec.src),
                                    proxy: std::mem::replace(&mut proxy, spec.proxy),
                                    headers: std::mem::replace(&mut headers, spec.headers),
                                    clock: source_clock, decode_done, clean_eof, pending_pcm: ClockedPcm::default(),
                                });
                                source_clock = next_clock;
                                epoch = spec.next_epoch;
                                decode_done = next.first_eof;
                                clean_eof = next.first_eof;
                                stereo_buf.clear();
                                push_pcm_blocking(engine, rx, epoch, &cancel, &first_pcm[pushed..]);
                                if decode_done {
                                    flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
                                    engine.shared.set_decoder_eof(epoch, true);
                                }
                                continue;
                            }
                        }
                        Err((_, message)) => eprintln!("[lx-audio] gapless successor open failed: {message}"),
                    }
                }
                engine.shared.set_decoder_eof(epoch, true);
            }
        }

        let paused_and_full = !engine.shared.playing.load(Ordering::Acquire) && occupied_samples >= (pipeline.out_sr as usize / 4) * 2;
        if decode_done || vacant_samples < 1024 || (!startup && paused_and_full) {
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(cmd) => pending_cmd = Some(cmd),
                Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                Err(std_mpsc::RecvTimeoutError::Disconnected) => return Some(DecodeCmd::Shutdown),
            }
            continue;
        }
        match active.next_stereo_chunk(&mut stereo_buf, &active_io.flag) {
            DecoderRead::Samples { sample_rate, .. } => {
                pipeline.set_pitch_override_semitones(0.0);
                let raw_clock = source_clock;
                let prev_sec = source_clock.seconds();
                source_clock.record(stereo_buf.len(), sample_rate);
                pipeline.handle_input_sample_rate(sample_rate, engine);
                let pcm_start_sec = prev_sec - pipeline.buffered_source_sec();
                if !startup && previous_track.is_none() && overlap.is_none() {
                    if let Some(plan) = staged_next.as_ref().and_then(|spec| spec.plan.as_ref()) {
                        if mix_entry_loop.as_ref().map(|capture| capture.plan) != plan.a_loop_extension {
                            mix_entry_loop = plan.a_loop_extension.and_then(DeckALoopExtender::new);
                        }
                        // Capture before crossing mix_start: when mix_start ==
                        // loop_start the previous packet may contain the pre-roll.
                        if let Some(capture) = mix_entry_loop.as_mut() {
                            if capture.capture_chunk(&mut stereo_buf, &raw_clock, sample_rate, true).is_err() {
                                mix_entry_loop = None;
                            }
                        }
                    }
                }
                let pcm_rate = pipeline.tempo_override as f32;
                let was_gliding = post_glide.is_some();
                let mut pcm = pipeline.process_chunk(&mut stereo_buf);
                if was_gliding || post_tail.is_some() {
                    PostMixGlide::advance(&mut post_glide, &mut pipeline, pcm.len() / 2);
                    // Clocked publication schedules every changed rate at its PCM
                    // boundary, even if this packet overflows a paused/full ring.
                    pending_pcm.extend(pcm, pcm_rate);
                    continue;
                }
                if !startup && previous_track.is_none() && overlap.is_none() {
                    if let Some(plan) = staged_next.as_ref().and_then(|spec| spec.plan.as_ref()) {
                        if pcm_start_sec <= plan.a_mix_start_sec
                            && pcm_start_sec + (pcm.len() / 2) as f64 / f64::from(pipeline.out_sr) >= plan.a_mix_start_sec {
                            let split_frames = ((plan.a_mix_start_sec - pcm_start_sec) * pipeline.out_sr as f64)
                                .round()
                                .clamp(0.0, (pcm.len() / 2) as f64) as usize;
                            let split_samples = split_frames * 2;
                            if split_samples < pcm.len() {
                                mix_entry_pcm = pcm.split_off(split_samples);
                            }
                        }
                    }
                }
                let mut pushed = 0;
                if let Some(ref mut prod) = *engine.prod_pcm.lock() {
                    if engine.shared.decode_epoch.load(Ordering::Acquire) == epoch
                        && !engine.shared.seeking.load(Ordering::Acquire)
                    {
                        pushed = engine.shared.push_pcm(prod, &pcm);
                    }
                }
                // Never block on a full ringbuffer while paused: stash overflow in
                // `pending_pcm` so PreloadNext/ClearNext/analysis polling stay live.
                if pushed < pcm.len()
                    && engine.shared.decode_epoch.load(Ordering::Acquire) == epoch
                    && !engine.shared.seeking.load(Ordering::Acquire)
                {
                    pending_pcm.extend(pcm[pushed..].to_vec(), 1.0);
                }
            }
            DecoderRead::Eof => {
                decode_done = true;
                clean_eof = true;
                if post_glide.is_some() || post_tail.is_some() {
                    let rate = pipeline.tempo_override as f32;
                    let tail = pipeline.flush_tail();
                    PostMixGlide::advance(&mut post_glide, &mut pipeline, tail.len() / 2);
                    pending_pcm.extend(tail, rate);
                } else {
                    flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
                }
                let will_handoff = staged_next.as_ref().is_some_and(|s| s.next_epoch == engine.shared.next_preload_epoch.load(Ordering::Acquire))
                    && previous_track.is_none() && engine.shared.gapless_enabled.load(Ordering::Acquire);
                engine.shared.set_decoder_eof(epoch, !will_handoff && pending_pcm.is_empty() && post_tail.is_none());
            }
            DecoderRead::Interrupted if !cancel.load(Ordering::Acquire) && active_io.flag.load(Ordering::Acquire) => continue 'session,
            DecoderRead::Interrupted => return drain_latest_control(rx),
            DecoderRead::Fatal(e) => {
                eprintln!("[lx-audio] decode stream stopped: {e}");
                engine.cancel_analysis();
                staged_next = None;
                analysis_rx = None;
                engine.shared.automix_state(AutoMixPhase::Idle, None, &engine.event_tx);
                decode_done = true;
                clean_eof = false;
                if post_glide.is_some() || post_tail.is_some() {
                    let rate = pipeline.tempo_override as f32;
                    let tail = pipeline.flush_tail();
                    PostMixGlide::advance(&mut post_glide, &mut pipeline, tail.len() / 2);
                    pending_pcm.extend(tail, rate);
                } else {
                    flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
                }
                engine.shared.set_decoder_eof(epoch, pending_pcm.is_empty() && post_tail.is_none());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_active_seek(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    active: &mut ActiveDecoder,
    sec: f64,
    pipeline: &mut DspPipeline,
    stereo_buf: &mut Vec<f32>,
    decode_done: &mut bool,
) -> Option<SourceClock> {
    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Acquire) {
        return None;
    }
    let seek_ok = active.seek(sec);
    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Acquire) {
        return None;
    }
    let mut seek_clock = SourceClock::new(sec, pipeline.in_sr);
    if seek_ok {
        pipeline.sync_params(engine);
        pipeline.reset();
        engine.discard_pcm_and_boundaries();
        *decode_done = false;
        engine.shared.decode_eof.store(false, Ordering::Release);
        engine.shared.ended_emitted.store(false, Ordering::Release);
        engine.shared.waiting_emitted.store(false, Ordering::Release);
        engine
            .shared
            .position_us
            .store((sec.max(0.0) * 1_000_000.0).round() as u64, Ordering::Release);

        // Pre-buffer ~125ms post-seek before clearing `seeking` so playback resumes cleanly without clicks
        let prebuffer_seek = ((pipeline.out_sr as usize) / 8) * 2;
        while !*decode_done {
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch
                || cancel.load(Ordering::Relaxed)
            {
                break;
            }
            let occ = engine
                .prod_pcm
                .lock()
                .as_ref()
                .map(|p| p.occupied_len())
                .unwrap_or(0);
            if occ >= prebuffer_seek {
                break;
            }
            match active.next_stereo_chunk(stereo_buf, cancel) {
                DecoderRead::Samples { sample_rate, .. } => {
                    seek_clock.record(stereo_buf.len(), sample_rate);
                    pipeline.handle_input_sample_rate(sample_rate, engine);
                    let out_pcm = pipeline.process_chunk(stereo_buf);
                    if !out_pcm.is_empty() {
                        // The seek-safe writer still checks the active decoding epoch.
                        push_pcm_blocking_inner(engine, rx, epoch, cancel, &out_pcm, false);
                    }
                }
                DecoderRead::Eof => {
                    *decode_done = true;
                    flush_dsp_tail_pipeline(engine, rx, epoch, cancel, pipeline, false);
                    engine.shared.decode_eof.store(true, Ordering::Release);
                    break;
                }
                DecoderRead::Interrupted => {
                    *decode_done = true;
                    break;
                }
                DecoderRead::Fatal(e) => {
                    eprintln!("[lx-audio] seek prebuffer decode stopped: {e}");
                    *decode_done = true;
                    flush_dsp_tail_pipeline(engine, rx, epoch, cancel, pipeline, false);
                    engine.shared.decode_eof.store(true, Ordering::Release);
                    break;
                }
            }
        }
    } else {
        eprintln!(
            "[lx-audio] seek to {sec:.2}s failed; preserving actual playback position"
        );
    }

    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Acquire) {
        return None;
    }
    engine.shared.seeking.store(false, Ordering::Release);
    let _ = engine.event_tx.send(AudioInternalEvent::Progress {
        epoch,
        position_ms: engine.shared.position_us.load(Ordering::Relaxed) / 1000,
        duration_ms: engine.shared.duration_ms.load(Ordering::Relaxed),
        playback_rate: engine.shared.effective_playback_rate(),
        sent_unix_ms: crate::ipc_router::now_unix_ms(),
    });
    if engine.shared.playing.load(Ordering::Acquire) && !engine.shared.loading.load(Ordering::Acquire) {
        engine.shared.set_status(PlaybackStatus::Playing);
        let _ = engine.event_tx.send(AudioInternalEvent::Playing { epoch });
    }
    seek_ok.then_some(seek_clock)
}

fn flush_dsp_tail_pipeline(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    pipeline: &mut DspPipeline,
    abort_on_seeking: bool,
) {
    let tail = pipeline.flush_tail();
    if !tail.is_empty() {
        push_pcm_blocking_inner(engine, rx, epoch, cancel, &tail, abort_on_seeking);
    }
}

fn push_pcm_blocking(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    data: &[f32],
) {
    push_pcm_blocking_inner(engine, rx, epoch, cancel, data, true);
}

fn push_pcm_blocking_inner(
    engine: &Arc<AudioEngine>,
    _rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    data: &[f32],
    abort_on_seeking: bool,
) {
    let mut offset = 0;
    while offset < data.len() {
        if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch
            || cancel.load(Ordering::Relaxed)
            || (abort_on_seeking && engine.shared.seeking.load(Ordering::Acquire))
        {
            return;
        }
        let pushed = if let Some(ref mut prod) = *engine.prod_pcm.lock() {
            // clear_next() may have rewound decode_epoch while we waited for this lock.
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch {
                return;
            }
            engine.shared.push_pcm(prod, &data[offset..])
        } else {
            0
        };
        offset += pushed;
        if offset < data.len() {
            // Load/Stop/Seek/ClearNext publish cancellation through atomics. Do not
            // consume commands here: doing so used to lose preloads (or reorder seeks).
            std::thread::sleep(Duration::from_millis(5));
            // The renderer does not drain PCM during seeking (even when playing).
            // A seek tail must not wait for the seek itself to finish to make room.
            if !abort_on_seeking && pushed == 0 {
                return;
            }
        }
    }
}

fn drain_latest_control(rx: &std_mpsc::Receiver<DecodeCmd>) -> Option<DecodeCmd> {
    let mut latest = None;
    while let Ok(c) = rx.try_recv() {
        match c {
            DecodeCmd::Load { .. } | DecodeCmd::Shutdown | DecodeCmd::Stop { .. } => latest = Some(c),
            _ => {}
        }
    }
    latest
}

fn emit_decode_error(engine: &Arc<AudioEngine>, epoch: u64, code: u32, message: String) {
    engine.shared.loading.store(false, Ordering::Release);
    engine.shared.playing.store(false, Ordering::Release);
    engine.shared.error_code.store(code, Ordering::Relaxed);
    engine.shared.set_status(PlaybackStatus::Error);
    let _ = engine
        .event_tx
        .send(AudioInternalEvent::Error { epoch, code, message });
}

fn stream_rebuild_due(last_rebuild_attempt: Option<Instant>, now: Instant) -> bool {
    last_rebuild_attempt.is_none_or(|last| now.duration_since(last) >= Duration::from_millis(500))
}

fn should_activate_rebuilt_stream(
    wants_active_hw: bool,
    playing_hw_needs_restore: bool,
    playing: bool,
) -> bool {
    wants_active_hw || (playing_hw_needs_restore && playing)
}

fn event_tick_loop(engine_weak: std::sync::Weak<AudioEngine>) {
    let mut analyser = SpectrumAnalyser::new();
    let mut sample_scratch = [0.0_f32; 2048];
    let mut last_progress_tick = Instant::now();
    let mut last_low_freq_tick = Instant::now();
    let mut last_low_freq_sent: f32 = -1.0;
    let mut last_rebuild_attempt: Option<Instant> = None;
    let mut playing_hw_needs_restore = false;

    loop {
        std::thread::sleep(Duration::from_millis(32));
        let Some(engine) = engine_weak.upgrade() else {
            break;
        };

        engine.shared.flush_realtime_events(&engine.event_tx);

        // Hardware must keep running through a seek; only live reporting excludes it.
        let wants_active_hw = engine.shared.playing.load(Ordering::Acquire)
            && !engine.shared.loading.load(Ordering::Acquire)
            && !engine.shared.ended_emitted.load(Ordering::Acquire);
        let playing = wants_active_hw && !engine.shared.seeking.load(Ordering::Acquire);

        if engine.shared.stream_needs_rebuild.load(Ordering::Acquire)
            && engine.shared.has_source.load(Ordering::Acquire)
        {
            // Remember hardware state across failures: preparation drops the old
            // stream and clears is_playing_hw even if opening its replacement fails.
            playing_hw_needs_restore |= engine.stream_holder.lock().is_playing_hw;
            let now = Instant::now();
            if (wants_active_hw || playing_hw_needs_restore)
                && stream_rebuild_due(last_rebuild_attempt, now)
            {
                last_rebuild_attempt = Some(now);
                let result = if should_activate_rebuilt_stream(
                    wants_active_hw,
                    playing_hw_needs_restore,
                    engine.shared.playing.load(Ordering::Acquire),
                ) {
                    engine.ensure_stream_active()
                } else {
                    engine.ensure_stream_prepared()
                };
                if let Err(e) = result {
                    eprintln!("[lx-audio] stream rebuild failed: {e}");
                    engine.shared.stream_needs_rebuild.store(true, Ordering::Release);
                } else {
                    playing_hw_needs_restore = false;
                }
            }
        } else {
            playing_hw_needs_restore = false;
        }

        if playing {
            engine.shared.touch_activity();
            let need_low = engine.shared.spectrum_low_freq.load(Ordering::Relaxed);
            let need_bins = engine.shared.spectrum_full_bins.load(Ordering::Relaxed);
            if need_low || need_bins {
                let count = {
                    let mut cons = engine.shared.cons_spectrum.lock();
                    cons.pop_slice(&mut sample_scratch)
                };
                if count >= 2 {
                    let even = count - (count % 2);
                    analyser.push_interleaved(&sample_scratch[..even]);
                    analyser.compute_snapshot();
                    // LowFreq-only consumers are throttled to ~20Hz with a coarser delta
                    // threshold; full-bins (visualizer) keeps the 32ms cadence.
                    let low_freq_delta = if need_bins { 0.005 } else { 0.01 };
                    let low_freq_ready = need_bins
                        || last_low_freq_tick.elapsed() >= Duration::from_millis(48);
                    if need_low
                        && low_freq_ready
                        && (analyser.latest_low_freq - last_low_freq_sent).abs() > low_freq_delta
                    {
                        last_low_freq_tick = Instant::now();
                        last_low_freq_sent = analyser.latest_low_freq;
                        let _ = engine.event_tx.send(AudioInternalEvent::LowFreq {
                            value: analyser.latest_low_freq,
                        });
                    }
                    if need_bins {
                        let _ = engine.event_tx.send(AudioInternalEvent::Spectrum {
                            bins: analyser.latest_bins.to_vec(),
                        });
                    }
                }
            }

            if last_progress_tick.elapsed() >= Duration::from_millis(350)
                && !engine.shared.seeking.load(Ordering::Acquire)
            {
                last_progress_tick = Instant::now();
                let epoch = engine.shared.load_epoch.load(Ordering::Relaxed);
                let position_ms = engine.shared.position_us.load(Ordering::Relaxed) / 1000;
                let duration_ms = engine.shared.duration_ms.load(Ordering::Relaxed);
                let playback_rate = engine.shared.effective_playback_rate();
                let _ = engine.event_tx.send(AudioInternalEvent::Progress {
                    epoch,
                    position_ms,
                    duration_ms,
                    playback_rate,
                    sent_unix_ms: crate::ipc_router::now_unix_ms(),
                });
            }
        } else {
            if last_low_freq_sent > 0.0 {
                analyser.reset();
                last_low_freq_sent = 0.0;
                let _ = engine.event_tx.send(AudioInternalEvent::LowFreq { value: 0.0 });
            }
            // Idle WASAPI stream suspend after 3 seconds of silence to save power/CPU
            let idle_ms =
                monotonic_ms().saturating_sub(engine.shared.last_activity_ms.load(Ordering::Relaxed));
            if idle_ms > 3000 && !engine.shared.loading.load(Ordering::Acquire) {
                engine.pause_hw_stream_if_idle();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    std::thread_local! {
        static MEASURE_RENDER_ALLOCATIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static RENDER_HEAP_OPERATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    struct RenderAllocationCounter;
    fn count_render_heap_operation() {
        let _ = MEASURE_RENDER_ALLOCATIONS.try_with(|enabled| {
            if enabled.get() { let _ = RENDER_HEAP_OPERATIONS.try_with(|count| count.set(count.get() + 1)); }
        });
    }
    unsafe impl std::alloc::GlobalAlloc for RenderAllocationCounter {
        unsafe fn alloc(&self, layout: std::alloc::Layout) -> *mut u8 {
            count_render_heap_operation();
            unsafe { std::alloc::System.alloc(layout) }
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: std::alloc::Layout) {
            count_render_heap_operation();
            unsafe { std::alloc::System.dealloc(pointer, layout); }
        }
        unsafe fn realloc(&self, pointer: *mut u8, layout: std::alloc::Layout, size: usize) -> *mut u8 {
            count_render_heap_operation();
            unsafe { std::alloc::System.realloc(pointer, layout, size) }
        }
    }
    #[global_allocator]
    static TEST_ALLOCATOR: RenderAllocationCounter = RenderAllocationCounter;

    struct TestEngine {
        engine: Arc<AudioEngine>,
        rx: std_mpsc::Receiver<DecodeCmd>,
        events: tokio_mpsc::UnboundedReceiver<AudioInternalEvent>,
        cache_dir: std::path::PathBuf,
        worker: Option<std::thread::JoinHandle<()>>,
    }

    impl TestEngine {
        // No background threads or audio device access in these pipeline/queue tests.
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let cache_dir = std::env::temp_dir().join(format!(
                "lx-audio-engine-test-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            let (spec_prod, spec_cons) = HeapRb::<f32>::new(16).split();
            let (boundary_prod, boundary_cons) = HeapRb::new(BOUNDARY_CAPACITY).split();
            let (event_prod, event_cons) = HeapRb::new(BOUNDARY_CAPACITY + 16).split();
            let shared = Arc::new(AudioShared {
                volume_bits: AtomicU32::new(1.0_f32.to_bits()),
                muted: AtomicBool::new(false),
                playback_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
                playing: AtomicBool::new(false),
                has_source: AtomicBool::new(true),
                loading: AtomicBool::new(false),
                seeking: AtomicBool::new(false),
                decode_eof: AtomicBool::new(false),
                eof_handoff_transaction: AtomicBool::new(false),
                ended_emitted: AtomicBool::new(false),
                waiting_emitted: AtomicBool::new(false),
                status_code: AtomicU8::new(0),
                error_code: AtomicU32::new(0),
                load_epoch: AtomicU64::new(0),
                decode_epoch: AtomicU64::new(0),
                next_epoch_counter: AtomicU64::new(0),
                next_preload_epoch: AtomicU64::new(0),
                gapless_enabled: AtomicBool::new(true),
                boundary_queue: BoundaryQueue::default(),
                prod_boundaries: Mutex::new(boundary_prod),
                cons_rt_events: Mutex::new(event_cons),
                deck_io: Mutex::new(DeckIoCancellations::default()),
                next_boundary_frame: AtomicU64::new(u64::MAX),
                published_frames_total: AtomicU64::new(0),
                rendered_frames_total: AtomicU64::new(0),
                pcm_reset_seq: AtomicU64::new(0),
                published_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
                mix_rollback: Mutex::new(None),
                post_tail_shadow: Mutex::new(None),
                mix_rg_override: AtomicBool::new(false),
                mix_rg_epoch: AtomicU64::new(0),
                mix_rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
                mix_effective_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
                post_mix_level_bits: AtomicU32::new(1.0_f32.to_bits()),
                post_mix_release_frames: AtomicU64::new(0),
                automix_phase: AtomicU8::new(0),
                next_decode_eof: AtomicBool::new(false),
                rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
                rg_config: Mutex::new(ReplayGainConfig::default()),
                track_replay_gains: Mutex::new(VecDeque::new()),
                duration_ms: AtomicU64::new(0),
                position_us: AtomicU64::new(0),
                out_sample_rate: AtomicU32::new(48000),
                spectrum_low_freq: AtomicBool::new(false),
                spectrum_full_bins: AtomicBool::new(false),
                dsp_dirty: AtomicU64::new(0),
                dsp: Mutex::new(DspParams::default()),
                cons_pcm: Mutex::new(PcmConsumer { pcm: None, boundaries: boundary_cons, events: event_prod }),
                prod_spectrum: Mutex::new(spec_prod),
                cons_spectrum: Mutex::new(spec_cons),
                stream_needs_rebuild: AtomicBool::new(false),
                last_activity_ms: AtomicU64::new(0),
            });
            let (decode_tx, rx) = std_mpsc::channel();
            let (event_tx, events) = tokio_mpsc::unbounded_channel();
            let engine = Arc::new(AudioEngine {
                shared,
                audio_proxy: Arc::new(AudioProxy::new(cache_dir.clone())),
                decode_tx,
                active_cancel: Mutex::new((Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()))),
                automix_config: Mutex::new(AutoMixConfig::default()),
                analysis_cache: Arc::new(AnalysisCache::new(64)),
                analysis_cancel: Mutex::new((Arc::new(AtomicBool::new(false)), Arc::new(Notify::new()))),
                prod_pcm: Mutex::new(None),
                stream_holder: Mutex::new(StreamHolder {
                    stream: None,
                    device_id: "default".to_string(),
                    max_channels: false,
                    out_sr: 48000,
                    is_playing_hw: false,
                    exclusive_mode: false,
                    exclusive_active: false,
                    last_fallback_reason: None,
                }),
                event_tx,
                test_without_device: true,
            });
            engine.allocate_ring_buffer(48000);
            Self {
                engine,
                rx,
                events,
                cache_dir,
                worker: None,
            }
        }

        fn start_decoder(&mut self) {
            let (_, empty_rx) = std_mpsc::channel();
            let rx = std::mem::replace(&mut self.rx, empty_rx);
            let weak = Arc::downgrade(&self.engine);
            self.worker = Some(std::thread::spawn(move || decode_thread_main(weak, rx)));
        }

        fn stage_gapless(
            &mut self,
            current_frames: usize,
            next_frames: usize,
            next_eof: bool,
        ) -> (StagedNextSpec, ReplayGainInfo) {
            let engine = &self.engine;
            let from_epoch = engine.load("current.wav".into(), None, None, false);
            let next_epoch = engine.preload_next("next.wav".into(), None, None);
            while self.events.try_recv().is_ok() {}
            engine.shared.loading.store(false, Ordering::Release);
            engine.shared.playing.store(true, Ordering::Release);
            engine.shared.set_status(PlaybackStatus::Playing);
            engine.shared.duration_ms.store(20_000, Ordering::Release);
            engine.shared.position_us.store(9_000_000, Ordering::Release);
            engine.set_replay_gain("track".into(), 0.0, false);
            let current_rg = ReplayGainInfo {
                track_gain_db: Some(0.0),
                ..ReplayGainInfo::default()
            };
            engine.shared.set_track_replay_gain(from_epoch, Some(current_rg));
            let current_pcm = [0.25, -0.25].repeat(current_frames);
            assert_eq!(engine.shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &current_pcm), current_pcm.len());
            let spec = StagedNextSpec {
                for_epoch: from_epoch,
                next_epoch,
                src: "next.wav".into(),
                proxy: None,
                headers: None,
                meta: PreloadTrackMeta::default(),
                plan: None,
                ..Default::default()
            };
            let next_rg = ReplayGainInfo {
                track_gain_db: Some(-6.0),
                album_gain_db: Some(-9.0),
                ..ReplayGainInfo::default()
            };
            let next_pcm = [0.25, -0.25].repeat(next_frames);
            assert_eq!(queue_gapless_handoff(
                engine, &spec, current_frames as u64, 12_345,
                Some(next_rg.clone()), next_eof, &next_pcm, &AtomicBool::new(false),
            ), Some(next_pcm.len()));
            (spec, next_rg)
        }
    }

    impl Drop for TestEngine {
        fn drop(&mut self) {
            if let Some(worker) = self.worker.take() {
                self.engine.stop();
                let _ = self.engine.decode_tx.send(DecodeCmd::Shutdown);
                let result = worker.join();
                if !std::thread::panicking() { result.expect("test decode thread failed"); }
            }
            let _ = std::fs::remove_dir_all(&self.cache_dir);
        }
    }

    // Tiny boundary tests inspect all original PCM amplitudes, not just the
    // limiter's initial zeros. Drain only the documented delay directly; this
    // must never consume/clock extra source PCM or commit a queued boundary.
    fn render_and_collect_delayed_pcm(
        render: &mut StereoRenderState,
        output: &mut [f32],
        shared: &AudioShared,
        event_tx: &tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) {
        RENDER_HEAP_OPERATIONS.with(|count| count.set(0));
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(true));
        render.render_stereo_f32(output, shared, event_tx);
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(false));
        assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
        shared.flush_realtime_events(event_tx);
        let latency_samples = render.limiter.latency_frames() * 2;
        let mut delayed = vec![0.0; output.len() + latency_samples];
        delayed[..output.len()].copy_from_slice(output);
        render.limiter.process_interleaved(&mut delayed[output.len()..]);
        assert!(delayed[..latency_samples].iter().all(|sample| *sample == 0.0));
        output.copy_from_slice(&delayed[latency_samples..]);
        render.limiter_pending_frames = 0;
    }

    // Deterministic, unpitched PCM fixtures: a quiet constant bed with short
    // clock pulses, plus B's leading silence. No device or external media needed.
    fn write_automix_wav(path: &std::path::Path, bpm: f64, leading_sec: f64) {
        let sr = 8000_u32;
        let frames = sr * 50;
        let data_len = frames * 4;
        let mut bytes = Vec::with_capacity(data_len as usize + 44);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&sr.to_le_bytes());
        bytes.extend_from_slice(&(sr * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for frame in 0..frames {
            let sec = frame as f64 / sr as f64;
            let value = if sec < leading_sec { 0_i16 } else if ((sec - leading_sec) % (60.0 / bpm)) < 0.025 { 8192 } else { 6144 };
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes.extend_from_slice(&(-value).to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    fn cached_test_analysis(kind: SegmentKind, bpm: f32) -> SegmentAnalysis {
        let outro = kind == SegmentKind::Outro;
        let first = if outro { 18.0 } else { 2.0 };
        let step = 60.0 / bpm as f64;
        SegmentAnalysis {
            kind, sample_rate: 8000, window_offset_sec: if outro { 18.0 } else { 0.0 },
            window_duration_sec: 32.0, track_duration_sec: 50.0, median_rms_db: -14.0,
            integrated_lufs: -14.0, active_rms_db: -14.0, peak_linear: 0.7,
            ending_kind: if outro { crate::audio::automix_types::MixEndingKind::Hard } else { crate::audio::automix_types::MixEndingKind::Unknown },
            effective_boundary_sec: if outro { 50.0 } else { 2.0 },
            energy_transition_sec: if outro { 42.0 } else { 2.0 },
            vocal_boundary_sec: if outro { 40.0 } else { 14.0 },
            vocal_spans: if outro { vec![(20.0, 40.0)] } else { vec![(14.0, 30.0)] },
            tempo_steady_span: Some((first, 49.0)),
            boundary_energy_rel_db: -2.0, bpm, bpm_confidence: 0.95,
            beats_sec: (0..).map(|i| first + i as f64 * step).take_while(|t| *t < 50.0).collect(),
            downbeat_phase: 0, chroma: [0.0; 12], camelot_key: None,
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

    fn staged_analysis_fixture(engine: &AudioEngine, a_bpm: f32, b_bpm: f32) -> StagedNextSpec {
        engine.set_automix(true, "auto".into(), false);
        let for_epoch = engine.load("a.wav".into(), None, None, false);
        let next_epoch = engine.preload_next("b.wav".into(), None, None);
        let mut spec = StagedNextSpec {
            for_epoch, next_epoch, src: "b.wav".into(),
            a_analysis: Some(cached_test_analysis(SegmentKind::Outro, a_bpm)),
            b_analysis: Some(cached_test_analysis(SegmentKind::Intro, b_bpm)),
            duration_a_sec: 50.0, duration_b_sec: 50.0,
            meta: PreloadTrackMeta { duration_hint_ms: Some(50_000), ..Default::default() },
            ..Default::default()
        };
        spec.plan = Some(replan_staged_next(engine, &spec, 0.0));
        assert_ne!(spec.plan.as_ref().unwrap().strategy, TransitionStrategy::Gapless);
        spec
    }

    fn arrangement_fixture(engine: &AudioEngine) -> StagedNextSpec {
        let mut spec = staged_analysis_fixture(engine, 120.0, 120.0);
        for analysis in [spec.a_analysis.as_mut().unwrap(), spec.b_analysis.as_mut().unwrap()] {
            analysis.bass_activity_10hz = vec![0.9; 320];
            analysis.drum_activity_10hz = vec![0.9; 320];
            analysis.low_band_rms_db = -24.0;
        }
        spec.b_analysis.as_mut().unwrap().beats_sec = vec![6.0, 7.0];
        spec.meta.b_vocal_spans = vec![(6.0, 8.0)];
        let mut plan = AutoMixPlan {
            strategy: TransitionStrategy::BeatmatchBassSwap,
            a_mix_start_sec: 40.0, a_mix_end_sec: 50.0, mix_duration_sec: 10.0,
            b_start_sec: 2.0, handoff_ratio: 0.5,
            level_match_source_db: Some(0.0), level_match_b_peak: Some(0.7),
            ..AutoMixPlan::gapless(50.0)
        };
        refresh_plan_arrangement(&mut plan, spec.a_analysis.as_ref(), spec.b_analysis.as_ref(), &spec.meta.b_vocal_spans, automix_plan_context(engine, &spec));
        spec.plan = Some(plan);
        spec
    }

    #[test]
    fn late_window_refresh_reprojects_vocals_bass_swap_and_low_trim_before_start() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let mut spec = arrangement_fixture(engine);
        engine.shared.set_track_replay_gain(spec.for_epoch, Some(ReplayGainInfo { track_gain_db: Some(-14.0), ..Default::default() }));
        engine.set_replay_gain("track".into(), 0.0, false);
        update_plan_replay_gain(spec.plan.as_mut().unwrap(), 10.0_f32.powf(-14.0 / 20.0), 1.0);
        let StagedMixWindow::Start(plan) = staged_mix_window(engine, &spec, 43.0, 0, 8000, None) else {
            panic!("a seven-second retained window must start after re-arrangement");
        };
        assert_eq!(plan.a_mix_start_sec, 43.0);
        assert_eq!(plan.mix_duration_sec, 7.0);
        assert!((plan.a_vocal_duck_spans[0].0 - 3.92 / 7.0).abs() < 1e-6);
        assert!((plan.a_vocal_duck_spans[0].1 - 6.16 / 7.0).abs() < 1e-6);
        assert!((plan.bass_swap_center - 4.0 / 7.0).abs() < 1e-6);
        assert!((plan.b_low_trim_db + 4.875).abs() < 1e-6);
    }

    #[test]
    fn actual_b_cue_refreshes_arrangement_and_live_low_trim_in_both_mixers() {
        const SR: u32 = 8000;
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.out_sample_rate.store(SR, Ordering::Release);
        engine.allocate_ring_buffer(SR);
        std::fs::create_dir_all(&fixture.cache_dir).unwrap();
        let b_path = fixture.cache_dir.join("arrangement-cue-b.wav");
        write_automix_wav(&b_path, 120.0, 0.0);
        let mut spec = arrangement_fixture(engine);
        spec.src = b_path.to_string_lossy().into_owned();
        engine.shared.set_track_replay_gain(spec.for_epoch, Some(ReplayGainInfo { track_gain_db: Some(-14.0), ..Default::default() }));
        engine.set_replay_gain("track".into(), 0.0, false);
        let mut plan = spec.plan.take().unwrap();
        plan.a_mix_start_sec = 43.0;
        plan.mix_duration_sec = 7.0;
        let requested_cue = 2.000_08;
        plan.b_start_sec = requested_cue;
        let cancel = AtomicBool::new(false);
        let mut mix = DualDeckMix::open(engine, &spec, plan, SR, SR, &cancel).unwrap();
        let cue = mix.effective_b_start_sec;
        assert!((cue - requested_cue).abs() > 1e-6, "the WAV cue must land on an actual sample");
        assert_eq!(mix.plan.b_start_sec, cue);
        assert!((f64::from(mix.plan.a_vocal_duck_spans[0].0) - (6.0 - cue - 0.08) / 7.0).abs() < 1e-7);
        assert!((f64::from(mix.plan.a_vocal_duck_spans[0].1) - (8.0 - cue + 0.16) / 7.0).abs() < 1e-7);
        assert!((mix.plan.bass_swap_center - (6.0 - cue) / 7.0).abs() < 1e-6);
        assert_eq!(mix.plan.b_level_match_db, -6.0);
        assert!((mix.plan.b_low_trim_db + 4.875).abs() < 1e-6);

        // Warm reference mixers with exactly the same B-only block. A silent
        // deck makes equality of the full mix and rollback B path observable.
        let mut refreshed = AutoMixTransitionMixer::new(SR, mix.plan.clone(), 1.0, 1.0);
        let mut stale = AutoMixTransitionMixer::new(SR, mix.plan.clone(), 1.0, 1.0);
        mix.deck_a_q.extend(vec![0.0; 2048], 1.0);
        mix.deck_b_q = ClockedPcm::default();
        mix.deck_b_q.extend(vec![0.1; 2048], 1.0);
        let mut active = test_seek_decoder();
        let mut pipeline = DspPipeline::new(SR, SR);
        let mut clock = SourceClock::new(43.0, SR);
        let mut eof = false;
        let a_io = DeckIoCancel::new(spec.for_epoch);
        mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
        let samples = mix.pending.as_ref().unwrap().b_out.len();
        let b_input = vec![0.1 * mix.b_relative_gain; samples];
        let mut expected = vec![0.0; samples];
        let mut old_trim = vec![0.0; samples];
        for reference in [&mut refreshed, &mut stale] {
            reference.set_replay_gains(1.0, 1.0, mix.plan.b_level_match_linear());
            reference.mix_interleaved(&[], &b_input, &mut expected, 0.0, 1.0 / mix.total_frames as f64);
        }
        assert!(mix.publish_block(engine, &cancel));
        engine.set_replay_gain("off".into(), 0.0, false);
        assert_eq!(engine.shared.mix_rollback.lock().as_ref().unwrap().replay_gain.as_ref().unwrap().plan.b_low_trim_db, 0.0);
        // Resume after bass_swap_center (~0.571) so B owns the bass and calibration is audible.
        mix.rendered_frames = (mix.total_frames * 65) / 100;
        let p = mix.rendered_frames as f64 / mix.total_frames as f64;
        refreshed.set_b_low_trim_db(0.0);
        refreshed.mix_interleaved(&[], &b_input, &mut expected, p, 1.0 / mix.total_frames as f64);
        stale.mix_interleaved(&[], &b_input, &mut old_trim, p, 1.0 / mix.total_frames as f64);
        mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
        assert_eq!(mix.plan.b_low_trim_db, 0.0);
        assert_eq!(mix.plan.b_level_match_db, -6.0, "live residual gain is already handled by the rollback correction");
        let block = mix.pending.as_ref().unwrap();
        assert!(block.out.iter().zip(&block.b_out).all(|(full, b)| (full - b).abs() < 1e-6));
        assert!(block.b_out.iter().zip(&expected).all(|(actual, expected)| (actual - expected).abs() < 1e-6));
        assert!(expected.iter().zip(&old_trim).any(|(new, old)| (new - old).abs() > 1e-4));

        engine.shared.loading.store(false, Ordering::Release);
        engine.shared.playing.store(true, Ordering::Release);
        let mut render = StereoRenderState::new(SR);
        render_and_collect_delayed_pcm(&mut render, &mut vec![0.0; samples], &engine.shared, &engine.event_tx);
    }

    #[test]
    fn automix_late_analysis_replans_later_window_or_falls_back_to_gapless() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let mut spec = staged_analysis_fixture(engine, 120.0, 124.0);
        let mut stale = spec.plan.as_ref().unwrap().clone();
        stale.a_mix_start_sec = 20.0;
        stale.a_mix_end_sec = 30.0;
        stale.mix_duration_sec = 10.0;
        spec.plan = Some(stale);
        // The decoded clock is 500 ms ahead of the first retained A frame. The
        // obsolete window has only two seconds; a fresh structural window fits.
        let earliest = first_unpublished_a_sec(28.5, 4000, 8000);
        assert_eq!(earliest, 28.0);
        match staged_mix_window(engine, &spec, 28.5, 4000, 8000, None) {
            StagedMixWindow::Wait(plan) => {
                assert!(plan.a_mix_start_sec > 28.55, "{plan:?}");
                assert!(plan.mix_duration_sec >= 4.0, "{plan:?}");
                set_staged_plan(engine, &mut spec, Some(plan));
                assert_eq!(engine.shared.automix_phase.load(Ordering::Acquire), 2);
            }
            _ => panic!("late analysis must retain a complete later window"),
        }
        let mut plan = spec.plan.as_ref().unwrap().clone();
        plan.a_mix_start_sec = 40.0;
        plan.a_mix_end_sec = 50.0;
        plan.mix_duration_sec = 10.0;
        spec.plan = Some(plan);
        // Six seconds still exceeds four, but is below 70%: it must be a fresh
        // planner result (possibly Gapless), never the old ten-second plan cut to six.
        let expected = replan_staged_next(engine, &spec, 44.0);
        match staged_mix_window(engine, &spec, 44.0, 0, 8000, None) {
            StagedMixWindow::Start(plan) | StagedMixWindow::Wait(plan) => assert_eq!(plan, expected),
            StagedMixWindow::Gapless(reason) => {
                assert_eq!(reason, "late_replan_gapless");
                assert_eq!(expected.strategy, TransitionStrategy::Gapless);
            }
        }
        for decoded in [47.0, 49.0, 51.0] {
            assert!(matches!(staged_mix_window(engine, &spec, decoded, 0, 8000, None), StagedMixWindow::Gapless("late_replan_gapless")));
        }
        spec.a_analysis = None;
        assert!(matches!(staged_mix_window(engine, &spec, 44.0, 0, 8000, None), StagedMixWindow::Gapless("late_replan_gapless")));
        // Ordinary small lateness still uses the cheap source-time-safe trim.
        assert!(matches!(staged_mix_window(engine, &spec, 42.0, 0, 8000, None), StagedMixWindow::Start(plan)
            if plan.a_mix_start_sec == 42.0 && plan.mix_duration_sec >= 7.0));
    }

    #[test]
    fn automix_update_next_vocal_spans_revises_staged_plan_and_ignores_stale_epoch() {
        let mut fixture = TestEngine::new();
        let engine = Arc::clone(&fixture.engine);
        let mut spec = staged_analysis_fixture(&engine, 90.0, 130.0);
        spec.a_analysis.as_mut().unwrap().ending_kind = crate::audio::automix_types::MixEndingKind::Unknown;
        spec.plan = Some(replan_staged_next(&engine, &spec, 0.0));
        let next_epoch = spec.next_epoch;
        let old_plan = spec.plan.clone();
        let latest_vocals = vec![(2.0, 50.0)];
        let mut staged = Some(spec.clone());
        revise_staged_next_vocals(&engine, &mut staged, next_epoch - 1, latest_vocals.clone(), 0.0, true);
        revise_staged_next_vocals(&engine, &mut staged, next_epoch, latest_vocals.clone(), 0.0, false);
        assert_eq!(staged.as_ref().unwrap().plan, old_plan);
        assert!(!staged.as_ref().unwrap().b_vocals_revised);
        // Exercise the public IPC-facing entry and its exact decoder command.
        while fixture.rx.try_recv().is_ok() {}
        set_staged_plan(&engine, staged.as_mut().unwrap(), old_plan.clone());
        engine.update_next_vocal_spans(next_epoch, latest_vocals.clone());
        let DecodeCmd::UpdateNextVocalSpans { next_epoch: received, b_vocal_spans } = fixture.rx.try_recv().unwrap() else { panic!("vocal command missing") };
        assert_eq!(received, next_epoch);
        revise_staged_next_vocals(&engine, &mut staged, received, b_vocal_spans, 0.0, true);
        let revised = staged.as_ref().unwrap();
        assert!(revised.b_vocals_revised);
        assert_eq!(revised.meta.b_vocal_spans, latest_vocals);
        assert_ne!(revised.plan, old_plan, "late lyrics must change the vocal-safe plan");
        let expected = revised.plan.clone();
        let phases: Vec<_> = std::iter::from_fn(|| fixture.events.try_recv().ok()).filter_map(|event| match event {
            AudioInternalEvent::AutoMixState { phase, .. } => Some(phase), _ => None,
        }).collect();
        assert_eq!(phases.iter().filter(|phase| **phase == AutoMixPhase::Ready).count(), 2, "revisions must publish updated Ready details");

        // Freeze the original lyric snapshot inside a real background analysis.
        // Deliver revised lyrics before consuming its result, with no analyses
        // yet installed in the staged spec; the completion must replan again.
        engine.analysis_cache.insert("a.wav".into(), SegmentKind::Outro, spec.a_analysis.clone().unwrap());
        engine.analysis_cache.insert("b.wav".into(), SegmentKind::Intro, spec.b_analysis.clone().unwrap());
        let receiver = spawn_automix_analysis(&engine, &spec, "a.wav", &None, &None, 50.0);
        let mut analyzing = Some(StagedNextSpec { a_analysis: None, b_analysis: None, plan: None, ..spec });
        engine.update_next_vocal_spans(next_epoch, latest_vocals.clone());
        let DecodeCmd::UpdateNextVocalSpans { next_epoch, b_vocal_spans } = fixture.rx.try_recv().unwrap() else { panic!("vocal command missing") };
        revise_staged_next_vocals(&engine, &mut analyzing, next_epoch, b_vocal_spans, 0.0, true);
        assert!(analyzing.as_ref().unwrap().plan.is_none());
        assert!(analyzing.as_ref().unwrap().b_vocals_revised);
        let result = receiver.recv_timeout(Duration::from_secs(5)).expect("cached analysis must return");
        assert_eq!(result.plan.as_ref().ok(), old_plan.as_ref());
        assert!(result.a_analysis.is_some() && result.b_analysis.is_some());
        apply_staged_analysis(&engine, analyzing.as_mut().unwrap(), result, 0.0);
        assert_eq!(analyzing.as_ref().unwrap().plan, expected);
        assert_eq!(analyzing.as_ref().unwrap().meta.b_vocal_spans, latest_vocals);
        engine.shared.next_preload_epoch.store(next_epoch + 1, Ordering::Release);
        revise_staged_next_vocals(&engine, &mut analyzing, next_epoch, vec![(0.0, 1.0)], 0.0, true);
        assert_eq!(analyzing.as_ref().unwrap().plan, expected);
        assert_eq!(analyzing.as_ref().unwrap().meta.b_vocal_spans, latest_vocals);
    }

    fn post_tail_test_pair(strategy: TransitionStrategy, level_db: f32, release_sec: f64)
        -> (Option<PostMixTailState>, AutoMixPostTail, (f32, f32))
    {
        const SR: u32 = 8000;
        let mut plan = AutoMixPlan::gapless(10.0);
        plan.strategy = strategy;
        plan.mix_duration_sec = 2.0;
        plan.b_level_match_db = level_db;
        plan.b_level_release_sec = release_sec;
        let mut mixer = AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0);
        let mut oracle = AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0);
        let mut last = (0.0, 0.0);
        for frame in 0..SR * 2 {
            let x = if frame < SR * 2 - 160 { (((frame * 73) % 127) as f32 / 127.0 - 0.5) * 0.16 } else { 0.0 };
            let p = frame as f64 / f64::from(SR * 2);
            last = mixer.mix_frame(x, -x, 0.0, 0.0, p);
            assert_eq!(last, oracle.mix_frame(x, -x, 0.0, 0.0, p));
        }
        (Some(PostMixTailState {
            tail: mixer.take_post_tail().unwrap(), initial_level_match_ln: plan.b_level_match_linear().ln(),
            release_total_frames: (release_sec * f64::from(SR)).round() as u64, elapsed_frames: 0, a_rg_baked: 0.7,
        }), oracle.take_post_tail().unwrap(), last)
    }

    #[test]
    fn automix_post_tail_stays_continuous_across_live_replay_gain_change_in_queue() {
        const SR: u32 = 8000;
        const LEVEL_DB: f32 = -6.0;
        for (strategy, end_queued) in [TransitionStrategy::SmartReverbFade, TransitionStrategy::SmartEchoFade].into_iter()
            .flat_map(|strategy| [false, true].map(move |end_queued| (strategy, end_queued)))
        {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let shared = &engine.shared;
            shared.out_sample_rate.store(SR, Ordering::Release);
            let (prod, cons) = HeapRb::new(147).split(); // Odd capacity also wraps between channels.
            *engine.prod_pcm.lock() = Some(prod);
            shared.cons_pcm.lock().pcm = Some(cons);
            shared.set_track_replay_gain(0, Some(ReplayGainInfo { track_gain_db: Some(-6.020_6), ..Default::default() }));
            engine.set_replay_gain("track".into(), 0.0, false);
            let old_rg = f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire));
            assert!((old_rg - 0.5).abs() < 1e-6);
            shared.playing.store(true, Ordering::Release);
            let (mut post_tail, mut reference, _) = post_tail_test_pair(strategy, LEVEL_DB, 1.0);
            let mut initial_ln = post_tail.as_ref().unwrap().initial_level_match_ln;
            if end_queued {
                shared.mix_rg_gain_bits.store(0.7_f32.to_bits(), Ordering::Release);
                shared.mix_rg_override.store(true, Ordering::Release);
                shared.enqueue_boundary_at(&mut shared.boundary_queue.lock(), 0, BoundaryKind::AutoMixEnd {
                    epoch: 0, level_match_linear: initial_ln.exp(), level_release_sec: 1.0, rendered_b_rg: old_rg / 0.7,
                }, &engine.event_tx);
            }
            let mut pending = ClockedPcm::default();
            pending.extend(vec![0.0; SR as usize * 3 * 2], 1.0);
            let cancel = AtomicBool::new(false);
            publish_clocked_pcm(engine, 0, &mut pending, &cancel, 1.0, &mut post_tail);
            let mut render = StereoRenderState::new(SR);
            render.sync_pcm_reset(shared);
            if end_queued {
                render.gain_cur = 0.7;
                render.mix_rg_was_overridden = true;
            } else {
                render.start_level_match_release(initial_ln.exp(), u64::from(SR));
                render.gain_cur = old_rg * render.level_match_cur;
            }
            let prefix_frames = if end_queued { 0 } else { 7 };
            let mut prefix = vec![0.0; prefix_frames * 2];
            render_and_collect_delayed_pcm(&mut render, &mut prefix, shared, &engine.event_tx);
            for frame in prefix.chunks_exact(2) {
                let wet = reference.next_frame();
                assert!((frame[0] - wet.0 * 0.7).abs() < 2e-6 && (frame[1] - wet.1 * 0.7).abs() < 2e-6);
            }
            // Most old-calibration frames remain unread. New publication must
            // agree with their in-place rewrite even through a ring wrap.
            engine.set_replay_gain("off".into(), 0.0, false);
            let new_rg = f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire));
            assert_eq!(new_rg, 1.0);
            {
                let shadow = shared.post_tail_shadow.lock();
                let shadow = shadow.as_ref().unwrap();
                assert_eq!(shadow.first_frame, prefix_frames as u64);
                assert_eq!(shadow.published_b_rg, new_rg);
                assert!(!shadow.tail_pcm.is_empty());
                if end_queued { assert_ne!(initial_ln, shadow.initial_level_match_ln); }
                initial_ln = shadow.initial_level_match_ln;
            }
            let mut elapsed = prefix_frames as u64;
            let mut gain = render.gain_cur;
            if end_queued {
                gain *= new_rg * initial_ln.exp() / f32::from_bits(shared.mix_rg_gain_bits.load(Ordering::Acquire));
            }
            while !pending.is_empty() {
                publish_clocked_pcm(engine, 0, &mut pending, &cancel, 1.0, &mut post_tail);
                let queued = engine.prod_pcm.lock().as_ref().unwrap().occupied_len() & !1;
                let mut output = vec![0.0; queued];
                render_and_collect_delayed_pcm(&mut render, &mut output, shared, &engine.event_tx);
                for actual in output.chunks_exact(2) {
                    let level = post_mix_level_at(initial_ln, elapsed, u64::from(SR));
                    let bus = new_rg * level;
                    gain += (bus - gain) * 0.015;
                    if (bus - gain).abs() < 1e-5 { gain = bus; }
                    let wet = reference.next_frame();
                    // The intentional common RG smoothing applies equally to
                    // old queued and newly published frames. Their independent
                    // A return must retain exactly the same baked gain.
                    let expected = (wet.0 * 0.7 * gain / bus, wet.1 * 0.7 * gain / bus);
                    assert!((actual[0] - expected.0).abs() < 2e-6 && (actual[1] - expected.1).abs() < 2e-6,
                        "{strategy:?}: queued/new tail discontinuity at {elapsed}: {actual:?} vs {expected:?}");
                    elapsed += 1;
                    gain *= post_mix_level_at(initial_ln, elapsed, u64::from(SR)) / level;
                }
                let mut shadow = shared.post_tail_shadow.lock();
                let shadow = shadow.as_mut().unwrap();
                shadow.prune(shared.rendered_frames_total.load(Ordering::Acquire));
                assert!(shadow.tail_pcm.is_empty(), "consumed shadow must be trimmed");
            }
            assert!(post_tail.is_none() && reference.is_finished());
            engine.discard_pcm_and_boundaries();
            assert!(shared.post_tail_shadow.lock().is_none());
        }
    }

    #[test]
    fn automix_post_tail_preserves_continuity_under_low_replay_gain() {
        const SR: u32 = 8000;
        for strategy in [TransitionStrategy::SmartReverbFade, TransitionStrategy::SmartEchoFade] {
            // Also cover a legal scale above the removed upper limit.
            for (rg_db, level_db) in [(-24.0_f32, -6.0_f32), (24.0, 6.0)] {
                let fixture = TestEngine::new();
                let engine = &fixture.engine;
                let shared = &engine.shared;
                shared.out_sample_rate.store(SR, Ordering::Release);
                let (prod, cons) = HeapRb::new(74).split();
                *engine.prod_pcm.lock() = Some(prod);
                shared.cons_pcm.lock().pcm = Some(cons);
                shared.set_track_replay_gain(0, Some(ReplayGainInfo { track_gain_db: Some(rg_db), ..Default::default() }));
                engine.set_replay_gain("track".into(), 0.0, false);
                let b_rg = f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire));
                let level = 10.0_f32.powf(level_db / 20.0);
                assert!(b_rg * level < 0.1 || b_rg * level > 16.0);
                let (mut post_tail, mut reference, last) = post_tail_test_pair(strategy, level_db, 1.0);
                shared.mix_rg_gain_bits.store(0.7_f32.to_bits(), Ordering::Release);
                shared.mix_rg_override.store(true, Ordering::Release);
                shared.playing.store(true, Ordering::Release);
                shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &[last.0, last.1]);
                shared.enqueue_boundary_at(&mut shared.boundary_queue.lock(), 1, BoundaryKind::AutoMixEnd {
                    epoch: 0, level_match_linear: level, level_release_sec: 1.0, rendered_b_rg: b_rg / 0.7,
                }, &engine.event_tx);
                let mut render = StereoRenderState::new(SR);
                render.gain_cur = 0.7;
                render.mix_rg_was_overridden = true;
                let mut pending = ClockedPcm::default();
                pending.extend(vec![0.0; SR as usize * 3 * 2], 1.0);
                let cancel = AtomicBool::new(false);
                let mut frame_index = 0;
                let mut energy = 0.0_f64;
                while !pending.is_empty() {
                    publish_clocked_pcm(engine, 0, &mut pending, &cancel, 1.0, &mut post_tail);
                    let queued = engine.prod_pcm.lock().as_ref().unwrap().occupied_len();
                    let mut output = vec![0.0; queued];
                    render_and_collect_delayed_pcm(&mut render, &mut output, shared, &engine.event_tx);
                    for actual in output.chunks_exact(2) {
                        let wet = if frame_index == 0 { last } else { reference.next_frame() };
                        let expected = (wet.0 * 0.7, wet.1 * 0.7);
                        assert!((actual[0] - expected.0).abs() < 2e-6 && (actual[1] - expected.1).abs() < 2e-6,
                            "{strategy:?}: RG={rg_db} dB, level={level_db} dB, MixEnd frame {frame_index}: {actual:?} vs {expected:?}");
                        if frame_index == 1 { assert!((actual[0] - last.0 * 0.7).abs() < 0.02, "MixEnd tail step"); }
                        energy += f64::from(actual[0]).powi(2) + f64::from(actual[1]).powi(2);
                        frame_index += 1;
                    }
                }
                assert!(energy > 1e-10 && post_tail.is_none() && reference.is_finished());
            }
        }
    }

    #[test]
    fn automix_post_tail_drains_after_early_track_b_eof() {
        const SR: u32 = 8000;
        let mut rig = AutoMixRig::new_with_style(false, true, "auto", 90.0, 130.0);
        rig.ready();
        let mix_ms = rig.events.iter().find_map(|event| match event {
            AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Ready, strategy: Some(TransitionStrategy::SmartReverbFade), mix_duration_ms, .. } => *mix_duration_ms,
            _ => None,
        }).expect("spatial transition must be ready");
        // Leave only 50 ms of B beyond MixEnd; the cached analysis deliberately
        // keeps the original plan so this exercises the real early-EOF path.
        let b_path = rig.fixture.cache_dir.join("automix-b.wav");
        let b_frames = ((2050 + mix_ms) * u64::from(SR) / 1000) as usize;
        let mut wav = std::fs::read(&b_path).unwrap();
        let data_len = (b_frames * 4) as u32;
        wav.truncate(44 + data_len as usize);
        wav[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
        wav[40..44].copy_from_slice(&data_len.to_le_bytes());
        std::fs::write(&b_path, wav).unwrap();
        rig.fixture.engine.play().unwrap();
        let to_epoch = rig.to_epoch;
        rig.wait_for(|event| matches!(event, AudioInternalEvent::Ended { epoch } if *epoch == to_epoch));
        let shared = &rig.fixture.engine.shared;
        let shadow = shared.post_tail_shadow.lock();
        let shadow = shadow.as_ref().expect("tail must have been published after B EOF");
        let wet_frames = shadow.first_elapsed_frame + (shadow.tail_pcm.len() / 2) as u64;
        assert!(wet_frames > u64::from(SR) / 5, "B EOF truncated the return after {wet_frames} frames");
        assert!(wet_frames <= u64::from(SR) * 3, "wet drain must remain bounded");
        let end_frame = shadow.first_frame - shadow.first_elapsed_frame;
        assert!(shared.published_frames_total.load(Ordering::Acquire) - end_frame >= wet_frames);
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), shared.published_frames_total.load(Ordering::Acquire));
        assert!(shared.decode_eof.load(Ordering::Acquire));
        assert!(rig.last_output[rig.last_output.len() - 2..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn automix_post_tail_continues_past_mix_end_independently_and_clears_on_seek() {
        const SR: u32 = 8000;
        const A_RG: f32 = 0.7;
        const RAW_B: f32 = 0.03;
        for strategy in [TransitionStrategy::SmartReverbFade, TransitionStrategy::SmartEchoFade] {
            for (b_rg, level_db, release_sec, seek) in [(0.25_f32, -6.0_f32, 0.7, false), (2.0, 5.0, 1.3, false), (0.5, -3.0, 1.0, true)] {
                let fixture = TestEngine::new();
                let engine = &fixture.engine;
                let shared = &engine.shared;
                shared.out_sample_rate.store(SR, Ordering::Release);
                let from_epoch = engine.load("a.wav".into(), None, None, false);
                let to_epoch = engine.preload_next("b.wav".into(), None, None);
                engine.set_replay_gain("track".into(), 0.0, false);
                let a_info = ReplayGainInfo { track_gain_db: Some(20.0 * A_RG.log10()), ..Default::default() };
                let b_info = ReplayGainInfo { track_gain_db: Some(20.0 * b_rg.log10()), ..Default::default() };
                shared.set_track_replay_gain(from_epoch, Some(a_info.clone()));
                shared.remember_replay_gain(to_epoch, Some(b_info.clone()));
                // Thirty-seven frames force many partial publishes and a wrap.
                let (prod, cons) = HeapRb::new(74).split();
                *engine.prod_pcm.lock() = Some(prod);
                shared.cons_pcm.lock().pcm = Some(cons);
                let mut plan = AutoMixPlan::gapless(10.0);
                plan.strategy = strategy;
                plan.mix_duration_sec = 2.0;
                plan.b_level_match_db = level_db;
                plan.b_level_release_sec = release_sec;
                let mut mixer = AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0);
                let mut oracle = AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0);
                let mut last = (0.0, 0.0);
                for frame in 0..SR * 2 {
                    // Unpitched deterministic excitation; no media or device.
                    let x = if frame < SR * 2 - 160 { (((frame * 73) % 127) as f32 / 127.0 - 0.5) * 0.16 } else { 0.0 };
                    let p = frame as f64 / (SR * 2) as f64;
                    last = mixer.mix_frame(x, -x, 0.0, 0.0, p);
                    assert_eq!(last, oracle.mix_frame(x, -x, 0.0, 0.0, p));
                }
                let mut mix = DualDeckMix {
                    spec: StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch, ..Default::default() },
                    mixer, b_mixer: AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0),
                    b_relative_gain: b_rg / A_RG, plan: plan.clone(),
                    deck_b: test_seek_decoder(), deck_b_io: DeckIoCancel::new(to_epoch),
                    deck_b_pipeline: DspPipeline::new(SR, SR), deck_a_q: ClockedPcm::default(), a_loop_extender: None, deck_b_q: ClockedPcm::default(),
                    b_clock: SourceClock::new(2.0, SR), b_eof: false, b_duration_ms: 10_000,
                    a_replay_gain: Some(a_info), b_replay_gain: Some(b_info), effective_b_start_sec: 0.0, b_consumed_sec: 2.0,
                    total_frames: u64::from(SR * 2), handoff_frame: u64::from(SR), rendered_frames: u64::from(SR * 2),
                    last_a_rate: 1.0, last_b_rate: 1.0, pending: None,
                };
                let mut post_tail = mix.take_post_tail(engine);
                let mut reference = oracle.take_post_tail().unwrap();
                assert!(post_tail.is_some());
                assert!((post_tail.as_ref().unwrap().a_rg_baked - A_RG).abs() < 1e-6);
                shared.decode_epoch.store(to_epoch, Ordering::Release);
                shared.load_epoch.store(to_epoch, Ordering::Release);
                shared.rg_gain_bits.store(b_rg.to_bits(), Ordering::Release);
                shared.mix_rg_gain_bits.store(A_RG.to_bits(), Ordering::Release);
                shared.mix_rg_override.store(true, Ordering::Release);
                shared.playing.store(true, Ordering::Release);
                shared.loading.store(false, Ordering::Release);
                shared.enqueue_boundary_at(&mut shared.boundary_queue.lock(), 0, BoundaryKind::AutoMixEnd {
                    epoch: to_epoch, level_match_linear: plan.b_level_match_linear(),
                    level_release_sec: release_sec as f32, rendered_b_rg: b_rg / A_RG,
                }, &engine.event_tx);
                let mut render = StereoRenderState::new(SR);
                render.gain_cur = A_RG;
                render.mix_rg_was_overridden = true;
                let mut pending = ClockedPcm::default();
                pending.extend([RAW_B, -RAW_B].repeat(SR as usize * 3), 1.0);
                let cancel = AtomicBool::new(false);
                let mut frames = 0;
                let mut early_energy = 0.0_f64;
                let mut late_energy = 0.0_f64;
                let mut seeks_checked = false;
                while !pending.is_empty() {
                    let before = pending.len();
                    publish_clocked_pcm(engine, to_epoch, &mut pending, &cancel, 1.0, &mut post_tail);
                    let pushed = before - pending.len();
                    assert!(pushed > 0 && pushed <= 74);
                    let elapsed = post_tail.as_ref().map(|tail| tail.elapsed_frames);
                    // A full-ring retry must leave both the tail clock and all
                    // unsubmitted (still raw) samples untouched.
                    publish_clocked_pcm(engine, to_epoch, &mut pending, &cancel, 1.0, &mut post_tail);
                    assert_eq!(pending.len(), before - pushed);
                    assert_eq!(post_tail.as_ref().map(|tail| tail.elapsed_frames), elapsed);
                    assert!(pending.samples.iter().enumerate().all(|(i, sample)| *sample == if i % 2 == 0 { RAW_B } else { -RAW_B }));
                    let mut output = vec![0.0; pushed];
                    RENDER_HEAP_OPERATIONS.with(|count| count.set(0));
                    MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(true));
                    render.render_stereo_f32(&mut output, shared, &engine.event_tx);
                    MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(false));
                    assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
                    shared.flush_realtime_events(&engine.event_tx);
                    let latency = render.limiter.latency_frames() * 2;
                    let mut delayed = vec![0.0; output.len() + latency];
                    delayed[..output.len()].copy_from_slice(&output);
                    render.limiter.process_interleaved(&mut delayed[output.len()..]);
                    render.limiter_pending_frames = 0;
                    for actual in delayed[latency..].chunks_exact(2) {
                        let wet = if seeks_checked { (0.0, 0.0) } else { reference.next_frame() };
                        let level = if seeks_checked { 1.0 } else {
                            let t = (frames as f64 / (release_sec * f64::from(SR))).clamp(0.0, 1.0);
                            (plan.b_level_match_linear().ln() * (1.0 - (t * t * (3.0 - 2.0 * t)) as f32)).exp()
                        };
                        let b_scale = b_rg * level;
                        let expected = (RAW_B * b_scale + wet.0 * A_RG, -RAW_B * b_scale + wet.1 * A_RG);
                        assert!((actual[0] - expected.0).abs() < 2e-6 && (actual[1] - expected.1).abs() < 2e-6,
                            "{strategy:?}, B RG={b_rg}, level={level_db}, frame={frames}: {actual:?} vs {expected:?}");
                        if frames == 0 { assert!((actual[0] - RAW_B * b_scale - last.0 * A_RG).abs() < 0.02, "MixEnd step"); }
                        let energy = f64::from(actual[0] - RAW_B * b_scale).powi(2) + f64::from(actual[1] + RAW_B * b_scale).powi(2);
                        if frames < SR as usize / 2 { early_energy += energy; } else { late_energy += energy; }
                        frames += 1;
                    }
                    if seek && !seeks_checked && frames > 400 {
                        assert!(post_tail.is_some());
                        engine.seek(0.0);
                        let elapsed = post_tail.as_ref().unwrap().elapsed_frames;
                        publish_clocked_pcm(engine, to_epoch, &mut pending, &cancel, 1.0, &mut post_tail);
                        assert_eq!(post_tail.as_ref().unwrap().elapsed_frames, elapsed, "seek fences publication immediately");
                        let mut received_seek = false;
                        while let Ok(cmd) = fixture.rx.try_recv() {
                            PostMixTailState::handle_command(&mut post_tail, &cmd);
                            received_seek |= matches!(cmd, DecodeCmd::Seek { .. });
                        }
                        assert!(received_seek && post_tail.is_none());
                        // Successful seek flushes queued PCM before resuming.
                        engine.discard_pcm_and_boundaries();
                        render.sync_pcm_reset(shared);
                        render.gain_cur = b_rg;
                        shared.seeking.store(false, Ordering::Release);
                        seeks_checked = true;
                    }
                }
                assert!(post_tail.is_none());
                assert!(early_energy > 1e-10, "{strategy:?}: missing wet return");
                if seek { assert!(seeks_checked); } else {
                    assert!(reference.is_finished());
                    assert!(late_energy > 0.0 && late_energy < early_energy, "{strategy:?}: non-decaying wet return");
                }
            }
        }
        // The real session must drop both its unpublished return and the queued
        // wet PCM when seeking B back into its two-second silent introduction.
        let mut rig = AutoMixRig::new_with_style(false, true, "auto", 90.0, 130.0);
        rig.ready();
        assert!(rig.events.iter().any(|event| matches!(event, AudioInternalEvent::AutoMixState {
            phase: AutoMixPhase::Ready, strategy: Some(TransitionStrategy::SmartReverbFade), ..
        })));
        rig.fixture.engine.play().unwrap();
        rig.wait_for(|event| matches!(event, AudioInternalEvent::AutoMixTransition { .. }));
        rig.wait_for(|event| matches!(event, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        rig.fixture.engine.seek(0.0);
        let to_epoch = rig.to_epoch;
        rig.wait_for(|event| matches!(event, AudioInternalEvent::Progress { epoch, position_ms: 0, .. } if *epoch == to_epoch));
        for _ in 0..8 { rig.pump(); }
        assert!(rig.last_output.iter().all(|sample| sample.abs() < 1e-7), "outgoing wet return survived a real session seek");
    }

    struct AutoMixRig {
        fixture: TestEngine,
        render: StereoRenderState,
        events: Vec<AudioInternalEvent>,
        from_epoch: u64,
        to_epoch: u64,
        last_output: Vec<f32>,
    }

    impl AutoMixRig {
        fn new(same_album: bool, cached: bool) -> Self {
            Self::new_with_style(same_album, cached, "dj", 120.0, 124.0)
        }

        fn new_with_style(same_album: bool, cached: bool, style: &str, a_bpm: f32, b_bpm: f32) -> Self {
            let mut fixture = TestEngine::new();
            std::fs::create_dir_all(&fixture.cache_dir).unwrap();
            let a = fixture.cache_dir.join("automix-a.wav");
            let b = fixture.cache_dir.join("automix-b.wav");
            write_automix_wav(&a, f64::from(a_bpm), 0.0);
            write_automix_wav(&b, f64::from(b_bpm), 2.0);
            let a = a.to_string_lossy().into_owned();
            let b = b.to_string_lossy().into_owned();
            let engine = &fixture.engine;
            engine.shared.out_sample_rate.store(8000, Ordering::Release);
            engine.allocate_ring_buffer(8000);
            engine.set_automix(true, style.into(), true);
            if cached {
                engine.analysis_cache.insert(a.clone(), SegmentKind::Outro, cached_test_analysis(SegmentKind::Outro, a_bpm));
                engine.analysis_cache.insert(b.clone(), SegmentKind::Intro, cached_test_analysis(SegmentKind::Intro, b_bpm));
            }
            let from_epoch = engine.load(a, None, None, false);
            let to_epoch = engine.preload_next_with_meta(b, None, None, PreloadTrackMeta { same_album, duration_hint_ms: Some(50_000), ..Default::default() });
            fixture.start_decoder();
            Self { fixture, render: StereoRenderState::new(8000), events: Vec::new(), from_epoch, to_epoch, last_output: vec![0.0; 512] }
        }

        fn collect_events(&mut self) {
            self.fixture.engine.shared.flush_realtime_events(&self.fixture.engine.event_tx);
            while let Ok(event) = self.fixture.events.try_recv() { self.events.push(event); }
        }

        fn pump(&mut self) {
            let engine = &self.fixture.engine;
            let occupied = engine.prod_pcm.lock().as_ref().map_or(0, |p| p.occupied_len());
            if engine.shared.playing.load(Ordering::Acquire) && !engine.shared.loading.load(Ordering::Acquire)
                && (occupied >= self.last_output.len() || engine.shared.decode_eof.load(Ordering::Acquire)) {
                self.render.render_stereo_f32(&mut self.last_output, &engine.shared, &engine.event_tx);
                assert!(self.last_output.iter().all(|sample| sample.is_finite() && sample.abs() <= 1.0));
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            self.collect_events();
        }

        fn wait_for(&mut self, predicate: impl Fn(&AudioInternalEvent) -> bool) -> AudioInternalEvent {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                self.collect_events();
                if let Some(event) = self.events.iter().find(|event| predicate(event)) { return event.clone(); }
                assert!(Instant::now() < deadline, "audio event timeout; snapshot={:?}, events={:?}", self.fixture.engine.snapshot(), self.events);
                self.pump();
            }
        }

        fn ready(&mut self) {
            self.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Ready, .. }));
            self.wait_for(|e| matches!(e, AudioInternalEvent::CanPlay { .. }));
            assert!(!self.fixture.engine.shared.loading.load(Ordering::Acquire));
        }
    }

    #[test]
    fn automix_full_overlap_emits_state_transition_and_preserves_replay_gain_continuity() {
        // Exercise actual cancellable source analysis, planning, decoding and DSP,
        // even with fallback gapless disabled (AutoMix is independently enabled).
        let mut rig = AutoMixRig::new(false, false);
        rig.fixture.engine.set_gapless(false);
        rig.ready();
        let engine = Arc::clone(&rig.fixture.engine);
        engine.set_replay_gain("track".into(), 0.0, false);
        engine.shared.set_track_replay_gain(rig.from_epoch, Some(ReplayGainInfo { track_gain_db: Some(-6.020_6), ..Default::default() }));
        engine.play().unwrap();
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Mixing, .. }));
        assert!(engine.shared.mix_rg_override.load(Ordering::Acquire));
        // Mixing can be announced after the final A frame of a callback. The
        // first normalized mixed frame retains the same A gain envelope.
        let deadline = Instant::now() + Duration::from_secs(2);
        while !rig.render.mix_rg_was_overridden && Instant::now() < deadline { rig.pump(); }
        assert!((rig.render.gain_cur - 0.5).abs() < 0.001, "normalized mixing must retain A's RG without a second gain ramp: {}", rig.render.gain_cur);
        let transition = rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. }));
        assert!(matches!(transition, AudioInternalEvent::AutoMixTransition {
            from_epoch, to_epoch, duration_ms: 50_000, position_ms, effective_playback_rate,
        } if from_epoch == rig.from_epoch && to_epoch == rig.to_epoch && position_ms > 2000 && effective_playback_rate > 0.9 && effective_playback_rate < 1.1));
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        assert!(!engine.shared.mix_rg_override.load(Ordering::Acquire));
        assert_eq!(engine.shared.mix_effective_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert_eq!(engine.shared.rg_gain_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        let phases: Vec<_> = rig.events.iter().filter_map(|e| match e { AudioInternalEvent::AutoMixState { phase, .. } => Some(*phase), _ => None }).collect();
        assert_eq!(phases, [AutoMixPhase::Analyzing, AutoMixPhase::Ready, AutoMixPhase::Mixing, AutoMixPhase::Idle]);
        assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::GaplessTransition { .. } | AudioInternalEvent::Ended { .. } | AudioInternalEvent::Error { .. })));
    }

    #[test]
    fn automix_same_album_falls_back_to_gapless() {
        let mut rig = AutoMixRig::new(true, true);
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        rig.fixture.engine.play().unwrap();
        let event = rig.wait_for(|e| matches!(e, AudioInternalEvent::GaplessTransition { .. }));
        assert!(matches!(event, AudioInternalEvent::GaplessTransition { from_epoch, to_epoch, duration_ms: 50_000 }
            if from_epoch == rig.from_epoch && to_epoch == rig.to_epoch));
        assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. } | AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Mixing, .. })));
    }

    #[test]
    fn automix_seek_before_handoff_aborts_mix_and_seeks_track_a() {
        let mut rig = AutoMixRig::new(false, true);
        rig.ready();
        let engine = Arc::clone(&rig.fixture.engine);
        engine.play().unwrap();
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Mixing, .. }));
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), rig.from_epoch);
        engine.pause();
        let paused_position = engine.shared.position_us.load(Ordering::Acquire);
        rig.render.render_stereo_f32(&mut [0.0; 512], &engine.shared, &engine.event_tx);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), paused_position);
        assert!(engine.shared.mix_rg_override.load(Ordering::Acquire), "pause must not cancel the overlap");
        engine.play().unwrap();
        engine.seek(7.0);
        assert!(!engine.shared.mix_rg_override.load(Ordering::Acquire));
        assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), rig.from_epoch);
        assert!(engine.shared.boundary_queue.lock().is_empty());
        let from_epoch = rig.from_epoch;
        rig.wait_for(|e| matches!(e, AudioInternalEvent::Progress { epoch, position_ms: 7000, .. } if *epoch == from_epoch));
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), rig.from_epoch);
        assert!(!engine.shared.seeking.load(Ordering::Acquire));
        assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. })));
    }

    #[test]
    fn automix_seek_after_handoff_drops_track_a_and_seeks_track_b() {
        let mut rig = AutoMixRig::new(false, true);
        rig.ready();
        let engine = Arc::clone(&rig.fixture.engine);
        engine.play().unwrap();
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. }));
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), rig.to_epoch);
        assert!(engine.shared.mix_rg_override.load(Ordering::Acquire));
        engine.seek(9.0);
        assert!(!engine.shared.mix_rg_override.load(Ordering::Acquire));
        assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), rig.to_epoch);
        let to_epoch = rig.to_epoch;
        rig.wait_for(|e| matches!(e, AudioInternalEvent::Progress { epoch, position_ms: 9000, .. } if *epoch == to_epoch));
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), rig.to_epoch);
        assert_eq!(engine.shared.mix_effective_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert!(!engine.shared.seeking.load(Ordering::Acquire));
    }

    #[test]
    fn automix_clear_next_cancels_analysis_and_preserves_track_a() {
        let mut rig = AutoMixRig::new(false, false);
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Analyzing, .. }));
        let engine = Arc::clone(&rig.fixture.engine);
        let cancelled = Arc::clone(&engine.analysis_cancel.lock().0);
        engine.clear_next();
        assert!(cancelled.load(Ordering::Acquire));
        assert_eq!(engine.shared.next_preload_epoch.load(Ordering::Acquire), 0);
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), rig.from_epoch);
        assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), rig.from_epoch);
        assert!(!engine.shared.mix_rg_override.load(Ordering::Acquire));
        engine.play().unwrap();
        let ended = rig.wait_for(|e| matches!(e, AudioInternalEvent::Ended { .. }));
        assert!(matches!(ended, AudioInternalEvent::Ended { epoch } if epoch == rig.from_epoch));
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 50_000_000);
        assert_eq!(engine.shared.automix_phase.load(Ordering::Acquire), 0);
        assert!(rig.events.iter().any(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. })));
        assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. } | AudioInternalEvent::GaplessTransition { .. } | AudioInternalEvent::Error { .. })));
    }

    #[test]
    fn automix_clear_next_during_overlap_restores_the_audible_deck_through_eof() {
        for after_handoff in [false, true] {
            let mut rig = AutoMixRig::new(false, true);
            rig.ready();
            let engine = Arc::clone(&rig.fixture.engine);
            engine.play().unwrap();
            rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Mixing, .. }));
            if after_handoff { rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. })); }
            let audible = if after_handoff { rig.to_epoch } else { rig.from_epoch };
            engine.clear_next();
            assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), audible);
            assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), audible);
            assert!(!engine.shared.mix_rg_override.load(Ordering::Acquire));
            let ended = rig.wait_for(|e| matches!(e, AudioInternalEvent::Ended { .. }));
            assert!(matches!(ended, AudioInternalEvent::Ended { epoch } if epoch == audible));
            assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 50_000_000);
            assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::Error { .. })));
            if !after_handoff {
                assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::AutoMixTransition { .. })));
            }
        }
    }

    #[test]
    fn automix_back_to_back_transitions_keep_the_promoted_source_clock() {
        let mut rig = AutoMixRig::new(false, true);
        rig.ready();
        let engine = Arc::clone(&rig.fixture.engine);
        engine.play().unwrap();
        rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixState { phase: AutoMixPhase::Idle, .. }));
        engine.pause();
        let b = rig.fixture.cache_dir.join("automix-b.wav").to_string_lossy().into_owned();
        let c = rig.fixture.cache_dir.join("automix-a.wav").to_string_lossy().into_owned();
        engine.analysis_cache.insert(b, SegmentKind::Outro, cached_test_analysis(SegmentKind::Outro, 124.0));
        engine.analysis_cache.insert(c.clone(), SegmentKind::Intro, cached_test_analysis(SegmentKind::Intro, 120.0));
        let next_epoch = engine.preload_next_with_meta(c, None, None, PreloadTrackMeta { same_album: false, duration_hint_ms: Some(50_000), ..Default::default() });
        let deadline = Instant::now() + Duration::from_secs(5);
        while engine.shared.automix_phase.load(Ordering::Acquire) != 2 && Instant::now() < deadline { rig.pump(); }
        assert_eq!(engine.shared.automix_phase.load(Ordering::Acquire), 2);
        engine.play().unwrap();
        let transition = rig.wait_for(|e| matches!(e, AudioInternalEvent::AutoMixTransition { to_epoch, .. } if *to_epoch == next_epoch));
        assert!(matches!(transition, AudioInternalEvent::AutoMixTransition { from_epoch, to_epoch, position_ms, .. }
            if from_epoch == rig.to_epoch && to_epoch == next_epoch && position_ms > 2000));
        assert!(!rig.events.iter().any(|e| matches!(e, AudioInternalEvent::Ended { .. } | AudioInternalEvent::Error { .. })));
    }

    #[test]
    fn automix_ordered_boundaries_apply_replay_gain_once_and_commit_zero_frame_followers() {
        let mut fixture = TestEngine::new();
        let engine = Arc::clone(&fixture.engine);
        let shared = &engine.shared;
        let from_epoch = engine.load("a.wav".into(), None, None, false);
        let to_epoch = engine.preload_next("b.wav".into(), None, None);
        let a_rg = ReplayGainInfo { track_gain_db: Some(-6.020_6), ..Default::default() };
        let b_rg = ReplayGainInfo { track_gain_db: Some(-12.041_2), ..Default::default() };
        shared.set_track_replay_gain(from_epoch, Some(a_rg.clone()));
        shared.loading.store(false, Ordering::Release);
        shared.playing.store(true, Ordering::Release);
        shared.decode_epoch.store(to_epoch, Ordering::Release);
        let a_gain = ReplayGainConfig { mode: ReplayGainMode::Track, pre_amp_db: 0.0, prevent_clipping: false }.gain(Some(&a_rg));
        let b_gain = ReplayGainConfig { mode: ReplayGainMode::Track, pre_amp_db: 0.0, prevent_clipping: false }.gain(Some(&b_rg));
        {
            let mut producer = engine.prod_pcm.lock();
            let _consumer = shared.cons_pcm.lock();
            let mut boundaries = shared.boundary_queue.lock();
            shared.enqueue_boundary_at(&mut boundaries, 2, BoundaryKind::AutoMixStart {
                from_epoch, to_epoch, rg_gain: 1.0, strategy: TransitionStrategy::SmoothEnergyFade,
                mix_duration_ms: 1, from_bpm: None, to_bpm: None,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 4, BoundaryKind::AutoMixHandoff {
                from_epoch, to_epoch, next_duration_ms: 50_000, next_position_us: 3_000_000,
                next_rg_gain: 99.0, next_replay_gain: Some(b_rg), effective_playback_rate: 1.02,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 4, BoundaryKind::AutoMixRate {
                from_epoch, to_epoch, a_rate: 1.0, b_rate: 1.02,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 6, BoundaryKind::AutoMixEnd {
                epoch: to_epoch, level_match_linear: 1.0, level_release_sec: 0.0, rendered_b_rg: b_gain / a_gain,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 6, BoundaryKind::PlaybackRate { epoch: to_epoch, rate: 1.0 }, &engine.event_tx);
            let mut pcm = vec![0.2; 4];
            pcm.extend([0.2; 4]);
            pcm.extend([0.2 * b_gain / a_gain; 4]);
            pcm.extend([0.2; 4]);
            shared.push_pcm(producer.as_mut().unwrap(), &pcm);
        }
        engine.set_replay_gain("track".into(), 0.0, false);
        while fixture.events.try_recv().is_ok() {}
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = a_gain;
        let mut out = [0.0; 16];
        render_and_collect_delayed_pcm(&mut render, &mut out, shared, &engine.event_tx);
        for sample in &out[..8] { assert!((*sample - 0.2 * a_gain).abs() < 1e-6); }
        for sample in &out[8..] { assert!((*sample - 0.2 * b_gain).abs() < 1e-6); }
        assert!((render.gain_cur - b_gain).abs() < 1e-6);
        assert_eq!(render.clock_epoch, to_epoch);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
        assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), b_gain.to_bits());
        assert_eq!(shared.mix_effective_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert!(!shared.mix_rg_override.load(Ordering::Acquire));
        assert!(shared.boundary_queue.lock().is_empty());
    }

    #[test]
    fn automix_level_match_continuity_and_smooth_release_after_mix_end() {
        const SAMPLE_RATE: u32 = 8000;
        const MIX_FRAMES: usize = 64;
        const RAW: f32 = 0.25;
        const B_RG: f32 = 1.5;
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.out_sample_rate.store(SAMPLE_RATE, Ordering::Release);
        engine.allocate_ring_buffer(SAMPLE_RATE);
        let from_epoch = engine.load("level-a.wav".into(), None, None, false);
        let to_epoch = engine.preload_next("level-b.wav".into(), None, None);
        shared.loading.store(false, Ordering::Release);
        shared.playing.store(true, Ordering::Release);
        shared.decode_epoch.store(to_epoch, Ordering::Release);
        let mut plan = AutoMixPlan::gapless(50.0);
        plan.strategy = TransitionStrategy::SmoothEnergyFade;
        plan.b_level_match_db = -6.0;
        plan.b_level_release_sec = 2.0;
        let level = plan.b_level_match_linear();
        let release_frames = (plan.b_level_release_sec * SAMPLE_RATE as f64).round() as usize;
        let mut mixer = AutoMixTransitionMixer::new(SAMPLE_RATE, plan.clone(), 1.0, B_RG);
        let endpoint = mixer.mix_frame(0.0, 0.0, RAW, -RAW, 1.0);
        assert_eq!(endpoint, (RAW * (B_RG * level), -RAW * (B_RG * level)));
        let mut render = StereoRenderState::new(SAMPLE_RATE);
        render.gain_cur = 1.0;
        let latency = render.limiter.latency_frames();
        let mut pcm = [endpoint.0, endpoint.1].repeat(MIX_FRAMES);
        pcm.extend([RAW, -RAW].repeat(release_frames + latency + 64));
        {
            let mut producer = engine.prod_pcm.lock();
            let mut boundaries = shared.boundary_queue.lock();
            shared.enqueue_boundary_at(&mut boundaries, 0, BoundaryKind::AutoMixStart {
                from_epoch, to_epoch, rg_gain: 1.0, strategy: plan.strategy, mix_duration_ms: 8,
                from_bpm: None, to_bpm: None,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, (MIX_FRAMES / 2) as u64, BoundaryKind::AutoMixHandoff {
                from_epoch, to_epoch, next_duration_ms: 50_000, next_position_us: 0,
                next_rg_gain: B_RG, next_replay_gain: None, effective_playback_rate: 1.0,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, MIX_FRAMES as u64, BoundaryKind::AutoMixEnd {
                epoch: to_epoch, level_match_linear: level, level_release_sec: plan.b_level_release_sec as f32, rendered_b_rg: B_RG,
            }, &engine.event_tx);
            assert_eq!(shared.push_pcm(producer.as_mut().unwrap(), &pcm), pcm.len());
        }
        // A large callback also exercises the fixed-capacity scratch chunking.
        shared.spectrum_low_freq.store(true, Ordering::Release);
        let capacities = (render.pop_scratch.capacity(), render.tap_scratch.capacity());
        let mut output = vec![f32::NAN; pcm.len()];
        render.render_stereo_f32(&mut output, shared, &engine.event_tx);
        assert_eq!((render.pop_scratch.capacity(), render.tap_scratch.capacity()), capacities);
        assert!(output[..latency * 2].iter().all(|sample| *sample == 0.0));
        let audible = &output[latency * 2..];
        assert!(audible[..MIX_FRAMES * 2].chunks_exact(2).all(|frame| frame == [endpoint.0, endpoint.1]));
        let solo = &audible[MIX_FRAMES * 2..];
        assert_eq!(solo[0].to_bits(), endpoint.0.to_bits(), "first solo B sample must retain the exact mixed endpoint gain");
        assert_eq!(solo[1].to_bits(), endpoint.1.to_bits());
        for frame in 0..release_frames {
            let t = frame as f32 / release_frames as f32;
            let u = t * t * (3.0 - 2.0 * t);
            let expected_level = (level.ln() * (1.0 - u)).exp();
            let expected = RAW * B_RG * expected_level;
            assert!((solo[frame * 2] - expected).abs() < 1e-6, "release frame {frame}");
            assert_eq!(solo[frame * 2 + 1], -solo[frame * 2]);
        }
        let max_step = RAW * B_RG * level.ln().abs() * 1.5 / release_frames as f32 + 1e-6;
        assert!(solo.windows(3).step_by(2).all(|s| s[2] >= s[0] && s[2] - s[0] <= max_step));
        assert_eq!(solo[release_frames * 2], RAW * B_RG, "release must reach unity at the specified duration, without a second gain-ramp tail");
        assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
        assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
        assert_eq!(render.gain_cur, B_RG);
        assert_eq!(shared.post_mix_level_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert_eq!(shared.post_mix_release_frames.load(Ordering::Acquire), 0);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
        assert!(!shared.mix_rg_override.load(Ordering::Acquire));
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), (pcm.len() / 2) as u64);

        // Pause preserves render-owned release while clearing limiter delay;
        // a same-track seek/load/stop clears both render-owned and shared arms.
        render.start_level_match_release(level, 100);
        engine.pause();
        render.render_stereo_f32(&mut [0.0; 64], shared, &engine.event_tx);
        assert_eq!((render.level_match_cur, render.level_match_remaining), (level, 100));
        assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (level.ln(), 100));
        assert_eq!(render.limiter_pending_frames, 0);
        shared.post_mix_level_bits.store(level.to_bits(), Ordering::Release);
        shared.post_mix_release_frames.store(100, Ordering::Release);
        engine.seek(1.0);
        render.render_stereo_f32(&mut [0.0; 64], shared, &engine.event_tx);
        assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
        assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
        assert_eq!(shared.post_mix_level_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert_eq!(shared.post_mix_release_frames.load(Ordering::Acquire), 0);
        engine.load("level-c.wav".into(), None, None, false);
        engine.stop();
        assert_eq!(shared.post_mix_level_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert_eq!(shared.post_mix_release_frames.load(Ordering::Acquire), 0);
    }

    #[test]
    fn automix_level_release_uses_db_smoothstep_without_callback_heap_operations() {
        const SAMPLE_RATE: u32 = 8000;
        const RELEASE_FRAMES: usize = 1024;
        const RAW: f32 = 0.25;
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        shared.spectrum_low_freq.store(true, Ordering::Release);
        let initial_level = 10.0_f32.powf(-6.0 / 20.0);
        shared.post_mix_level_bits.store(initial_level.to_bits(), Ordering::Release);
        shared.post_mix_release_frames.store(RELEASE_FRAMES as u64, Ordering::Release);
        let mut render = StereoRenderState::new(SAMPLE_RATE);
        render.pcm_reset_seq = shared.pcm_reset_seq.load(Ordering::Acquire);
        render.mix_rg_was_overridden = true; // Exercise the callback's MixEnd arm.
        render.gain_cur = 1.0;
        let latency = render.limiter.latency_frames();
        let pcm = vec![RAW; (RELEASE_FRAMES + latency + 1) * 2];
        shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &pcm);
        let mut output = vec![f32::NAN; pcm.len()];
        let capacities = (render.pop_scratch.capacity(), render.tap_scratch.capacity());
        RENDER_HEAP_OPERATIONS.with(|count| count.set(0));
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(true));
        // Non-divisor callback sizes must not restart the release or shift its midpoint.
        for chunk in output.chunks_mut(73 * 2) {
            render.render_stereo_f32(chunk, shared, &engine.event_tx);
        }
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(false));
        assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
        assert_eq!((render.pop_scratch.capacity(), render.tap_scratch.capacity()), capacities);
        let solo = &output[latency * 2..];
        assert_eq!(solo[0].to_bits(), (RAW * initial_level).to_bits());
        let midpoint = solo[RELEASE_FRAMES] / RAW;
        assert!((midpoint - 10.0_f32.powf(-3.0 / 20.0)).abs() < 1e-6);
        assert!((midpoint - (initial_level + 1.0) * 0.5).abs() > 0.04);
        let db_at = |frame: usize| 20.0 * (solo[frame * 2] / RAW).log10();
        assert!((db_at(RELEASE_FRAMES / 2) + 3.0).abs() < 1e-5);
        let start_change = db_at(RELEASE_FRAMES / 16) - db_at(0);
        let middle_change = db_at(RELEASE_FRAMES * 9 / 16) - db_at(RELEASE_FRAMES / 2);
        let end_change = db_at(RELEASE_FRAMES) - db_at(RELEASE_FRAMES * 15 / 16);
        assert!(start_change > 0.0 && start_change < middle_change * 0.2);
        assert!(end_change > 0.0 && end_change < middle_change * 0.2);
        assert!((start_change - end_change).abs() < 1e-5, "dB-domain endpoints must ease symmetrically");
        assert!(solo.windows(3).step_by(2).all(|s| s[2] >= s[0] && s[0].is_finite()));
        assert_eq!(solo[RELEASE_FRAMES * 2], RAW);
        assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
        assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
        assert_eq!(render.gain_cur, 1.0);
    }

    #[test]
    fn automix_level_release_resets_degenerate_envelopes_and_new_mix_override() {
        let mut render = StereoRenderState::new(8000);
        for (initial, frames) in [(0.5, 0), (1.0, 100), (1.0 + f32::EPSILON, 100),
            (0.0, 100), (-0.5, 100), (f32::NAN, 100), (f32::INFINITY, 100)] {
            render.start_level_match_release(initial, frames);
            assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
            assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
        }
        for (total, remaining) in [(0, 1), (1, 0), (1, 1)] {
            render.start_level_match_release(0.5, 1);
            render.level_match_total_frames = total;
            render.level_match_remaining = remaining;
            render.gain_cur = 0.5;
            render.advance_level_match_release();
            assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
            assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
            assert_eq!(render.gain_cur, 1.0);
        }
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        shared.mix_rg_override.store(true, Ordering::Release);
        render.pcm_reset_seq = shared.pcm_reset_seq.load(Ordering::Acquire);
        render.start_level_match_release(0.5, 100);
        shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &[0.25; 2]);
        render.render_stereo_f32(&mut [0.0; 2], shared, &engine.event_tx);
        assert_eq!((render.level_match_cur, render.level_match_remaining), (1.0, 0));
        assert_eq!((render.level_match_start_ln, render.level_match_total_frames), (0.0, 0));
    }

    #[test]
    fn automix_pitch_bridge_applies_and_returns_to_unity_by_mix_end() {
        const SR: u32 = 8000;
        for cancel_midway in [false, true] {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let shared = &engine.shared;
            shared.out_sample_rate.store(SR, Ordering::Release);
            engine.allocate_ring_buffer(SR);
            std::fs::create_dir_all(&fixture.cache_dir).unwrap();
            let path = fixture.cache_dir.join("pitch-bridge.wav");
            write_automix_wav(&path, 120.0, 0.0);
            let src = path.to_string_lossy().into_owned();
            let for_epoch = engine.load(src.clone(), None, None, false);
            let next_epoch = engine.preload_next(src.clone(), None, None);
            let mut a = cached_test_analysis(SegmentKind::Outro, 120.0);
            let mut b = cached_test_analysis(SegmentKind::Intro, 120.0);
            a.chroma[0] = 1.0;
            b.chroma[11] = 1.0;
            a.camelot_key = crate::audio::automix_types::CamelotKey::new(8, true);
            b.camelot_key = crate::audio::automix_types::CamelotKey::new(1, true);
            let spec = StagedNextSpec {
                for_epoch, next_epoch, src, a_analysis: Some(a), b_analysis: Some(b),
                duration_a_sec: 42.0, duration_b_sec: 50.0, ..Default::default()
            };
            let plan = AutoMixPlan {
                strategy: TransitionStrategy::SmoothEnergyFade,
                a_mix_start_sec: 40.0, a_mix_end_sec: 42.0, mix_duration_sec: 2.0,
                b_pitch_shift_semitones: 1.0, handoff_ratio: 0.5,
                ..AutoMixPlan::gapless(42.0)
            };
            let cancel = AtomicBool::new(false);
            let mut mix = DualDeckMix::open(engine, &spec, plan, SR, SR, &cancel).unwrap();
            assert_eq!(mix.plan.b_pitch_shift_semitones, 1.0);
            assert_eq!(mix.deck_b_pipeline.pitch_override_semitones, 1.0, "prime B with its bridge pitch");
            assert!(!mix.deck_b_pipeline.scaler.is_bypass(), "unity tempo must still activate pitch DSP");
            let mut pipeline = DspPipeline::new(SR, SR);
            let mut active = test_pcm_decoder(SR, SR * 3, |_| 4096);
            assert!(active.seek(0.0));
            let io = DeckIoCancel::new(for_epoch);
            let mut clock = SourceClock::new(40.0, SR);
            let mut eof = false;
            shared.loading.store(false, Ordering::Release);
            shared.playing.store(true, Ordering::Release);
            let mut render = StereoRenderState::new(SR);
            let mut scratch = [0.0; 512];
            let mut saw_return = false;
            while mix.rendered_frames < mix.total_frames {
                let p = mix.rendered_frames as f64 / mix.total_frames as f64;
                mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &io).unwrap();
                assert_eq!(pipeline.pitch_override_semitones, 0.0, "A's pitch remains independent");
                assert_eq!(mix.deck_b_pipeline.pitch_override_semitones, mix.plan.deck_b_pitch_semitones_at(p));
                if p > mix.plan.b_pitch_hold_ratio && p < mix.plan.b_pitch_return_ratio {
                    saw_return = true;
                    assert!((0.0..1.0).contains(&mix.deck_b_pipeline.pitch_override_semitones));
                }
                if cancel_midway && p >= 0.68 {
                    engine.clear_pending_handoff_if(Some(next_epoch));
                    mix.restore_pending();
                    assert_eq!(mix.deck_b_pipeline.pitch_override_semitones, 0.0);
                    mix.deck_b_q.finish_tempo(&mut mix.deck_b_pipeline);
                    assert_eq!(mix.deck_b_pipeline.pitch_override_semitones, 0.0, "cancelled solo B must use natural pitch");
                    break;
                }
                let samples = mix.pending.as_ref().unwrap().out.len();
                assert!(mix.publish_block(engine, &cancel));
                render_and_collect_delayed_pcm(&mut render, &mut scratch[..samples], shared, &engine.event_tx);
            }
            assert!(saw_return);
            assert_eq!(mix.deck_b_pipeline.pitch_override_semitones, 0.0);
            if !cancel_midway {
                assert_eq!(mix.rendered_frames, mix.total_frames);
                assert_eq!(mix.plan.deck_b_pitch_semitones_at(1.0), 0.0);
            }

            let mut rebuilt = DspPipeline::new(SR, SR);
            rebuilt.set_pitch_override_semitones(1.0);
            rebuilt.handle_input_sample_rate(16000, engine);
            rebuilt.sync_params(engine);
            assert_eq!(rebuilt.pitch_override_semitones, 1.0);
            rebuilt.reset();
            assert_eq!(rebuilt.pitch_override_semitones, 0.0);
            for (requested, expected) in [(9.0, 2.0), (-9.0, -2.0), (f32::NAN, 0.0), (f32::INFINITY, 0.0)] {
                rebuilt.set_pitch_override_semitones(requested);
                assert_eq!(rebuilt.pitch_override_semitones, expected);
            }
        }
    }

    #[test]
    fn automix_deck_a_loop_extension_splices_repeats_seamlessly_and_completes_overlap() {
        const SR: u32 = 8000;
        for (seed_first_packet, early_eof, slow_a) in [(false, false, false), (true, false, false), (false, true, false), (true, false, true)] {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let shared = &engine.shared;
            shared.out_sample_rate.store(SR, Ordering::Release);
            engine.allocate_ring_buffer(SR);
            std::fs::create_dir_all(&fixture.cache_dir).unwrap();
            let path = fixture.cache_dir.join("loop-extension-b.wav");
            write_automix_wav(&path, 120.0, 0.0);
            let src = path.to_string_lossy().into_owned();
            let for_epoch = engine.load("short-outro.wav".into(), None, None, false);
            let next_epoch = engine.preload_next(src.clone(), None, None);
            let spec = StagedNextSpec { for_epoch, next_epoch, src, ..Default::default() };
            let ext = LoopExtensionPlan { loop_start_sec: 40.0, loop_end_sec: 42.0, repeat_count: 2, crossfade_ms: 16.0 };
            let mut plan = AutoMixPlan {
                strategy: TransitionStrategy::SmoothEnergyFade,
                a_mix_start_sec: 40.0, a_mix_end_sec: 42.0, mix_duration_sec: 6.0,
                handoff_ratio: 0.5, a_loop_extension: Some(ext), ..AutoMixPlan::gapless(42.0)
            };
            if slow_a {
                plan.b_start_tempo_ratio = 1.04;
                plan.mix_duration_sec = 7.0;
                plan = revalidate_mix_window(&plan, 40.0, 0, SR, 42.0, None).unwrap();
                assert!(plan.mix_duration_sec > 6.0, "a slowing deck must retain its full source window");
            }
            let cancel = AtomicBool::new(false);
            let mut mix = DualDeckMix::open(engine, &spec, plan, SR, SR, &cancel).unwrap();
            assert_eq!(mix.plan.a_loop_extension, Some(ext));
            let source_frames = if early_eof { SR * 3 / 2 } else { SR * 2 };
            // A slow PCM ramp has a deliberate 0.125 full-scale wrap step.
            // Testing premix A makes the seam audible even under its exit fade.
            let mut active = test_pcm_decoder(SR, source_frames, |frame| 4096 + (frame * 4096 / (SR * 2)) as i16);
            assert!(active.seek(0.0));
            let io = DeckIoCancel::new(for_epoch);
            let mut pipeline = DspPipeline::new(SR, SR);
            pipeline.sync_params(engine);
            let mut clock = SourceClock::new(40.0, SR);
            let mut eof = false;
            let pre_frames = (SR as f64 * 0.016).round() as usize;
            let mut pre_roll: Vec<_> = (0..pre_frames).flat_map(|frame| {
                let value = (4096.0 - (pre_frames - frame) as f32 * 4096.0 / (SR * 2) as f32) / 32768.0;
                [value, value]
            }).collect();
            mix.a_loop_extender.as_mut().unwrap().capture_chunk(
                &mut pre_roll, &SourceClock::new(40.0 - pre_frames as f64 / f64::from(SR), SR), SR, true,
            ).unwrap();
            pipeline.process_chunk(&mut pre_roll);
            if seed_first_packet {
                let mut raw = Vec::new();
                assert!(matches!(active.next_stereo_chunk(&mut raw, &cancel), DecoderRead::Samples { sample_rate: SR, .. }));
                mix.a_loop_extender.as_mut().unwrap().capture_chunk(&mut raw, &clock, SR, true).unwrap();
                clock.record(raw.len(), SR);
                mix.deck_a_q.extend(pipeline.process_chunk(&mut raw), 1.0);
            }
            shared.loading.store(false, Ordering::Release);
            shared.playing.store(true, Ordering::Release);
            let mut render = StereoRenderState::new(SR);
            let mut scratch = [0.0; 512];
            let mut a_pcm = Vec::new();
            while mix.rendered_frames < mix.total_frames {
                mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &io)
                    .expect("OLA frame consumption must not starve the validated extended overlap");
                let block = mix.pending.as_ref().unwrap();
                a_pcm.extend(block.a.samples.iter().copied());
                let samples = block.out.len();
                assert!(mix.publish_block(engine, &cancel));
                // This helper measures alloc/realloc/dealloc inside the real callback.
                render_and_collect_delayed_pcm(&mut render, &mut scratch[..samples], shared, &engine.event_tx);
            }
            assert_eq!(mix.rendered_frames, mix.total_frames);
            assert_eq!(a_pcm.len(), mix.total_frames as usize * 2);
            if !slow_a { assert_eq!(mix.total_frames, u64::from(SR * 6)); }
            assert!(clock.seconds() <= ext.loop_end_sec);
            let extender = mix.a_loop_extender.as_ref().unwrap();
            if !slow_a { assert!(extender.done); }
            assert_eq!(extender.slice.len(), source_frames as usize * 2);
            assert!(extender.slice.capacity() <= SR as usize * 8 * 2);
            assert!(a_pcm.iter().all(|sample| sample.is_finite()));
            if !slow_a { assert!(a_pcm.iter().all(|sample| *sample > 0.12)); }
            let max_step = a_pcm.chunks_exact(2).map(|frame| frame[0]).collect::<Vec<_>>()
                .windows(2).map(|frame| (frame[1] - frame[0]).abs()).fold(0.0_f32, f32::max);
            assert!(max_step < if slow_a { 0.05 } else { 0.01 }, "loop wrap clicked: {max_step}");
            assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
        }
        assert!(DeckALoopExtender::new(LoopExtensionPlan {
            loop_start_sec: 0.0, loop_end_sec: 8.01, repeat_count: 2, crossfade_ms: 16.0,
        }).is_none(), "reject oversized capture without allocating");
    }

    #[test]
    fn automix_deck_a_pre_roll_preserves_exact_period_and_final_dry_tail() {
        const SR: u32 = 48000;
        let plan = LoopExtensionPlan { loop_start_sec: 1.0, loop_end_sec: 3.0, repeat_count: 2, crossfade_ms: 16.0 };
        let mut ext = DeckALoopExtender::new(plan).unwrap();
        ext.configure(SR).unwrap();
        let (length, xfade, suffix) = ((SR * 2) as usize, ext.xfade_frames, 911);
        let source: Vec<_> = (0..xfade + length + suffix).flat_map(|frame| {
            let value = 0.1 + frame as f32 * 0.000_001;
            [value, -value]
        }).collect();
        let mut first = source.clone();
        ext.capture_chunk(&mut first, &SourceClock::new(1.0 - xfade as f64 / f64::from(SR), SR), SR, false).unwrap();
        assert_eq!(ext.pre_roll, source[..xfade * 2]);
        assert_eq!(ext.tail_suffix, source[(xfade + length) * 2..]);
        let mut output = first;
        let mut block = Vec::new();
        while !ext.done {
            ext.render_repeats(&mut block, 1152);
            output.extend_from_slice(&block);
        }
        output.extend(ext.cancellation_tail());
        assert_eq!(output.len() / 2, xfade + length * 3 + suffix);
        for repeat in 1..=2 {
            let at = xfade + repeat * length;
            assert_eq!(output[at * 2..at * 2 + 2], source[xfade * 2..xfade * 2 + 2], "wrap must land on exact L-frame grid");
            assert_eq!(output[(at - 1) * 2..at * 2], source[(xfade - 1) * 2..xfade * 2]);
        }
        let final_tail = xfade + length * 3 - xfade;
        assert_eq!(output[final_tail * 2..], source[length * 2..], "last repeat must exit dry into the exact suffix");
        let step = output.chunks_exact(2).map(|frame| frame[0]).collect::<Vec<_>>()
            .windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0_f32, f32::max);
        assert!(step < 0.001, "pre-roll join clicked: {step}");
    }

    fn run_loop_frame_budget_regression(source_sr: u32, out_sr: u32, a_end_rate: f64) -> u64 {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.out_sample_rate.store(out_sr, Ordering::Release);
        engine.allocate_ring_buffer(out_sr);
        std::fs::create_dir_all(&fixture.cache_dir).unwrap();
        let path = fixture.cache_dir.join("quantized-loop-b.wav");
        write_automix_wav(&path, 120.0, 0.0);
        let src = path.to_string_lossy().into_owned();
        let for_epoch = engine.load("quantized-loop-a.wav".into(), None, None, false);
        let next_epoch = engine.preload_next(src.clone(), None, None);
        let spec = StagedNextSpec { for_epoch, next_epoch, src, ..Default::default() };
        let ext = LoopExtensionPlan {
            loop_start_sec: 235.8871655328798, loop_end_sec: 237.9073015873016,
            repeat_count: 2, crossfade_ms: 16.0,
        };
        let mut plan = AutoMixPlan {
            strategy: TransitionStrategy::SmoothEnergyFade, a_mix_start_sec: 233.86702947845805,
            a_mix_end_sec: ext.loop_end_sec, a_end_tempo_ratio: a_end_rate,
            handoff_ratio: 0.5, a_loop_extension: Some(ext), ..AutoMixPlan::gapless(ext.loop_end_sec)
        };
        let mean_rate = (0..64).map(|i| plan.deck_a_tempo_at((i as f64 + 0.5) / 64.0)).sum::<f64>() / 64.0;
        plan.mix_duration_sec = (plan.a_mix_end_sec - plan.a_mix_start_sec + ext.extra_duration_sec()) / mean_rate;
        let source_start = (plan.a_mix_start_sec * f64::from(source_sr)).round() as u64;
        let source_end = (plan.a_mix_end_sec * f64::from(source_sr)).round() as u64;
        let source_frames = (source_end - source_start) as u32;
        let cancel = AtomicBool::new(false);
        let mut mix = DualDeckMix::open(engine, &spec, plan, out_sr, source_sr, &cancel).unwrap();
        let mut active = test_pcm_decoder(source_sr, source_frames + source_sr / 20, |frame| 4096 + (frame * 2048 / source_frames) as i16);
        assert!(active.seek(0.0));
        let io = DeckIoCancel::new(for_epoch);
        let mut pipeline = DspPipeline::new(source_sr, out_sr);
        let mut clock = SourceClock::new(source_start as f64 / f64::from(source_sr), source_sr);
        let mut eof = false;
        engine.shared.loading.store(false, Ordering::Release);
        engine.shared.playing.store(true, Ordering::Release);
        let mut render = StereoRenderState::new(out_sr);
        let mut scratch = vec![0.0; (out_sr as usize / 50).max(256) * 2];
        while mix.rendered_frames < mix.total_frames {
            mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &io)
                .expect("quantized source budget must complete every output frame");
            let samples = mix.pending.as_ref().unwrap().out.len();
            assert!(mix.publish_block(engine, &cancel));
            render_and_collect_delayed_pcm(&mut render, &mut scratch[..samples], &engine.shared, &engine.event_tx);
        }
        assert_eq!(mix.rendered_frames, mix.total_frames);
        let capture = mix.a_loop_extender.as_ref().unwrap();
        assert!(capture.has_pre_roll());
        assert_eq!(capture.slice.len() / 2, (capture.end_frame - capture.start_frame) as usize);
        if a_end_rate == 1.0 {
            let supply = source_frames as u64 + (capture.end_frame - capture.start_frame) * 2;
            assert_eq!(mix.total_frames, supply * u64::from(out_sr) / u64::from(source_sr));
            assert!(capture.done);
        }
        assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
        mix.total_frames
    }

    #[test]
    fn automix_loop_output_budget_is_bounded_by_integer_source_frames() {
        let ext = LoopExtensionPlan {
            loop_start_sec: 235.8871655328798, loop_end_sec: 237.9073015873016,
            repeat_count: 2, crossfade_ms: 16.0,
        };
        let plan = AutoMixPlan { a_mix_start_sec: 233.86702947845805, a_mix_end_sec: ext.loop_end_sec,
            mix_duration_sec: ext.loop_end_sec - 233.86702947845805 + ext.extra_duration_sec(),
            a_loop_extension: Some(ext), ..AutoMixPlan::gapless(ext.loop_end_sec) };
        assert_eq!((plan.mix_duration_sec * 48000.0).round() as u64, 387_866, "original floating-point overrun");
        assert_eq!(quantized_loop_mix_frames(&plan, 48000, 48000), 387_865);
        for (source_sr, out_sr) in [(44100, 48000), (48000, 44100), (48000, 48000)] {
            let frame_at = |sec: f64| (sec * f64::from(source_sr)).round() as u64;
            let supply = frame_at(plan.a_mix_end_sec) - frame_at(plan.a_mix_start_sec)
                + 2 * (frame_at(ext.loop_end_sec) - frame_at(ext.loop_start_sec));
            let output = quantized_loop_mix_frames(&plan, source_sr, out_sr);
            assert!(u128::from(output) * u128::from(source_sr) <= u128::from(supply) * u128::from(out_sr));
        }
    }

    #[test]
    fn automix_deck_a_loop_48k_fractional_source_budget_completes_total_frames() {
        assert_eq!(run_loop_frame_budget_regression(48000, 48000, 1.0), 387_865);
    }

    #[test]
    fn automix_deck_a_loop_resampled_and_tempo_budgets_complete_total_frames() {
        for (source_sr, rate) in [(44100, 1.0), (44100, 0.96), (44100, 1.04), (48000, 0.96), (48000, 1.04)] {
            assert!(run_loop_frame_budget_regression(source_sr, 48000, rate) > 300_000);
        }
    }

    #[test]
    fn automix_loop_cancellation_bridge_has_bounded_continuous_endpoints() {
        const SR: u32 = 8000;
        const LENGTH: usize = 16000;
        for repeat in 1..=2 {
            for cursor in [0, 1, 127, LENGTH / 5, LENGTH - 129, LENGTH - 128, LENGTH - 127, LENGTH - 2, LENGTH - 1] {
                let mut ext = DeckALoopExtender::new(LoopExtensionPlan {
                    loop_start_sec: 1.0, loop_end_sec: 3.0, repeat_count: 2, crossfade_ms: 16.0,
                }).unwrap();
                let mut raw: Vec<_> = (0..128 + LENGTH + 311).flat_map(|frame| {
                    let sample = 0.1 + frame as f32 * 0.000_001;
                    [sample, sample]
                }).collect();
                ext.capture_chunk(&mut raw, &SourceClock::new(0.984, SR), SR, false).unwrap();
                ext.render_repeats(&mut raw, 128 + (repeat - 1) * LENGTH + cursor);
                assert_eq!(ext.replay_cursor, cursor);
                let previous = raw[raw.len() - 2];
                let next = ext.replay_frame(cursor, ext.replay_frames_left > LENGTH - cursor);
                let suffix = ext.tail_suffix.clone();
                let dry_end = ext.slice[LENGTH * 2 - 2];
                let exit = ext.cancellation_tail();
                let bridge = exit.len() - suffix.len();
                assert!(bridge <= 128 * 2);
                assert_eq!(exit[..2], next);
                assert_eq!(exit[bridge - 2], dry_end);
                assert_eq!(exit[bridge..], suffix);
                let step = std::iter::once(previous).chain(exit.chunks_exact(2).map(|frame| frame[0])).collect::<Vec<_>>()
                    .windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0_f32, f32::max);
                assert!(step < 0.01, "repeat {repeat}, cursor {cursor}: exit step {step}");
            }
        }
    }

    #[test]
    fn automix_clear_next_mid_loop_replay_smoothly_restores_suffix_and_decoder() {
        const SR: u32 = 8000;
        const LENGTH: usize = 16000;
        for (repeat, cursor) in [(1, LENGTH / 5), (2, LENGTH / 5), (1, LENGTH - 64), (2, LENGTH - 64)] {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            engine.shared.out_sample_rate.store(SR, Ordering::Release);
            std::fs::create_dir_all(&fixture.cache_dir).unwrap();
            let path = fixture.cache_dir.join("cancel-loop-b.wav");
            write_automix_wav(&path, 120.0, 0.0);
            let src = path.to_string_lossy().into_owned();
            let for_epoch = engine.load("cancel-loop-a.wav".into(), None, None, false);
            let next_epoch = engine.preload_next(src.clone(), None, None);
            let spec = StagedNextSpec { for_epoch, next_epoch, src, ..Default::default() };
            let ext_plan = LoopExtensionPlan { loop_start_sec: 1.0, loop_end_sec: 3.0, repeat_count: 2, crossfade_ms: 16.0 };
            let plan = AutoMixPlan { strategy: TransitionStrategy::SmoothEnergyFade, a_mix_start_sec: 1.0,
                a_mix_end_sec: 3.0, mix_duration_sec: 6.0, handoff_ratio: 0.75, a_loop_extension: Some(ext_plan),
                ..AutoMixPlan::gapless(3.0) };
            let cancel = AtomicBool::new(false);
            let mut mix = DualDeckMix::open(engine, &spec, plan, SR, SR, &cancel).unwrap();
            let mut ext = mix.a_loop_extender.take().unwrap();
            let mut pre_roll = vec![0.125; 128 * 2];
            ext.capture_chunk(&mut pre_roll, &SourceClock::new(0.984, SR), SR, true).unwrap();
            let sample_at = |frame: u32| 4096 + (frame / 4) as i16;
            let mut decoder = test_pcm_decoder(SR, (LENGTH + 4000) as u32, sample_at);
            assert!(decoder.seek(0.0));
            let mut clock = SourceClock::new(1.0, SR);
            let mut raw = Vec::new();
            while !ext.replaying {
                assert!(matches!(decoder.next_stereo_chunk(&mut raw, &cancel), DecoderRead::Samples { sample_rate: SR, .. }));
                let samples = raw.len();
                ext.capture_chunk(&mut raw, &clock, SR, false).unwrap();
                clock.record(samples, SR);
            }
            let suffix = ext.tail_suffix.clone();
            assert!(!suffix.is_empty(), "fixture must straddle loop_end");
            ext.render_repeats(&mut raw, ext.xfade_frames + (repeat - 1) * LENGTH + cursor);
            assert_eq!(ext.replay_cursor, cursor);
            let previous = *raw.last().unwrap();
            let wrapping = ext.replay_frames_left > LENGTH - cursor;
            let next = ext.replay_frame(cursor, wrapping);
            let exit_frames = if !wrapping && LENGTH - cursor <= ext.xfade_frames { LENGTH - cursor } else { ext.xfade_frames };
            mix.a_loop_extender = Some(ext);
            assert_eq!(engine.clear_next(), for_epoch);
            mix.restore_pending();
            let mut pipeline = DspPipeline::new(SR, SR);
            pipeline.sync_params(engine);
            mix.restore_a_loop_tail(&mut pipeline);
            let restored: Vec<_> = mix.deck_a_q.samples.iter().copied().collect();
            assert_eq!(restored.len() / 2, exit_frames + suffix.len() / 2);
            assert_eq!(restored[..2], next);
            assert_eq!(restored[exit_frames * 2..], suffix);
            assert_eq!(restored[exit_frames * 2 - 2], f32::from(sample_at(LENGTH as u32 - 1)) / 32768.0);
            let decoded_frames = clock.decoded_source_frames as u32;
            assert!(matches!(decoder.next_stereo_chunk(&mut raw, &cancel), DecoderRead::Samples { sample_rate: SR, .. }));
            assert_eq!(raw[0], f32::from(sample_at(decoded_frames)) / 32768.0, "resume after every retained suffix frame");
            let mut joined = vec![previous, previous];
            joined.extend_from_slice(&restored);
            joined.extend(pipeline.process_chunk(&mut raw));
            let step = joined.chunks_exact(2).map(|frame| frame[0]).collect::<Vec<_>>()
                .windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0_f32, f32::max);
            assert!(step < 0.01, "repeat {repeat}, cursor {cursor}: cancellation clicked by {step}");
            assert!(exit_frames <= SR as usize * 16 / 1000);
        }
    }

    #[test]
    fn automix_44100_to_48000_loop_entry_1152_frame_seed_retains_and_executes_loop() {
        const SOURCE_SR: u32 = 44100;
        const OUT_SR: u32 = 48000;
        const PACKET: usize = 1152;
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.out_sample_rate.store(OUT_SR, Ordering::Release);
        engine.allocate_ring_buffer(OUT_SR);
        engine.automix_config.lock().enabled = true;
        std::fs::create_dir_all(&fixture.cache_dir).unwrap();
        let path = fixture.cache_dir.join("resampled-loop-b.wav");
        write_automix_wav(&path, 120.0, 0.0);
        let src = path.to_string_lossy().into_owned();
        let for_epoch = engine.load("resampled-loop-a.wav".into(), None, None, false);
        let next_epoch = engine.preload_next(src.clone(), None, None);
        let ext_plan = LoopExtensionPlan { loop_start_sec: 236.0, loop_end_sec: 238.0, repeat_count: 2, crossfade_ms: 16.0 };
        let plan = AutoMixPlan { strategy: TransitionStrategy::SmoothEnergyFade, a_mix_start_sec: 236.0,
            a_mix_end_sec: 238.0, mix_duration_sec: 6.0, handoff_ratio: 0.5, a_loop_extension: Some(ext_plan),
            ..AutoMixPlan::gapless(238.0) };
        let spec = StagedNextSpec { for_epoch, next_epoch, src, plan: Some(plan.clone()), duration_a_sec: 240.0, ..Default::default() };
        let mut pipeline = DspPipeline::new(SOURCE_SR, OUT_SR);
        pipeline.sync_params(engine);
        let mut clock = SourceClock::new(235.0, SOURCE_SR);
        let mut seed = DeckALoopExtender::new(ext_plan).unwrap();
        let mut entry = Vec::new();
        for packet in 0..64 {
            let mut raw: Vec<_> = (0..PACKET).flat_map(|frame| {
                let value = f32::from(4096 + ((packet * PACKET + frame) / 32) as i16) / 32768.0;
                [value, value]
            }).collect();
            let pcm_start = clock.seconds() - pipeline.buffered_source_sec();
            seed.capture_chunk(&mut raw, &clock, SOURCE_SR, true).unwrap();
            clock.record(raw.len(), SOURCE_SR);
            let mut pcm = pipeline.process_chunk(&mut raw);
            if pcm_start + (pcm.len() / 2) as f64 / f64::from(OUT_SR) >= 236.0 {
                let split = ((236.0 - pcm_start) * f64::from(OUT_SR)).round() as usize;
                entry = pcm.split_off(split * 2);
                break;
            }
        }
        assert!(!entry.is_empty());
        assert!(seed.has_pre_roll());
        assert_eq!(seed.pre_roll.len() / 2, 706);
        assert!(pipeline.buffered_source_sec() > 0.0);
        let rough_start = first_unpublished_a_sec(clock.seconds(), entry.len() / 2, OUT_SR);
        assert!(rough_start > 236.0, "reproduce Rubato's unpublished source backlog");
        assert!(revalidate_mix_window(&plan, clock.seconds(), entry.len() / 2, OUT_SR, 240.0, None)
            .is_none_or(|revalidated| revalidated.a_loop_extension.is_none()));
        assert_eq!(revalidate_mix_window(&plan, clock.seconds(), entry.len() / 2, OUT_SR, 240.0, Some(&seed)).unwrap().a_loop_extension, Some(ext_plan));
        let output_end = clock.seconds() - pipeline.buffered_source_sec();
        let StagedMixWindow::Start(adjusted) = staged_mix_window(engine, &spec, output_end, entry.len() / 2, OUT_SR, Some(&seed)) else {
            panic!("the captured 236-second loop must stay executable");
        };
        assert!((adjusted.a_mix_start_sec - 236.0).abs() < 1e-10);
        assert_eq!(adjusted.a_loop_extension, Some(ext_plan));
        let cancel = AtomicBool::new(false);
        let mut mix = DualDeckMix::open(engine, &spec, adjusted, OUT_SR, SOURCE_SR, &cancel).unwrap();
        mix.a_loop_extender = Some(seed);
        mix.deck_a_q.extend(entry, 1.0);
        let offset = clock.decoded_source_frames as u32;
        let remaining = SOURCE_SR * 3 - offset;
        let mut active = test_pcm_decoder(SOURCE_SR, remaining + SOURCE_SR / 10, |frame| 4096 + ((offset + frame) / 32) as i16);
        assert!(active.seek(0.0));
        let io = DeckIoCancel::new(for_epoch);
        let mut eof = false;
        engine.shared.loading.store(false, Ordering::Release);
        engine.shared.playing.store(true, Ordering::Release);
        let mut render = StereoRenderState::new(OUT_SR);
        let mut scratch = vec![0.0; (OUT_SR as usize / 50) * 2];
        while mix.rendered_frames < mix.total_frames {
            mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &io).unwrap();
            let samples = mix.pending.as_ref().unwrap().out.len();
            assert!(mix.publish_block(engine, &cancel));
            render_and_collect_delayed_pcm(&mut render, &mut scratch[..samples], &engine.shared, &engine.event_tx);
        }
        assert_eq!(mix.total_frames, 288_000);
        assert_eq!(mix.rendered_frames, 288_000);
        let capture = mix.a_loop_extender.as_ref().unwrap();
        assert_eq!(capture.slice.len() / 2, 88_200);
        assert!(capture.done);
        assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
    }

    #[test]
    fn automix_deck_a_loop_without_pre_roll_is_only_allowed_at_source_origin() {
        const SR: u32 = 8000;
        let mut ext = DeckALoopExtender::new(LoopExtensionPlan {
            loop_start_sec: 1.0, loop_end_sec: 2.0, repeat_count: 2, crossfade_ms: 16.0,
        }).unwrap();
        assert!(ext.capture_chunk(&mut vec![0.1; 1152 * 2], &SourceClock::new(1.0, SR), SR, true).is_err());
        let mut origin = DeckALoopExtender::new(LoopExtensionPlan {
            loop_start_sec: 0.0, loop_end_sec: 1.0, repeat_count: 2, crossfade_ms: 16.0,
        }).unwrap();
        let mut source = vec![0.1; SR as usize * 2];
        origin.capture_chunk(&mut source, &SourceClock::new(0.0, SR), SR, false).unwrap();
        let mut count = source.len() / 2;
        while !origin.done {
            origin.render_repeats(&mut source, 1152);
            count += source.len() / 2;
        }
        assert_eq!(count, SR as usize * 3);
    }

    #[test]
    fn automix_late_window_past_loop_start_drops_loop_extension() {
        let plan = AutoMixPlan {
            strategy: TransitionStrategy::SmoothEnergyFade, a_mix_start_sec: 90.0,
            a_mix_end_sec: 100.0, mix_duration_sec: 22.0, handoff_ratio: 0.5,
            a_loop_extension: Some(LoopExtensionPlan {
                loop_start_sec: 94.0, loop_end_sec: 100.0, repeat_count: 2, crossfade_ms: 16.0,
            }), ..AutoMixPlan::gapless(100.0)
        };
        let early = revalidate_mix_window(&plan, 90.0, 0, 8000, 100.0, None).unwrap();
        assert_eq!(early.a_loop_extension, plan.a_loop_extension);
        assert_eq!(early.mix_duration_sec, 22.0);
        let on_start = revalidate_mix_window(&plan, 94.0, 0, 8000, 100.0, None).unwrap();
        assert!(on_start.a_loop_extension.is_some());
        assert!((on_start.mix_duration_sec - 18.0).abs() < 1e-8);
        let late = revalidate_mix_window(&plan, 96.0, 0, 8000, 100.0, None).unwrap();
        assert!(late.a_loop_extension.is_none());
        assert_eq!((late.a_mix_start_sec, late.a_mix_end_sec, late.mix_duration_sec), (96.0, 100.0, 4.0));
        assert!(revalidate_mix_window(&plan, 99.0, 0, 8000, 100.0, None).is_none());
        assert!(revalidate_mix_window(&plan, 101.0, 0, 8000, 100.0, None).is_none());
    }

    #[test]
    fn automix_post_mix_glide_smoothly_returns_deck_b_to_unity_without_stalling() {
        const SAMPLE_RATE: u32 = 8000;
        for endpoint in [0.96, 1.04] {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let shared = &engine.shared;
            std::fs::create_dir_all(&fixture.cache_dir).unwrap();
            let path = fixture.cache_dir.join("post-glide.wav");
            write_automix_wav(&path, 120.0, 0.0);
            let src = path.to_string_lossy().into_owned();
            shared.out_sample_rate.store(SAMPLE_RATE, Ordering::Release);
            engine.allocate_ring_buffer(SAMPLE_RATE);
            let from_epoch = engine.load(src.clone(), None, None, false);
            let to_epoch = engine.preload_next(src.clone(), None, None);
            shared.loading.store(false, Ordering::Release);
            shared.playing.store(true, Ordering::Release);
            let cancel = Arc::new(AtomicBool::new(false));
            let notify = Arc::new(Notify::new());
            let mut opened = open_active_decoder(engine, &src, &None, &None, &cancel, &notify).unwrap_or_else(|(_, error)| panic!("{error}"));
            let mut active = opened.decoder;
            let active_io = DeckIoCancel::new(from_epoch);
            let mut pipeline = DspPipeline::new(opened.in_sr, SAMPLE_RATE);
            pipeline.sync_params(engine);
            let mut clock = SourceClock::new(0.0, opened.in_sr);
            clock.record(opened.first_pcm.len(), opened.in_sr);
            let mut eof = opened.first_eof;
            let mut plan = AutoMixPlan::gapless(50.0);
            plan.strategy = TransitionStrategy::BeatmatchBassSwap;
            plan.mix_duration_sec = 0.128;
            plan.a_mix_start_sec = 0.0;
            plan.a_mix_end_sec = plan.mix_duration_sec;
            plan.handoff_ratio = 0.5;
            plan.b_start_tempo_ratio = endpoint;
            plan.b_end_tempo_ratio = endpoint;
            plan.b_post_glide_sec = 1.0;
            let spec = StagedNextSpec {
                for_epoch: from_epoch, next_epoch: to_epoch, src,
                proxy: None, headers: None, meta: PreloadTrackMeta::default(), plan: None,
                ..Default::default()
            };
            let mut mix = DualDeckMix::open(engine, &spec, plan.clone(), SAMPLE_RATE, SAMPLE_RATE, &cancel).unwrap_or_else(|error| panic!("{error}"));
            mix.deck_a_q.extend(pipeline.process_chunk(&mut opened.first_pcm), 1.0);
            while mix.rendered_frames < mix.total_frames {
                mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &active_io).unwrap();
                assert!(mix.publish_block(engine, &cancel));
            }
            let mix_frames = mix.total_frames as usize;
            let mut glide = PostMixGlide::start(&plan, &mut mix.deck_b_pipeline);
            assert!(glide.is_some());
            assert_eq!(mix.deck_b_pipeline.tempo_override, endpoint, "MixEnd must not snap B to unity");
            let mut post_frames = mix.deck_b_q.len() / 2;
            PostMixGlide::advance(&mut glide, &mut mix.deck_b_pipeline, post_frames);
            let mut b_pipeline = mix.deck_b_pipeline;
            let mut b_decoder = mix.deck_b;
            let mut pending = mix.deck_b_q;
            // Keep the decoder on this thread (MF's COM fallback is !Send).
            // A timed guard-holder proves publication never waits on cons_pcm,
            // and releases the mutex before failing if a regression blocks us.
            let (locked_tx, locked_rx) = std_mpsc::channel();
            let (release_tx, release_rx) = std_mpsc::channel();
            std::thread::scope(|scope| {
                scope.spawn(move || {
                    let consumer = shared.cons_pcm.lock();
                    locked_tx.send(()).unwrap();
                    let result = release_rx.recv_timeout(Duration::from_secs(5));
                    drop(consumer);
                    result.expect("post-mix glide blocked on cons_pcm");
                });
                locked_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                let mut stereo = Vec::new();
                let mut steps = 0;
                while glide.is_some() || !pending.is_empty() {
                    steps += 1;
                    assert!(steps < 256, "post-mix decoding/publication stalled");
                    if !pending.is_empty() {
                        let before = pending.len();
                        let tail_rate = glide.as_ref().map_or(1.0, |state| state.last_rate as f32);
                        publish_clocked_pcm(engine, to_epoch, &mut pending, &cancel, tail_rate, &mut None);
                        assert!(pending.len() < before, "fixture ring must have room for every glide frame");
                        continue;
                    }
                    match b_decoder.next_stereo_chunk(&mut stereo, &cancel) {
                        DecoderRead::Samples { sample_rate, .. } => b_pipeline.handle_input_sample_rate(sample_rate, engine),
                        _ => panic!("post-mix fixture ended before the glide completed"),
                    }
                    let rate = b_pipeline.tempo_override as f32;
                    let pcm = b_pipeline.process_chunk(&mut stereo);
                    post_frames += pcm.len() / 2;
                    PostMixGlide::advance(&mut glide, &mut b_pipeline, pcm.len() / 2);
                    pending.extend(pcm, rate);
                }
                release_tx.send(()).unwrap();
            });
            assert!(glide.is_none());
            assert_eq!(b_pipeline.tempo_override, 1.0);
            assert_eq!(shared.published_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
            let rate_boundaries: Vec<_> = shared.boundary_queue.lock().iter().filter_map(|boundary| match boundary.kind {
                BoundaryKind::PlaybackRate { epoch, rate } if epoch == to_epoch => Some((boundary.at_frame, rate)),
                _ => None,
            }).collect();
            assert!(rate_boundaries.len() >= 4, "glide must publish intermediate rates, not one endpoint jump");
            assert_eq!(rate_boundaries[0], (mix_frames as u64, endpoint as f32));
            assert_eq!(rate_boundaries.last().unwrap().1, 1.0);
            for pair in rate_boundaries.windows(2) {
                assert!(pair[1].0 >= pair[0].0);
                let delta = pair[1].1 - pair[0].1;
                assert!(delta.abs() < 0.02, "glide rate stepped abruptly: {pair:?}");
                assert!(if endpoint < 1.0 { delta >= 0.0 } else { delta <= 0.0 });
            }
            let total_frames = mix_frames + post_frames;
            assert_eq!(shared.published_frames_total.load(Ordering::Acquire), total_frames as u64);
            shared.set_decoder_eof(to_epoch, true);
            let mut render = StereoRenderState::new(SAMPLE_RATE);
            render.gain_cur = 1.0;
            let mut head = vec![0.0; mix_frames * 2];
            render.render_stereo_f32(&mut head, shared, &engine.event_tx);
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
            assert!(!shared.mix_rg_override.load(Ordering::Acquire));
            assert_eq!(shared.mix_effective_rate_bits.load(Ordering::Acquire), (endpoint as f32).to_bits());
            // Queue edits after MixEnd must preserve the already scheduled glide.
            engine.clear_next();
            let latency = render.limiter.latency_frames();
            let mut output = vec![0.0; (post_frames + latency) * 2];
            render.render_stereo_f32(&mut output, shared, &engine.event_tx);
            assert!(output[latency * 2..].iter().all(|sample| sample.is_finite() && sample.abs() > 0.1 && sample.abs() < 0.98), "glide/spectral unity bridge produced a gap or invalid output");
            assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), total_frames as u64);
            assert_eq!(shared.mix_effective_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
            render.render_stereo_f32(&mut [0.0; 2], shared, &engine.event_tx);
            assert!(shared.ended_emitted.load(Ordering::Acquire));
            // Load/Stop/Seek/next-overlap cancellation shares this non-flushing reset.
            let mut cancelled = PostMixGlide::start(&plan, &mut b_pipeline);
            PostMixGlide::clear(&mut cancelled, &mut b_pipeline);
            assert!(cancelled.is_none());
            assert_eq!(b_pipeline.tempo_override, 1.0);
        }
    }

    #[test]
    fn load_and_preload_allocate_monotonic_non_colliding_epochs() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        assert!(engine.shared.gapless_enabled.load(Ordering::Acquire));
        let first = engine.load("a.wav".into(), None, None, false);
        let next = engine.preload_next("b.wav".into(), None, None);
        let replacement = engine.preload_next("c.wav".into(), None, None);
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), first);
        let second = engine.load("d.wav".into(), None, None, false);
        let next_second = engine.preload_next("e.wav".into(), None, None);
        engine.stop();
        let stopped = engine.shared.load_epoch.load(Ordering::Acquire);
        let third = engine.load("f.wav".into(), None, None, false);
        let epochs = [first, next, replacement, second, next_second, stopped, third];
        assert_eq!(epochs, [1, 2, 3, 4, 5, 6, 7]);
        assert!(epochs.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(engine.shared.next_epoch_counter.load(Ordering::Acquire), third);
        assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), third);
        let preloads: Vec<_> = fixture.rx.try_iter().filter_map(|cmd| match cmd {
            DecodeCmd::PreloadNext { for_epoch, next_epoch, .. } => Some((for_epoch, next_epoch)),
            _ => None,
        }).collect();
        assert_eq!(preloads, [(first, next), (first, replacement), (second, next_second)]);
    }

    #[test]
    fn gapless_countdown_commits_exactly_after_the_last_current_frame() {
        for next_eof in [false, true] {
            let mut fixture = TestEngine::new();
            let (spec, next_rg) = fixture.stage_gapless(3, 3, !next_eof);
            let engine = &fixture.engine;
            let shared = &engine.shared;
            let next_gain = compute_replay_gain_linear(ReplayGainMode::Track, Some(&next_rg), 0.0, false);
            // B's EOF may change after publication but before A finishes draining.
            shared.set_decoder_eof(spec.next_epoch, next_eof);
            shared.decode_eof.store(!next_eof, Ordering::Release);
            let mut render = StereoRenderState::new(48000);
            render.gain_cur = 1.0;
            let mut first = [f32::NAN; 4];
            render_and_collect_delayed_pcm(&mut render, &mut first, shared, &engine.event_tx);
            assert_eq!(first, [0.25, -0.25, 0.25, -0.25]);
            assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), 3);
            assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), 2);
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
            assert_eq!(shared.position_us.load(Ordering::Acquire), 9_000_041);
            assert_eq!(shared.duration_ms.load(Ordering::Acquire), 20_000);
            assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
            assert!(matches!(fixture.events.try_recv(), Err(tokio_mpsc::error::TryRecvError::Empty)));

            let mut last_current_frame = [f32::NAN; 2];
            render_and_collect_delayed_pcm(&mut render, &mut last_current_frame, shared, &engine.event_tx);
            assert_eq!(last_current_frame, [0.25, -0.25]);
            assert_eq!(render.gain_cur, 1.0, "B's gain must not affect A's last frame");
            assert_eq!(render.frac_ns, 0.0);
            assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
            assert!(shared.boundary_queue.lock().is_empty());
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
            assert_eq!(shared.position_us.load(Ordering::Acquire), 0);
            assert_eq!(shared.duration_ms.load(Ordering::Acquire), 12_345);
            assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), next_gain.to_bits());
            assert_eq!(shared.replay_gain_for(spec.next_epoch), Some(next_rg));
            assert_eq!(shared.decode_eof.load(Ordering::Acquire), next_eof);
            assert!(shared.playing.load(Ordering::Acquire));
            assert!(!shared.ended_emitted.load(Ordering::Acquire));
            assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
                from_epoch, to_epoch, duration_ms: 12_345,
            } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));

            let mut next_frames = [f32::NAN; 4];
            render_and_collect_delayed_pcm(&mut render, &mut next_frames, shared, &engine.event_tx);
            let gain_1 = 1.0 + (next_gain - 1.0) * 0.015;
            let gain_2 = gain_1 + (next_gain - gain_1) * 0.015;
            assert_eq!(next_frames, [0.25 * gain_1, -0.25 * gain_1, 0.25 * gain_2, -0.25 * gain_2]);
            assert!(next_frames[0] > 0.25 * next_gain, "gain must ramp rather than jump");
            assert_eq!(shared.position_us.load(Ordering::Acquire), 41);
            assert!(matches!(fixture.events.try_recv(), Err(tokio_mpsc::error::TryRecvError::Empty)), "handoff emits only once");
        }
    }

    #[test]
    fn gapless_handoff_splits_a_single_callback_at_the_exact_frame_boundary() {
        let mut fixture = TestEngine::new();
        let (spec, next_rg) = fixture.stage_gapless(2, 3, false);
        let engine = &fixture.engine;
        let shared = &engine.shared;
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = 1.0;
        let mut out = [f32::NAN; 8];
        render_and_collect_delayed_pcm(&mut render, &mut out, shared, &engine.event_tx);
        let gain = compute_replay_gain_linear(ReplayGainMode::Track, Some(&next_rg), 0.0, false);
        let gain_1 = 1.0 + (gain - 1.0) * 0.015;
        let gain_2 = gain_1 + (gain - gain_1) * 0.015;
        assert_eq!(&out[..4], &[0.25, -0.25, 0.25, -0.25]);
        assert_eq!(&out[4..], &[0.25 * gain_1, -0.25 * gain_1, 0.25 * gain_2, -0.25 * gain_2]);
        assert!(out.iter().all(|s| s.is_finite() && s.abs() > 0.1));
        assert_eq!(shared.position_us.load(Ordering::Acquire), 41, "only the two B frames advance B's clock");
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
        assert_eq!(shared.duration_ms.load(Ordering::Acquire), 12_345);
        assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), gain.to_bits());
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
            from_epoch, to_epoch, ..
        } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn gapless_empty_boundary_transitions_before_rendering_the_first_next_frame() {
        let mut fixture = TestEngine::new();
        let (spec, next_rg) = fixture.stage_gapless(0, 2, false);
        let engine = &fixture.engine;
        // Producers only publish; the callback owns audible epoch changes.
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
        assert_eq!(engine.shared.next_boundary_frame.load(Ordering::Acquire), 0);
        let gain = compute_replay_gain_linear(ReplayGainMode::Track, Some(&next_rg), 0.0, false);
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = gain;
        let mut out = [f32::NAN; 2];
        render_and_collect_delayed_pcm(&mut render, &mut out, &engine.shared, &engine.event_tx);
        assert_eq!(out, [0.25 * gain, -0.25 * gain]);
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 20);
        assert_eq!(engine.shared.duration_ms.load(Ordering::Acquire), 12_345);
        assert_eq!(engine.shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
        assert!(engine.shared.boundary_queue.lock().is_empty());
        assert_eq!(engine.shared.rg_gain_bits.load(Ordering::Acquire), gain.to_bits());
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
            from_epoch, to_epoch, ..
        } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn gapless_countdown_does_not_advance_without_consuming_pcm() {
        let mut fixture = TestEngine::new();
        let (spec, _) = fixture.stage_gapless(3, 2, false);
        let engine = &fixture.engine;
        let mut render = StereoRenderState::new(48000);
        let mut out = [f32::NAN; 8];
        // A busy consumer must produce silence without waiting or advancing the boundary.
        let consumer = engine.shared.cons_pcm.lock();
        render.render_stereo_f32(&mut out, &engine.shared, &engine.event_tx);
        drop(consumer);
        assert_eq!(out, [0.0; 8]);
        assert_eq!(engine.shared.next_boundary_frame.load(Ordering::Acquire), 3);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 9_000_000);
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
        engine.shared.playing.store(false, Ordering::Release);
        render.render_stereo_f32(&mut out, &engine.shared, &engine.event_tx);
        assert_eq!(engine.shared.next_boundary_frame.load(Ordering::Acquire), 3);
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn gapless_renderer_does_not_lock_pending_before_the_boundary() {
        let mut fixture = TestEngine::new();
        fixture.stage_gapless(3, 2, false);
        let engine = &fixture.engine;
        let pending = engine.shared.boundary_queue.lock();
        let (done_tx, done_rx) = std_mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut render = StereoRenderState::new(48000);
                let mut out = [0.0; 2];
                render_and_collect_delayed_pcm(&mut render, &mut out, &engine.shared, &engine.event_tx);
                let _ = done_tx.send(out);
            });
            let result = done_rx.recv_timeout(Duration::from_secs(2));
            drop(pending); // Always unlock before joining, including on regression.
            let out = result.expect("pre-boundary callback must not wait for boundary_queue");
            assert!(out[0] > 0.0 && out[1] < 0.0);
        });
        assert_eq!(engine.shared.next_boundary_frame.load(Ordering::Acquire), 3);
        assert_eq!(engine.shared.rendered_frames_total.load(Ordering::Acquire), 1);
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn clear_next_cancels_pending_handoff_and_retains_only_unplayed_current_pcm() {
        let mut fixture = TestEngine::new();
        let (spec, _) = fixture.stage_gapless(5, 3, true);
        let engine = &fixture.engine;
        let shared = &engine.shared;
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = 1.0;
        render_and_collect_delayed_pcm(&mut render, &mut [0.0; 4], shared, &engine.event_tx);
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), 5);
        let position = shared.position_us.load(Ordering::Acquire);
        engine.clear_next();
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), 2);
        assert_eq!(shared.published_frames_total.load(Ordering::Acquire), 5);
        assert!(shared.boundary_queue.lock().is_empty());
        assert_eq!(shared.next_preload_epoch.load(Ordering::Acquire), 0);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
        assert_eq!(shared.decode_epoch.load(Ordering::Acquire), spec.for_epoch);
        assert_eq!(shared.position_us.load(Ordering::Acquire), position);
        assert_eq!(shared.duration_ms.load(Ordering::Acquire), 20_000);
        assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert!(shared.decode_eof.load(Ordering::Acquire));
        assert!(!shared.next_decode_eof.load(Ordering::Acquire));
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 6);
        push_pcm_blocking_inner(engine, &fixture.rx, spec.next_epoch, &AtomicBool::new(false), &[0.75; 4], false);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 6, "cancelled B cannot enqueue more PCM");
        assert!(matches!(fixture.rx.try_iter().last(), Some(DecodeCmd::ClearNext)));
        let mut remaining = [f32::NAN; 6];
        render_and_collect_delayed_pcm(&mut render, &mut remaining, shared, &engine.event_tx);
        assert_eq!(remaining, [0.25, -0.25, 0.25, -0.25, 0.25, -0.25]);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 0);
        render.render_stereo_f32(&mut [0.0; 2], shared, &engine.event_tx);
        shared.flush_realtime_events(&engine.event_tx);
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::Ended { epoch } if epoch == spec.for_epoch));
        assert!(fixture.events.try_recv().is_err(), "cancelled handoff must never emit GaplessTransition");
    }

    fn test_seek_decoder() -> ActiveDecoder {
        test_seek_decoder_with_samples(|_| 8192)
    }

    fn test_seek_decoder_with_samples(sample: impl FnMut(u32) -> i16) -> ActiveDecoder {
        test_pcm_decoder(48000, 8192, sample)
    }

    fn test_pcm_decoder(sample_rate: u32, frames: u32, mut sample: impl FnMut(u32) -> i16) -> ActiveDecoder {
        let data_len = frames * 2 * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for frame in 0..frames {
            let value = sample(frame);
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        try_open_symphonia_primed(Box::new(std::io::Cursor::new(bytes)), Some("wav"), &AtomicBool::new(false))
            .expect("in-memory PCM WAV must decode").decoder
    }

    // Model Vorbis reset semantics while retaining real Symphonia packet/seek
    // handling and frame-index PCM, so a one-packet offset cannot hide in a DC bed.
    struct CuePrerollDecoder {
        inner: Box<dyn symphonia::core::codecs::Decoder>,
        prime_next: bool,
        empty: symphonia::core::audio::AudioBuffer<f32>,
    }

    impl symphonia::core::codecs::Decoder for CuePrerollDecoder {
        fn try_new(_: &symphonia::core::codecs::CodecParameters, _: &DecoderOptions) -> Result<Self, SymphoniaError> { unreachable!() }
        fn supported_codecs() -> &'static [symphonia::core::codecs::CodecDescriptor] { &[] }
        fn reset(&mut self) { self.inner.reset(); self.prime_next = true; }
        fn codec_params(&self) -> &symphonia::core::codecs::CodecParameters { self.inner.codec_params() }
        fn decode(&mut self, packet: &symphonia::core::formats::Packet) -> Result<symphonia::core::audio::AudioBufferRef<'_>, SymphoniaError> {
            if self.prime_next {
                self.prime_next = false;
                self.inner.decode(packet)?;
                Ok(symphonia::core::audio::AudioBufferRef::F32(std::borrow::Cow::Borrowed(&self.empty)))
            } else { self.inner.decode(packet) }
        }
        fn finalize(&mut self) -> symphonia::core::codecs::FinalizeResult { self.inner.finalize() }
        fn last_decoded(&self) -> symphonia::core::audio::AudioBufferRef<'_> { self.inner.last_decoded() }
    }

    struct CueTestFormat {
        inner: Box<dyn symphonia::core::formats::FormatReader>,
        tracks: Vec<symphonia::core::formats::Track>,
        offset_ts: u64,
        seek_floor_ts: u64,
        invalidate_packet_ts: bool,
        seeks: Arc<AtomicU64>,
    }

    impl symphonia::core::formats::FormatReader for CueTestFormat {
        fn try_new(_: MediaSourceStream, _: &FormatOptions) -> Result<Self, SymphoniaError> { unreachable!() }
        fn cues(&self) -> &[symphonia::core::formats::Cue] { self.inner.cues() }
        fn metadata(&mut self) -> symphonia::core::meta::Metadata<'_> { self.inner.metadata() }
        fn seek(&mut self, mode: SeekMode, to: SeekTo) -> Result<symphonia::core::formats::SeekedTo, SymphoniaError> {
            let SeekTo::TimeStamp { ts, track_id } = to else { panic!("cue must seek in the track time base"); };
            self.seeks.fetch_add(1, Ordering::Relaxed);
            let ts = ts.saturating_sub(self.offset_ts).max(self.seek_floor_ts);
            let mut seeked = self.inner.seek(mode, SeekTo::TimeStamp { ts, track_id })?;
            seeked.actual_ts += self.offset_ts;
            seeked.required_ts += self.offset_ts;
            Ok(seeked)
        }
        fn tracks(&self) -> &[symphonia::core::formats::Track] { &self.tracks }
        fn next_packet(&mut self) -> Result<symphonia::core::formats::Packet, SymphoniaError> {
            let mut packet = self.inner.next_packet()?;
            packet.ts = if self.invalidate_packet_ts { 0 } else { packet.ts + self.offset_ts };
            Ok(packet)
        }
        fn into_inner(self: Box<Self>) -> MediaSourceStream { self.inner.into_inner() }
    }

    fn test_preroll_decoder(seek_floor_ts: u64, invalidate_packet_ts: bool) -> (ActiveDecoder, Arc<AtomicU64>) {
        let ActiveDecoder::Symphonia { format, decoder, track_id, sample_buf, sample_spec, fallback_sr } =
            test_seek_decoder_with_samples(|frame| frame as i16) else { unreachable!() };
        let spec = *decoder.last_decoded().spec();
        let offset_ts = 96_000;
        let mut tracks = format.tracks().to_vec();
        for track in &mut tracks { track.codec_params.start_ts += offset_ts; }
        let seeks = Arc::new(AtomicU64::new(0));
        (ActiveDecoder::Symphonia {
            format: Box::new(CueTestFormat { inner: format, tracks, offset_ts, seek_floor_ts, invalidate_packet_ts, seeks: Arc::clone(&seeks) }),
            decoder: Box::new(CuePrerollDecoder { inner: decoder, prime_next: false, empty: symphonia::core::audio::AudioBuffer::new(0, spec) }),
            track_id, sample_buf, sample_spec, fallback_sr,
        }, seeks)
    }

    #[test]
    fn late_analysis_shortens_transition_from_first_unpublished_a_frame() {
        let mut plan = AutoMixPlan::gapless(100.0);
        plan.strategy = TransitionStrategy::BeatmatchBassSwap;
        plan.a_mix_start_sec = 90.0;
        plan.a_mix_end_sec = 100.0;
        plan.mix_duration_sec = 10.0;
        plan.handoff_ratio = 0.5;
        plan.b_start_tempo_ratio = 0.94;
        let adjusted = revalidate_mix_window(&plan, 95.0, 8000, 8000, 99.0, None).unwrap();
        assert_eq!(adjusted.a_mix_start_sec, 94.0);
        assert!(adjusted.mix_duration_sec >= 2.0 && adjusted.mix_duration_sec < 5.0);
        assert!(adjusted.a_end_tempo_ratio.ln().abs() <= 0.01 * adjusted.mix_duration_sec + 1e-8);
        assert!((adjusted.b_end_tempo_ratio - adjusted.b_start_tempo_ratio * adjusted.a_end_tempo_ratio).abs() < 1e-9);
        assert!(adjusted.b_post_glide_sec > 0.0);
        let consumed = adjusted.mix_duration_sec * (0..1024).map(|i| adjusted.deck_a_tempo_at((i as f64 + 0.5) / 1024.0)).sum::<f64>() / 1024.0;
        assert!(consumed <= 5.0 + 1e-5);
    }

    #[test]
    fn late_analysis_with_less_than_safe_window_falls_back_to_gapless() {
        let mut plan = AutoMixPlan::gapless(100.0);
        plan.mix_duration_sec = 8.0;
        plan.a_mix_start_sec = 92.0;
        assert!(revalidate_mix_window(&plan, 99.0, 0, 8000, 100.0, None).is_none());
        assert!(revalidate_mix_window(&plan, 98.5, 0, 8000, 99.0, None).is_none());
    }

    #[test]
    fn precise_cue_trims_stereo_frames_and_keeps_same_packet_suffix() {
        let mut pcm: Vec<f32> = (0..10).flat_map(|frame| [frame as f32, -(frame as f32)]).collect();
        assert_eq!(trim_cue_chunk(&mut pcm, 1.0, 1.04, 100).unwrap(), Some(1.04));
        assert_eq!(pcm, (4..10).flat_map(|frame| [frame as f32, -(frame as f32)]).collect::<Vec<_>>());
        assert!(trim_cue_chunk(&mut pcm, 2.0, 1.0, 100).is_err());
    }

    #[test]
    fn symphonia_precise_cue_retains_every_frame_after_target() {
        let mut decoder = test_seek_decoder();
        let cancel = AtomicBool::new(false);
        let target = 0.100_123;
        let cue = decoder.cue_to(target, &cancel).unwrap_or_else(|error| panic!("{error}"));
        assert!((cue.position_sec - target).abs() <= 1.0 / 48000.0);
        let mut remaining = cue.pcm.len() / 2;
        assert!(cue.pcm.iter().all(|sample| (*sample - 0.25).abs() < 1e-6));
        let mut pcm = Vec::new();
        while let DecoderRead::Samples { .. } = decoder.next_stereo_chunk(&mut pcm, &cancel) { remaining += pcm.len() / 2; }
        assert_eq!(remaining, 8192 - (cue.position_sec * 48000.0).round() as usize);
    }

    #[test]
    fn symphonia_precise_cue_prerolls_empty_first_packet_and_subtracts_start_ts() {
        let (mut decoder, seeks) = test_preroll_decoder(0, false);
        let cancel = AtomicBool::new(false);
        let target = 0.100_123;
        let cue = decoder.cue_to(target, &cancel).unwrap();
        let frame = (target * 48000.0).round() as usize;
        assert_eq!(seeks.load(Ordering::Relaxed), 2, "empty first output must trigger bounded earlier seek");
        assert!((cue.position_sec - frame as f64 / 48000.0).abs() < 1e-12);
        assert_eq!(cue.pcm[0], frame as f32 / 32768.0, "PCM must begin at the reported sample, without one-packet drift");
        let mut remaining = cue.pcm.len() / 2;
        let mut pcm = Vec::new();
        while let DecoderRead::Samples { .. } = decoder.next_stereo_chunk(&mut pcm, &cancel) { remaining += pcm.len() / 2; }
        assert_eq!(remaining, 8192 - frame);
    }

    #[test]
    fn symphonia_precise_cue_rejects_unverified_or_overshooting_preroll() {
        let cancel = AtomicBool::new(false);
        let (mut late, seeks) = test_preroll_decoder(4806, false);
        assert!(late.cue_to(0.100_123, &cancel).is_err());
        assert_eq!(seeks.load(Ordering::Relaxed), 2, "an unhelpful demuxer must not cause unbounded seek retries");
        let (mut unverified, _) = test_preroll_decoder(0, true);
        assert!(unverified.cue_to(0.100_123, &cancel).err().unwrap().contains("timestamp unavailable"));
        let (mut too_early, _) = test_preroll_decoder(0, false);
        assert!(too_early.cue_to(1.0, &cancel).is_err());
    }

    #[test]
    fn failed_nonzero_cue_rejects_mix_and_leaves_successor_for_gapless() {
        let fixture = TestEngine::new();
        std::fs::create_dir_all(&fixture.cache_dir).unwrap();
        let b_path = fixture.cache_dir.join("cue-b.wav");
        write_automix_wav(&b_path, 120.0, 0.0);
        let engine = &fixture.engine;
        let from_epoch = engine.load("a.wav".into(), None, None, false);
        let b_src = b_path.to_string_lossy().into_owned();
        let to_epoch = engine.preload_next(b_src.clone(), None, None);
        let spec = StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch, src: b_src,
            proxy: None, headers: None, meta: PreloadTrackMeta::default(), plan: None, ..Default::default() };
        let mut plan = AutoMixPlan::gapless(100.0);
        plan.strategy = TransitionStrategy::SmoothEnergyFade;
        plan.mix_duration_sec = 4.0;
        plan.b_start_sec = 60.0;
        let cancel = AtomicBool::new(false);
        assert!(DualDeckMix::open(engine, &spec, plan, 8000, 8000, &cancel).is_err());
        assert!(engine.shared.boundary_queue.lock().is_empty());
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), from_epoch);
        assert_eq!(engine.shared.next_preload_epoch.load(Ordering::Acquire), to_epoch);
        let mut next = open_active_decoder(engine, &spec.src, &None, &None, &Arc::new(AtomicBool::new(false)), &Arc::new(Notify::new())).unwrap_or_else(|(_, error)| panic!("{error}"));
        let mut pipeline = DspPipeline::new(next.in_sr, 8000);
        let first = pipeline.process_chunk(&mut next.first_pcm);
        assert!(queue_gapless_handoff(engine, &spec, 0, next.duration_ms, None, false, &first, &cancel).is_some());
        assert!(matches!(engine.shared.boundary_queue.lock().front().unwrap().kind, BoundaryKind::GaplessHandoff { .. }));
    }

    #[test]
    fn callback_crosses_handoff_without_locking_control_metadata() {
        let mut fixture = TestEngine::new();
        let (spec, _) = fixture.stage_gapless(1, 3, false);
        let shared = &fixture.engine.shared;
        let boundaries = shared.boundary_queue.lock();
        let config = shared.rg_config.lock();
        let metadata = shared.track_replay_gains.lock();
        let io = shared.deck_io.lock();
        let (done_tx, done_rx) = std_mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut state = StereoRenderState::new(48000);
                state.render_stereo_f32(&mut [0.0; 8], shared, &fixture.engine.event_tx);
                done_tx.send(()).unwrap();
            });
            let result = done_rx.recv_timeout(Duration::from_secs(2));
            drop((boundaries, config, metadata, io));
            result.expect("callback must cross a handoff using only its SPSC consumer");
        });
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
    }

    #[test]
    fn callback_handoff_mix_end_and_eof_do_not_allocate_or_free_heap_memory() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        let from_epoch = engine.load("a.wav".into(), None, None, false);
        let to_epoch = engine.preload_next("b.wav".into(), None, None);
        shared.loading.store(false, Ordering::Release);
        shared.playing.store(true, Ordering::Release);
        shared.spectrum_low_freq.store(true, Ordering::Release);
        shared.decode_epoch.store(to_epoch, Ordering::Release);
        shared.next_decode_eof.store(true, Ordering::Release);
        {
            let mut prod = engine.prod_pcm.lock();
            let mut boundaries = shared.boundary_queue.lock();
            shared.enqueue_boundary_at(&mut boundaries, 0, BoundaryKind::AutoMixStart {
                from_epoch, to_epoch, rg_gain: 1.0, strategy: TransitionStrategy::SmoothEnergyFade,
                mix_duration_ms: 1, from_bpm: None, to_bpm: None,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 1, BoundaryKind::AutoMixHandoff {
                from_epoch, to_epoch, next_duration_ms: 50_000, next_position_us: 0,
                next_rg_gain: 1.0, next_replay_gain: Some(ReplayGainInfo::default()), effective_playback_rate: 1.0,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 2, BoundaryKind::AutoMixEnd {
                epoch: to_epoch, level_match_linear: 1.0, level_release_sec: 2.0, rendered_b_rg: 1.0,
            }, &engine.event_tx);
            shared.push_pcm(prod.as_mut().unwrap(), &[0.2; 8]);
        }
        let mut state = StereoRenderState::new(48000);
        let mut output = [0.0; 1024];
        RENDER_HEAP_OPERATIONS.with(|count| count.set(0));
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(true));
        state.render_stereo_f32(&mut output, shared, &engine.event_tx);
        state.render_stereo_f32(&mut output, shared, &engine.event_tx);
        MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(false));
        assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
        assert!(shared.ended_emitted.load(Ordering::Acquire));
    }

    #[test]
    fn clear_next_returns_stable_audible_epoch_and_preserves_promoted_io() {
        for handoff in [false, true] {
            let mut fixture = TestEngine::new();
            let (spec, _) = fixture.stage_gapless(1, 3, false);
            let shared = &fixture.engine.shared;
            let io = DeckIoCancel::new(spec.next_epoch);
            shared.deck_io.lock().next = Some(io.clone());
            let mut state = StereoRenderState::new(48000);
            if handoff { state.render_stereo_f32(&mut [0.0; 2], shared, &fixture.engine.event_tx); }
            let expected = if handoff { spec.next_epoch } else { spec.for_epoch };
            assert_eq!(fixture.engine.clear_next(), expected);
            state.render_stereo_f32(&mut [0.0; 16], shared, &fixture.engine.event_tx);
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), expected);
            assert_eq!(io.flag.load(Ordering::Acquire), !handoff);
            assert_eq!(shared.deck_io.lock().promoted.len(), usize::from(handoff));
        }
    }

    #[test]
    fn automix_end_preserves_published_gain_after_live_replay_gain_change() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        let from_epoch = engine.load("a.wav".into(), None, None, false);
        let to_epoch = engine.preload_next("b.wav".into(), None, None);
        let b_info = ReplayGainInfo { track_gain_db: Some(-12.041_2), ..Default::default() };
        let old_rg = compute_replay_gain_linear(ReplayGainMode::Track, Some(&b_info), 0.0, false);
        const RESIDUAL: f32 = 1.2;
        const RAW: f32 = 0.25;
        let mixed_sample = RAW * old_rg * RESIDUAL;
        shared.loading.store(false, Ordering::Release);
        shared.playing.store(true, Ordering::Release);
        shared.decode_epoch.store(to_epoch, Ordering::Release);
        {
            let mut prod = engine.prod_pcm.lock();
            let mut boundaries = shared.boundary_queue.lock();
            shared.enqueue_boundary_at(&mut boundaries, 0, BoundaryKind::AutoMixStart {
                from_epoch, to_epoch, rg_gain: 1.0, strategy: TransitionStrategy::SmoothEnergyFade,
                mix_duration_ms: 1, from_bpm: None, to_bpm: None,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 2, BoundaryKind::AutoMixHandoff {
                from_epoch, to_epoch, next_duration_ms: 50_000, next_position_us: 0,
                next_rg_gain: old_rg, next_replay_gain: Some(b_info), effective_playback_rate: 1.0,
            }, &engine.event_tx);
            shared.enqueue_boundary_at(&mut boundaries, 4, BoundaryKind::AutoMixEnd {
                epoch: to_epoch, level_match_linear: RESIDUAL, level_release_sec: 2.0, rendered_b_rg: old_rg,
            }, &engine.event_tx);
            let mut pcm = vec![mixed_sample; 8];
            pcm.extend([RAW; 8]);
            shared.push_pcm(prod.as_mut().unwrap(), &pcm);
        }
        let mut state = StereoRenderState::new(48000);
        state.gain_cur = 1.0;
        render_and_collect_delayed_pcm(&mut state, &mut [0.0; 4], shared, &engine.event_tx);
        engine.set_replay_gain("track".into(), 6.020_6, false);
        assert!((f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire)) - old_rg * 2.0).abs() < 1e-6);
        render_and_collect_delayed_pcm(&mut state, &mut [0.0; 4], shared, &engine.event_tx);
        let mut first_solo_b = [0.0; 2];
        render_and_collect_delayed_pcm(&mut state, &mut first_solo_b, shared, &engine.event_tx);
        assert!((first_solo_b[0] - mixed_sample).abs() < 1e-6, "MixEnd must neither repeat RG nor jump to the new queued setting");
    }

    #[test]
    fn automix_live_replay_gain_is_continuous_across_queued_start_and_new_blocks() {
        const SR: u32 = 8000;
        const LEAD: usize = 800;
        const MIX: u64 = 1536;
        const RAW: f32 = 0.2;
        for (change_at_mix_frame, differential, queued_end) in [None, Some(64), Some(MIX / 2 + 64)].into_iter()
            .flat_map(|frame| [false, true].map(|differential| (frame, differential)))
            .flat_map(|(frame, differential)| [false, true].map(|queued_end| (frame, differential, queued_end)))
        {
            let change_before_start = change_at_mix_frame.is_none();
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let shared = &engine.shared;
            shared.out_sample_rate.store(SR, Ordering::Release);
            engine.allocate_ring_buffer(SR);
            let from_epoch = engine.load("a.wav".into(), None, None, false);
            let to_epoch = engine.preload_next("b.wav".into(), None, None);
            let info = ReplayGainInfo { track_gain_db: Some(-12.041_2), ..Default::default() };
            let b_info = ReplayGainInfo { track_gain_db: Some(if differential { -18.061_8 } else { -12.041_2 }), ..Default::default() };
            shared.set_track_replay_gain(from_epoch, Some(info.clone()));
            shared.set_track_replay_gain(to_epoch, Some(b_info.clone()));
            shared.loading.store(false, Ordering::Release);
            shared.playing.store(true, Ordering::Release);
            if differential && queued_end {
                let mut producer = engine.prod_pcm.lock();
                let prod = producer.as_mut().unwrap();
                let padding = vec![0.0; prod.vacant_len() - 3];
                assert_eq!(prod.push_slice(&padding), padding.len());
                shared.cons_pcm.lock().as_mut().unwrap().clear();
            }
            shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &vec![RAW; LEAD * 2]);
            let mut reference = vec![RAW; LEAD * 2];
            let mut b_reference = vec![0.0; LEAD * 2];
            let mut plan = AutoMixPlan::gapless(10.0);
            plan.strategy = TransitionStrategy::SmoothEnergyFade;
            plan.mix_duration_sec = MIX as f64 / SR as f64;
            let mut mix = DualDeckMix {
                spec: StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch, src: "b.wav".into(),
                    proxy: None, headers: None, meta: PreloadTrackMeta::default(), plan: None, ..Default::default() },
                mixer: AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0),
                b_mixer: AutoMixTransitionMixer::new(SR, plan.clone(), 1.0, 1.0), b_relative_gain: 1.0, plan,
                deck_b: test_seek_decoder(), deck_b_io: DeckIoCancel::new(to_epoch),
                deck_b_pipeline: DspPipeline::new(SR, SR),
                deck_a_q: ClockedPcm::default(), a_loop_extender: None, deck_b_q: ClockedPcm::default(),
                b_clock: SourceClock::new(MIX as f64 / SR as f64, SR), b_eof: false, b_duration_ms: 10_000,
                a_replay_gain: Some(info), b_replay_gain: Some(b_info),
                effective_b_start_sec: 0.0, b_consumed_sec: 0.0,
                total_frames: MIX, handoff_frame: MIX / 2, rendered_frames: 0,
                last_a_rate: 1.0, last_b_rate: 1.0, pending: None,
            };
            mix.deck_a_q.extend(vec![RAW; MIX as usize * 2], 1.0);
            mix.deck_b_q.extend(vec![RAW; MIX as usize * 2], 1.0);
            let mut active = test_seek_decoder();
            let mut pipeline = DspPipeline::new(SR, SR);
            let mut clock = SourceClock::new(0.0, SR);
            let mut eof = false;
            let a_io = DeckIoCancel::new(from_epoch);
            let cancel = AtomicBool::new(false);
            mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
            reference.extend_from_slice(&mix.pending.as_ref().unwrap().out);
            b_reference.extend_from_slice(&mix.pending.as_ref().unwrap().b_out);
            assert!(mix.publish_block(engine, &cancel));
            while change_at_mix_frame.is_some_and(|frame| mix.rendered_frames <= frame) {
                mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
                reference.extend_from_slice(&mix.pending.as_ref().unwrap().out);
                b_reference.extend_from_slice(&mix.pending.as_ref().unwrap().b_out);
                assert!(mix.publish_block(engine, &cancel));
            }
            // Also retain one block prepared under the old configuration but
            // published after the edit, before rendering fresh blocks below.
            mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
            if queued_end {
                while mix.rendered_frames < MIX {
                    mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
                    reference.extend_from_slice(&mix.pending.as_ref().unwrap().out);
                    b_reference.extend_from_slice(&mix.pending.as_ref().unwrap().b_out);
                    assert!(mix.publish_block(engine, &cancel));
                }
            }
            let mut state = StereoRenderState::new(SR);
            state.gain_cur = 1.0;
            let already_rendered = change_at_mix_frame.map_or(0, |frame| LEAD + frame as usize);
            if already_rendered > 0 {
                render_and_collect_delayed_pcm(&mut state, &mut vec![0.0; already_rendered * 2], shared, &engine.event_tx);
            }
            assert_eq!(shared.mix_rg_override.load(Ordering::Acquire), !change_before_start);
            engine.set_replay_gain("track".into(), 6.0, false);
            engine.set_replay_gain("track".into(), 0.0, false);
            let target = compute_replay_gain_linear(ReplayGainMode::Track, mix.a_replay_gain.as_ref(), 0.0, false);
            let relative_target = compute_replay_gain_linear(ReplayGainMode::Track, mix.b_replay_gain.as_ref(), 0.0, false) / target;
            assert!((target - 0.25).abs() < 1e-6);
            while mix.rendered_frames < MIX {
                mix.prepare_block(engine, &mut active, &mut pipeline, &mut clock, &mut eof, &a_io).unwrap();
                reference.extend_from_slice(&mix.pending.as_ref().unwrap().out);
                b_reference.extend_from_slice(&mix.pending.as_ref().unwrap().b_out);
                assert!(mix.publish_block(engine, &cancel));
            }
            reference.extend([RAW; 256]);
            shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &[RAW; 256]);
            let reference = &reference[already_rendered * 2..];
            let b_reference = &b_reference[already_rendered * 2..];
            let delay = state.limiter.latency_frames() * 2;
            let mut output = vec![0.0; reference.len() + delay];
            RENDER_HEAP_OPERATIONS.with(|count| count.set(0));
            MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(true));
            state.render_stereo_f32(&mut output[..reference.len()], shared, &engine.event_tx);
            MEASURE_RENDER_ALLOCATIONS.with(|enabled| enabled.set(false));
            assert_eq!(RENDER_HEAP_OPERATIONS.with(|count| count.get()), 0);
            state.limiter.process_interleaved(&mut output[reference.len()..]);
            let output = &output[delay..];
            let mut gain = 1.0_f32;
            let mut correction = 1.0_f32;
            let step = 1.0 - (-1.0 / (SR as f32 * 0.02)).exp();
            for (frame, (actual, raw)) in output.chunks_exact(2).zip(reference.chunks_exact(2)).enumerate() {
                gain += (target - gain) * 0.015;
                if (target - gain).abs() < 1e-5 { gain = target; }
                let absolute_frame = already_rendered + frame;
                let in_mix = (LEAD..LEAD + MIX as usize).contains(&absolute_frame);
                if in_mix { correction += (relative_target - correction) * step; }
                for ch in 0..2 {
                    let expected_raw = raw[ch] + if in_mix { b_reference[frame * 2 + ch] * (correction - 1.0) } else { 0.0 };
                    if !differential || absolute_frame < LEAD + MIX as usize {
                        assert!((actual[ch] - expected_raw * gain).abs() < 2e-6,
                            "before_start={change_before_start}, differential={differential}, frame={frame}: queued Start, old pending/new blocks and End must share one RG envelope");
                    }
                    if frame >= 800 {
                        assert!(actual[ch].abs() <= raw[ch].abs() * target + 2e-6, "queued audio must not retain a +12 dB old-gain bulge");
                    }
                }
            }
            assert!(output.chunks_exact(2).map(|frame| frame[0]).collect::<Vec<_>>().windows(2)
                .all(|pair| (pair[1] - pair[0]).abs() < 0.004), "no boundary or render-block level step");
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
        }
    }

    #[test]
    fn snapshot_serializes_user_rate_separately_from_effective_rate() {
        let fixture = TestEngine::new();
        fixture.engine.set_playback_rate(1.25);
        fixture.engine.shared.mix_effective_rate_bits.store(0.96_f32.to_bits(), Ordering::Release);
        fixture.engine.shared.load_epoch.store(7, Ordering::Release);
        fixture.engine.shared.decode_epoch.store(8, Ordering::Release);
        let snapshot = serde_json::to_value(fixture.engine.snapshot()).unwrap();
        assert_eq!(snapshot["epoch"], 7, "snapshot must expose the audible epoch, not the decoder's ahead-of-playback epoch");
        assert!((snapshot["playbackRate"].as_f64().unwrap() - 1.2).abs() < 1e-6);
        assert_eq!(snapshot["userPlaybackRate"], 1.25);
    }

    #[test]
    fn active_seek_prebuffers_using_decode_epoch_not_the_audible_epoch() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.decode_epoch.store(1, Ordering::Release);
        engine.shared.seeking.store(true, Ordering::Release);
        let mut active = test_seek_decoder();
        let mut pipeline = DspPipeline::new(48000, 48000);
        let mut stereo = Vec::new();
        let mut decode_done = true;
        let _ = apply_active_seek(engine, &fixture.rx, 1, &AtomicBool::new(false), &mut active, 0.0, &mut pipeline, &mut stereo, &mut decode_done);
        let occupied = engine.prod_pcm.lock().as_ref().unwrap().occupied_len();
        assert!(occupied >= 6000 * 2);
        assert_eq!(engine.shared.published_frames_total.load(Ordering::Acquire), (occupied / 2) as u64);
        assert_eq!(engine.shared.rendered_frames_total.load(Ordering::Acquire), 0);
        assert!(!engine.shared.seeking.load(Ordering::Acquire));
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), 0);
        assert_eq!(engine.shared.decode_epoch.load(Ordering::Acquire), 1);
    }

    #[test]
    fn active_seek_ignores_a_stale_decoding_epoch_without_mutating_playback() {
        let mut fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.decode_epoch.store(1, Ordering::Release);
        engine.shared.seeking.store(true, Ordering::Release);
        engine.shared.position_us.store(123_456, Ordering::Release);
        engine.shared.push_pcm(engine.prod_pcm.lock().as_mut().unwrap(), &[0.5; 8]);
        let mut active = test_seek_decoder();
        let mut pipeline = DspPipeline::new(48000, 48000);
        let mut stereo = Vec::new();
        let mut decode_done = true;
        let _ = apply_active_seek(engine, &fixture.rx, 0, &AtomicBool::new(false), &mut active, 0.0, &mut pipeline, &mut stereo, &mut decode_done);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 8);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 123_456);
        assert!(engine.shared.seeking.load(Ordering::Acquire));
        assert!(decode_done);
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn publish_clocked_pcm_and_mix_publish_never_lock_consumer() {
        // Each publisher must finish while the test thread owns cons_pcm. A
        // timeout always releases guards before joining, so regressions fail
        // rather than leaving the test suite permanently deadlocked.
        for publisher in 0..4 {
            let fixture = TestEngine::new();
            let engine = &fixture.engine;
            let from_epoch = engine.load("a.wav".into(), None, None, false);
            let to_epoch = engine.preload_next("b.wav".into(), None, None);
            let cancel = AtomicBool::new(false);
            push_pcm_blocking(engine, &fixture.rx, from_epoch, &cancel, &[0.2; 4]);
            if publisher == 3 {
                let _producer = engine.prod_pcm.lock();
                engine.shared.enqueue_boundary_at(&mut engine.shared.boundary_queue.lock(), 1,
                    BoundaryKind::PlaybackRate { epoch: from_epoch, rate: 1.0 }, &engine.event_tx);
            }
            let consumer = engine.shared.cons_pcm.lock();
            // Plain unity publication must also be independent of this mutex.
            let boundaries = (publisher == 0).then(|| engine.shared.boundary_queue.lock());
            let (done_tx, done_rx) = std_mpsc::channel();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let completed = match publisher {
                        0 | 1 => {
                            let mut pcm = ClockedPcm::default();
                            pcm.extend(vec![0.25; 8], if publisher == 0 { 1.0 } else { 1.04 });
                            if publisher == 1 { pcm.extend(vec![0.25; 8], 1.0); }
                            publish_clocked_pcm(engine, from_epoch, &mut pcm, &cancel, 1.0, &mut None);
                            pcm.is_empty()
                        }
                        2 => {
                            let mut plan = AutoMixPlan::gapless(10.0);
                            plan.strategy = TransitionStrategy::SmoothEnergyFade;
                            plan.mix_duration_sec = 0.02;
                            let mut a = ClockedPcm::default();
                            a.extend(vec![0.25; 8], 1.0);
                            let mut mix = DualDeckMix {
                                spec: StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch,
                                    src: "b.wav".into(), proxy: None, headers: None,
                                    meta: PreloadTrackMeta::default(), plan: None, ..Default::default() },
                                mixer: AutoMixTransitionMixer::new(48000, plan.clone(), 1.0, 1.0),
                                b_mixer: AutoMixTransitionMixer::new(48000, plan.clone(), 1.0, 1.0), b_relative_gain: 1.0, plan,
                                deck_b: test_seek_decoder(), deck_b_io: DeckIoCancel::new(to_epoch),
                                deck_b_pipeline: DspPipeline::new(48000, 48000),
                                deck_a_q: ClockedPcm::default(), a_loop_extender: None, deck_b_q: ClockedPcm::default(),
                                b_clock: SourceClock::new(0.0, 48000), b_eof: false, b_duration_ms: 20_000,
                                a_replay_gain: None, b_replay_gain: None,
                                                effective_b_start_sec: 0.0, b_consumed_sec: 0.0,
                                total_frames: 8, handoff_frame: 4, rendered_frames: 0,
                                last_a_rate: 1.0, last_b_rate: 1.0,
                                pending: Some(MixBlock { a: a.clone(), b: a, out: vec![0.25; 8], b_out: vec![0.0; 8], b_position_sec: 0.01 }),
                            };
                            mix.publish_block(engine, &cancel)
                        }
                        _ => {
                            let spec = StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch,
                                src: "b.wav".into(), proxy: None, headers: None,
                                meta: PreloadTrackMeta::default(), plan: None, ..Default::default() };
                            queue_gapless_handoff(engine, &spec, 2, 20_000, None, false, &[0.25; 8], &cancel) == Some(8)
                        }
                    };
                    let _ = done_tx.send(completed);
                });
                let result = done_rx.recv_timeout(Duration::from_secs(2));
                drop(boundaries);
                drop(consumer);
                assert!(result.expect("PCM publisher blocked on a real-time consumer mutex"), "publisher {publisher} did not publish");
            });
            assert_eq!(engine.shared.published_frames_total.load(Ordering::Acquire), if publisher == 1 { 10 } else { 6 });
            assert_eq!(engine.shared.rendered_frames_total.load(Ordering::Acquire), 0);
            let boundaries = engine.shared.boundary_queue.lock();
            if publisher == 0 { assert!(boundaries.is_empty()); }
            if publisher == 2 {
                assert!(!boundaries.iter().any(|b| matches!(b.kind, BoundaryKind::AutoMixRate { .. })), "non-beatmatched mixes need no rate boundaries");
            }
            if publisher == 3 {
                assert!(boundaries.iter().any(|b| b.at_frame == 2 && matches!(b.kind, BoundaryKind::GaplessHandoff { .. })));
            }
        }
    }

    #[test]
    fn gapless_absolute_boundary_includes_in_flight_callback_frames() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        let from_epoch = engine.load("a.wav".into(), None, None, false);
        let to_epoch = engine.preload_next("b.wav".into(), None, None);
        shared.loading.store(false, Ordering::Release);
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        push_pcm_blocking(engine, &fixture.rx, from_epoch, &cancel, &[0.2; 12]);
        // Two A frames are in the callback's scratch but not clocked yet. They
        // are absent from occupied_len(), and still precede B's exact boundary.
        let mut in_flight = [0.0; 4];
        assert_eq!(shared.cons_pcm.lock().as_mut().unwrap().pop_slice(&mut in_flight), 4);
        let spec = StagedNextSpec { for_epoch: from_epoch, next_epoch: to_epoch,
            src: "b.wav".into(), proxy: None, headers: None,
            meta: PreloadTrackMeta::default(), plan: None, ..Default::default() };
        assert_eq!(queue_gapless_handoff(engine, &spec, 6, 20_000, None, false, &[0.4; 6], &cancel), Some(6));
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), 6);
        assert_eq!(shared.published_frames_total.load(Ordering::Acquire), 9);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), from_epoch);
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = 1.0;
        render.advance_position(shared, 2);
        shared.rendered_frames_total.fetch_add(2, Ordering::Release);
        let mut out = [0.0; 12];
        render_and_collect_delayed_pcm(&mut render, &mut out, shared, &engine.event_tx);
        assert_eq!(&out[..8], &[0.2; 8]);
        assert_eq!(&out[8..], &[0.4; 4]);
        assert_eq!(shared.load_epoch.load(Ordering::Acquire), to_epoch);
        assert_eq!(shared.position_us.load(Ordering::Acquire), 41, "only B's two audible frames advance its clock");
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), 8);
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
    }

    #[test]
    fn clocked_pcm_wrapped_unity_and_rate_deadband_preserve_absolute_indices() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        let mut samples = VecDeque::with_capacity(17);
        let capacity = samples.capacity();
        samples.extend((0..capacity).map(|i| i as f32 * 0.001));
        samples.drain(..capacity - 7);
        samples.extend((0..9).map(|i| i as f32 * 0.002));
        assert_eq!(samples.as_slices().0.len(), 7, "exercise a wrap between stereo samples");
        let expected: Vec<_> = samples.iter().copied().collect();
        let mut pcm = ClockedPcm { samples, clock: VecDeque::from([PcmClockSpan { frames: 8, rate: 1.0 }]) };
        publish_clocked_pcm(engine, 0, &mut pcm, &cancel, 1.0, &mut None);
        assert!(pcm.is_empty());
        assert_eq!(pcm.samples.capacity(), capacity);
        assert!(shared.boundary_queue.lock().is_empty());
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = 1.0;
        let mut out = vec![0.0; expected.len()];
        render_and_collect_delayed_pcm(&mut render, &mut out, shared, &engine.event_tx);
        assert_eq!(out, expected);
        pcm.extend(vec![0.25; 4000], 1.04);
        pcm.extend(vec![0.25; 4], 1.040_05); // Inside the rate-boundary deadband.
        pcm.extend(vec![0.25; 4], 1.0);
        while !pcm.is_empty() { publish_clocked_pcm(engine, 0, &mut pcm, &cancel, 1.0, &mut None); }
        assert_eq!(shared.published_frames_total.load(Ordering::Acquire), 2012);
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), 8);
        {
            let boundaries = shared.boundary_queue.lock();
            assert_eq!(boundaries.len(), 2, "each distinct audible rate requires exactly one boundary");
            assert_eq!(boundaries[1].at_frame, 2010);
            assert!(matches!(boundaries[1].kind, BoundaryKind::PlaybackRate { rate, .. } if rate == 1.0));
        }
        render.render_stereo_f32(&mut vec![0.0; 4008], shared, &engine.event_tx);
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), 2012);
        assert_eq!(shared.mix_effective_rate_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
        assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
    }

    #[test]
    fn eof_recheck_preserves_pcm_published_after_an_empty_callback_snapshot() {
        let mut fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let consumer = shared.cons_pcm.lock();
        let ring_empty_snapshot = consumer.as_ref().unwrap().is_empty();
        assert!(ring_empty_snapshot);
        // Deterministically interleave a completed publication between the
        // callback's empty snapshot and its final EOF recheck.
        {
            let mut producer = engine.prod_pcm.lock();
            let _boundaries = shared.boundary_queue.lock();
            shared.push_pcm(producer.as_mut().unwrap(), &[0.4; 8]);
            shared.decode_eof.store(true, Ordering::Release);
        }
        assert!(!shared.try_finish_if_drained(&engine.event_tx));
        assert!(!shared.ended_emitted.load(Ordering::Acquire));
        assert!(shared.playing.load(Ordering::Acquire));
        drop(consumer);
        assert!(fixture.events.try_recv().is_err());
        let mut render = StereoRenderState::new(48000);
        let mut out = [0.0; 8];
        render_and_collect_delayed_pcm(&mut render, &mut out, shared, &engine.event_tx);
        assert!(out.iter().all(|sample| *sample > 0.0));
        // EOF publication no longer depends on the non-realtime editable shadow.
        let boundaries = shared.boundary_queue.lock();
        assert!(shared.try_finish_if_drained(&engine.event_tx));
        drop(boundaries);
        render.render_stereo_f32(&mut out, shared, &engine.event_tx);
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::Ended { epoch: 0 }));
        assert!(!shared.try_finish_if_drained(&engine.event_tx), "EOF must emit only once");
    }

    #[test]
    fn underrun_recovery_ramps_gain_from_zero_without_step_click() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        let mut render = StereoRenderState::new(48000);
        assert!(render.pop_scratch.capacity() >= 8192 && render.tap_scratch.capacity() >= 8192);
        let latency = render.limiter.latency_frames();
        let warm_frames = latency + 4;
        render.gain_cur = 1.0;
        push_pcm_blocking(engine, &fixture.rx, 0, &cancel, &vec![0.8; warm_frames * 2]);
        let mut underrun = vec![0.0; (warm_frames + latency + 64) * 2];
        render.render_stereo_f32(&mut underrun, shared, &engine.event_tx);
        assert_eq!(&underrun[latency * 2..(latency + warm_frames) * 2], &vec![0.8; warm_frames * 2][..]);
        assert_eq!(&underrun[underrun.len() - 2..], &[0.0, 0.0]);
        assert_eq!(render.gain_cur, 0.0);
        assert_eq!((render.last_out_l, render.last_out_r), (0.0, 0.0));
        let resumed_frames = latency + 128;
        push_pcm_blocking(engine, &fixture.rx, 0, &cancel, &vec![0.8; resumed_frames * 2]);
        let mut resumed = vec![0.0; resumed_frames * 2];
        render.render_stereo_f32(&mut resumed, shared, &engine.event_tx);
        assert!(resumed[..latency * 2].iter().all(|sample| *sample == 0.0), "stale limiter delay survived underrun reset");
        let resumed = &resumed[latency * 2..];
        assert_eq!(resumed[0], 0.8 * 0.015);
        assert!(resumed[0] > 0.0 && resumed[0] < 0.05, "recovery stepped from silence to {}", resumed[0]);
        assert!(resumed.chunks_exact(2).all(|frame| frame[0] == frame[1]));
        assert!(resumed.windows(3).step_by(2).all(|s| s[2] >= s[0] && s[2] - s[0] < 0.02));
        let rendered = (warm_frames + resumed_frames) as u64;
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), rendered);
        assert_eq!(shared.published_frames_total.load(Ordering::Acquire), rendered);
    }

    #[test]
    fn non_eof_short_underrun_drains_limiter_pcm_instead_of_dropping_it() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        let mut render = StereoRenderState::new(48000);
        let latency = render.limiter.latency_frames();
        assert!(latency > 100, "48 kHz lookahead must exceed 100 frames");
        render.gain_cur = 1.0;
        let short_frames = 100;
        let input: Vec<f32> = [0.5_f32, -0.5_f32].repeat(short_frames);
        push_pcm_blocking(engine, &fixture.rx, 0, &cancel, &input);
        let mut out = vec![0.0; 512 * 2];
        render.render_stereo_f32(&mut out, shared, &engine.event_tx);
        assert_eq!(&out[latency * 2..(latency + short_frames) * 2], &input[..]);
        assert_eq!(&out[out.len() - 2..], &[0.0, 0.0]);
        assert_eq!(render.gain_cur, 0.0);
        assert_eq!(render.limiter_pending_frames, 0);
        assert_eq!(shared.rendered_frames_total.load(Ordering::Acquire), short_frames as u64);
    }

    #[test]
    fn consumer_lock_contention_drains_limiter_pcm_without_discarding_it() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        let mut render = StereoRenderState::new(48000);
        let latency = render.limiter.latency_frames();
        render.gain_cur = 1.0;
        let warm_frames = latency;
        let warm: Vec<f32> = [0.4_f32, -0.4_f32].repeat(warm_frames);
        push_pcm_blocking(engine, &fixture.rx, 0, &cancel, &warm);
        let mut first = vec![0.0; warm_frames * 2];
        render.render_stereo_f32(&mut first, shared, &engine.event_tx);
        assert_eq!(render.limiter_pending_frames, latency);
        let _held_consumer = shared.cons_pcm.lock();
        let mut contended = vec![0.0; (latency + 64) * 2];
        render.render_stereo_f32(&mut contended, shared, &engine.event_tx);
        assert_eq!(&contended[..latency * 2], &warm[..]);
        assert_eq!(&contended[contended.len() - 2..], &[0.0, 0.0]);
        assert_eq!(render.limiter_pending_frames, 0);
    }

    #[test]
    fn pause_and_resume_preserves_active_post_mix_level_release() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let shared = &engine.shared;
        shared.playing.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        let mut render = StereoRenderState::new(48000);
        render.pcm_reset_seq = shared.pcm_reset_seq.load(Ordering::Acquire);
        render.gain_cur = 0.5;
        render.start_level_match_release(0.5, 4000);
        push_pcm_blocking(engine, &fixture.rx, 0, &cancel, &vec![0.8; 1000 * 2]);
        let mut before_pause = vec![0.0; 500 * 2];
        render.render_stereo_f32(&mut before_pause, shared, &engine.event_tx);
        let level_before_pause = render.level_match_cur;
        let remaining_before_pause = render.level_match_remaining;
        assert!(level_before_pause > 0.5 && level_before_pause < 0.7);
        assert_eq!(remaining_before_pause, 3500);

        shared.playing.store(false, Ordering::Release);
        render.render_stereo_f32(&mut vec![0.0; 128 * 2], shared, &engine.event_tx);
        assert_eq!(render.level_match_cur, level_before_pause);
        assert_eq!(render.level_match_remaining, remaining_before_pause);

        shared.playing.store(true, Ordering::Release);
        let mut after_resume = vec![0.0; 500 * 2];
        render.render_stereo_f32(&mut after_resume, shared, &engine.event_tx);
        assert_eq!(render.level_match_remaining, 3000);
        assert!(render.level_match_cur > level_before_pause && render.level_match_cur < 0.75);
    }

    #[test]
    fn automix_finish_tempo_preserves_buffered_spectral_frames_without_dropout() {
        for tempo in [0.96, 1.04] {
            for buffered_frames in [100, 2000] {
                let mut pipeline = DspPipeline::new(8000, 8000);
                pipeline.set_tempo_override(tempo);
                let mut reference = SpectralTimeScaler::new(8000);
                reference.set_speed(tempo);
                let tone = |frame: usize| {
                    let x = 0.3 * (std::f64::consts::TAU * 110.0 * frame as f64 / 8000.0).sin() as f32;
                    [x, -x]
                };
                let mut input: Vec<f32> = (0..buffered_frames).flat_map(tone).collect();
                let mut expected = reference.process_interleaved(&input, false);
                let mut queued = ClockedPcm::default();
                queued.extend(pipeline.process_chunk(&mut input), tempo as f32);
                assert!(!pipeline.scaler.is_bypass(), "fixture must leave spectral lookahead buffered");
                let before = queued.samples.clone();
                queued.finish_tempo(&mut pipeline); // Deck B's MixEnd path, NOT EOF.
                assert_eq!(pipeline.tempo_override, 1.0);
                assert_eq!(queued.samples, before, "MixEnd must not append an EOF fade or discard lookahead");
                assert!(!pipeline.scaler.is_bypass(), "unity must drain the buffered spectral tail first");
                reference.set_speed(1.0);
                let mut source_frame = buffered_frames;
                let mut dry_suffix = Vec::new();
                // Tiny packets must finish both cold startup and the finite
                // spectral-to-dry bridge without flushing or dropping lookahead.
                for _ in 0..40 {
                    let mut next: Vec<f32> = (source_frame..source_frame + 137).flat_map(tone).collect();
                    source_frame += 137;
                    dry_suffix = next.clone();
                    let wanted = reference.process_interleaved(&next, false);
                    let actual = pipeline.process_chunk(&mut next);
                    if pipeline.scaler.is_bypass() {
                        assert_eq!(&actual[actual.len() - next.len()..], &next);
                    }
                    expected.extend(wanted);
                    queued.extend(actual, 1.0);
                }
                assert!(pipeline.scaler.is_bypass());
                assert!(reference.is_bypass());
                let actual: Vec<_> = queued.samples.into_iter().collect();
                assert_eq!(actual, expected, "MixEnd must match a non-flushing spectral unity bridge");
                assert_eq!(&actual[actual.len() - dry_suffix.len()..], &dry_suffix);
                assert!(actual.iter().all(|sample| sample.is_finite()));
                for window in actual.chunks_exact(160) {
                    let rms = (window.iter().map(|x| x * x).sum::<f32>() / window.len() as f32).sqrt();
                    assert!(rms > 0.12, "tempo exit produced a silence gap: rms={rms}");
                }
                let max_step = actual.chunks_exact(2).map(|s| s[0]).collect::<Vec<_>>()
                    .windows(2).map(|s| (s[1] - s[0]).abs()).fold(0.0_f32, f32::max);
                assert!(max_step < 0.08, "tempo exit clicked: {max_step}");
                assert!(pipeline.flush_tail().is_empty(), "EOF must not duplicate the drained tail");
                let mut next = [0.125, -0.25, 0.25, -0.125];
                assert_eq!(pipeline.process_chunk(&mut next), next);
            }
        }
    }

    #[test]
    fn rebuilt_stream_activates_during_active_seek_but_only_prepares_when_paused() {
        // Active seek: playback intent remains true, regardless of seeking state.
        assert!(should_activate_rebuilt_stream(true, false, true));
        assert!(should_activate_rebuilt_stream(true, true, true));
        assert!(!should_activate_rebuilt_stream(false, true, false));
        assert!(!should_activate_rebuilt_stream(false, false, false));
        assert!(should_activate_rebuilt_stream(false, true, true));
    }

    #[test]
    fn dsp_sync_updates_hardware_rate_before_seek_prebuffering() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        let mut pipeline = DspPipeline::new(48000, 48000);
        pipeline.sync_params(engine);
        assert_eq!(pipeline.out_sr, 48000);

        engine.shared.out_sample_rate.store(96000, Ordering::Release);
        engine.shared.dsp_dirty.fetch_add(1, Ordering::Release);
        pipeline.sync_params(engine);
        pipeline.reset();
        assert_eq!(pipeline.out_sr, 96000);
        assert_eq!(pipeline.last_dsp_ver, 1);

        let mut input = vec![0.25; 4800 * 2];
        let mut output = pipeline.process_chunk(&mut input);
        output.extend(pipeline.resampler.process_interleaved(&[], true));
        assert!(output.iter().all(|sample| sample.is_finite()));
        assert!((9200..10000).contains(&(output.len() / 2)));
    }

    #[test]
    fn seek_safe_tail_flush_enqueues_pcm_while_seeking() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.seeking.store(true, Ordering::Release);
        engine.shared.out_sample_rate.store(44100, Ordering::Release);
        let cancel = AtomicBool::new(false);

        for abort_on_seeking in [true, false] {
            let mut pipeline = DspPipeline::new(48000, 44100);
            pipeline.sync_params(engine);
            // Less than a resampler block: all output is deferred until the tail flush.
            assert!(pipeline.process_chunk(&mut [0.25; 64]).is_empty());
            flush_dsp_tail_pipeline(
                engine,
                &fixture.rx,
                0,
                &cancel,
                &mut pipeline,
                abort_on_seeking,
            );
            let occupied = engine.prod_pcm.lock().as_ref().unwrap().occupied_len();
            if abort_on_seeking {
                assert_eq!(occupied, 0);
            } else {
                assert!(occupied > 0);
                let mut pcm = vec![0.0; occupied];
                assert_eq!(
                    engine
                        .shared
                        .cons_pcm
                        .lock()
                        .as_mut()
                        .unwrap()
                        .pop_slice(&mut pcm),
                    occupied
                );
                assert!(pcm.iter().all(|sample| sample.is_finite()));
                assert!(pcm.iter().any(|sample| sample.abs() > 0.01));
            }
        }
        assert!(engine.shared.seeking.load(Ordering::Acquire));
    }

    #[test]
    fn seek_safe_enqueue_still_aborts_on_cancellation_or_epoch_change() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.seeking.store(true, Ordering::Release);
        let cancel = AtomicBool::new(true);
        push_pcm_blocking_inner(engine, &fixture.rx, 0, &cancel, &[0.25; 8], false);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 0);

        cancel.store(false, Ordering::Relaxed);
        engine.shared.decode_epoch.store(1, Ordering::Release);
        push_pcm_blocking_inner(engine, &fixture.rx, 0, &cancel, &[0.25; 8], false);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 0);
    }

    #[test]
    fn seek_safe_enqueue_returns_when_full_and_preserves_control_commands() {
        let fixture = TestEngine::new();
        let engine = &fixture.engine;
        engine.shared.seeking.store(true, Ordering::Release);
        let cancel = AtomicBool::new(false);
        {
            let mut guard = engine.prod_pcm.lock();
            let prod = guard.as_mut().unwrap();
            let vacant = prod.vacant_len();
            assert_eq!(engine.shared.push_pcm(prod, &vec![0.25; vacant]), vacant);
        }
        for cmd in [
            DecodeCmd::Seek { epoch: 1, sec: 2.0 },
            DecodeCmd::Stop { epoch: 0 },
            DecodeCmd::Load {
                epoch: 1,
                src: String::new(),
                proxy: None,
                headers: None,
                auto_play: false,
                cancel: Arc::new(AtomicBool::new(false)),
                cancel_notify: Arc::new(Notify::new()),
            },
            DecodeCmd::Shutdown,
        ] {
            let expected = std::mem::discriminant(&cmd);
            engine.decode_tx.send(cmd).unwrap();
            push_pcm_blocking_inner(engine, &fixture.rx, 0, &cancel, &[0.5; 8], false);
            let pending = fixture
                .rx
                .try_recv()
                .expect("control command must be preserved");
            assert_eq!(std::mem::discriminant(&pending), expected);
        }
        // Seeking prevents draining even with logical playback; neither state may hang.
        for playing in [false, true] {
            engine.shared.playing.store(playing, Ordering::Release);
            push_pcm_blocking_inner(engine, &fixture.rx, 0, &cancel, &[0.5; 8], false);
        }
    }

    #[test]
    fn stream_rebuild_attempts_immediately_then_backs_off_for_500ms() {
        let first = Instant::now();
        assert!(stream_rebuild_due(None, first));
        assert!(!stream_rebuild_due(Some(first), first));
        assert!(!stream_rebuild_due(Some(first), first + Duration::from_millis(499)));
        assert!(stream_rebuild_due(Some(first), first + Duration::from_millis(500)));
    }

    #[test]
    fn stream_rebuild_backoff_restarts_after_each_retry() {
        let first = Instant::now();
        let retry = first + Duration::from_millis(512);
        assert!(stream_rebuild_due(Some(first), retry));
        assert!(!stream_rebuild_due(Some(retry), retry + Duration::from_millis(499)));
        assert!(stream_rebuild_due(Some(retry), retry + Duration::from_millis(500)));
    }

    #[test]
    fn perceptual_volume_curve_endpoints_and_midpoint() {
        assert_eq!(perceptual_volume_gain(0.0), 0.0);
        assert_eq!(perceptual_volume_gain(-0.5), 0.0);
        assert_eq!(perceptual_volume_gain(1.0), 1.0);
        assert_eq!(perceptual_volume_gain(1.5), 1.0);
        assert!((perceptual_volume_gain(0.5) - 0.25).abs() < 1e-6);
        assert!((perceptual_volume_gain(0.2) - 0.04).abs() < 1e-6);
        assert!(perceptual_volume_gain(0.01) > 0.0);
    }

    #[test]
    fn allocate_ring_buffer_rewinds_pending_gapless_and_automix_ownership_to_audible_epoch() {
        for is_automix in [false, true] {
            let fixture = TestEngine::new();
            let engine = Arc::clone(&fixture.engine);
            let shared = &engine.shared;
            let from_epoch = engine.load("a.wav".into(), None, None, false);
            let to_epoch = engine.preload_next("b.wav".into(), None, None);
            shared.loading.store(false, Ordering::Release);
            shared.playing.store(true, Ordering::Release);
            shared.decode_epoch.store(to_epoch, Ordering::Release);
            if is_automix {
                *shared.mix_rollback.lock() = Some(MixRollback {
                    from_epoch,
                    to_epoch,
                    start_frame: 0,
                    first_backup_frame: 0,
                    a_pcm: ClockedPcm::default(),
                    b_pcm: ClockedPcm::default(),
                    mix_pcm: VecDeque::new(), b_mix_pcm: VecDeque::new(), b_corrections: VecDeque::new(),
                    previous_b_correction: 1.0, replay_gain: None,
                });
                shared.mix_rg_override.store(true, Ordering::Release);
            } else {
                let mut boundaries = shared.boundary_queue.lock();
                shared.enqueue_boundary_at(
                    &mut boundaries,
                    128,
                    BoundaryKind::GaplessHandoff {
                        from_epoch,
                        to_epoch,
                        next_duration_ms: 50_000,
                        next_rg_gain: 1.0,
                        next_replay_gain: None,
                    },
                    &engine.event_tx,
                );
            }

            // Sample-rate rebuild clears the ringbuffer while A is still audible.
            engine.allocate_ring_buffer(48_000);
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), from_epoch);
            assert_eq!(
                shared.decode_epoch.load(Ordering::Acquire),
                from_epoch,
                "is_automix={is_automix}: decode_epoch must rewind to audible track A"
            );
            assert_eq!(shared.next_preload_epoch.load(Ordering::Acquire), 0);
            assert!(!shared.mix_rg_override.load(Ordering::Acquire));
            assert!(shared.boundary_queue.lock().is_empty());
            assert_eq!(shared.next_boundary_frame.load(Ordering::Acquire), u64::MAX);
        }
    }

    #[test]
    fn perceptual_volume_curve_rejects_nan_and_handles_infinities() {
        assert_eq!(perceptual_volume_gain(f32::NAN), 0.0);
        assert_eq!(perceptual_volume_gain(f32::NEG_INFINITY), 0.0);
        assert_eq!(perceptual_volume_gain(f32::INFINITY), 1.0);
        assert!((perceptual_volume_gain(0.9999) - 1.0).abs() < 1e-6);
        assert_eq!(perceptual_volume_gain(0.0001), 0.0);
    }
}
