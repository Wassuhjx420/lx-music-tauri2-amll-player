use std::collections::HashMap;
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

use crate::audio::dsp::{
    compute_replay_gain_linear, soft_limit_sample, BiquadEq, FftConvolver, ReplayGainMode,
    ResampleStage, SpectrumAnalyser, StereoPanner, WsolaTimeScaler,
};
use crate::audio::mf_decoder::{MfAudioDecoder, MfPacketResult};
use crate::audio::source::{open_audio_source, resolve_local_path, OpenedSource, StreamedMediaSource};
use crate::audio::wasapi_exclusive::WasapiExclusiveStream;
use crate::audio_proxy::AudioProxy;
use crate::http_bridge::ProxyConfig;
use crate::local_meta::{read_replay_gain, ReplayGainInfo};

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
    pub status: PlaybackStatus,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playback_rate: f32,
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

#[derive(Debug)]
struct GaplessPendingHandoff {
    from_epoch: u64,
    to_epoch: u64,
    remaining_frames: u64,
    next_duration_ms: u64,
    next_rg_gain: f32,
    next_replay_gain: Option<ReplayGainInfo>,
}

struct StagedNextSpec {
    for_epoch: u64,
    next_epoch: u64,
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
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
    gapless_pending: Mutex<Option<GaplessPendingHandoff>>,
    gapless_countdown_frames: AtomicU64,
    next_decode_eof: AtomicBool,
    rg_gain_bits: AtomicU32,
    rg_config: Mutex<ReplayGainConfig>,
    current_track_rg: Mutex<Option<ReplayGainInfo>>,
    duration_ms: AtomicU64,
    position_us: AtomicU64,
    out_sample_rate: AtomicU32,
    spectrum_low_freq: AtomicBool,
    spectrum_full_bins: AtomicBool,
    dsp_dirty: AtomicU64,
    dsp: Mutex<DspParams>,
    cons_pcm: Mutex<Option<HeapCons<f32>>>,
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

    fn set_track_replay_gain(&self, epoch: u64, info: Option<ReplayGainInfo>) {
        let _pending = self.gapless_pending.lock();
        if self.load_epoch.load(Ordering::Acquire) != epoch {
            return;
        }
        let config = self.rg_config.lock();
        let gain = config.gain(info.as_ref());
        *self.current_track_rg.lock() = info;
        self.rg_gain_bits.store(gain.to_bits(), Ordering::Release);
    }

    // Serialize EOF publication with the one render callback committing a handoff.
    fn set_decoder_eof(&self, epoch: u64, eof: bool) {
        let pending = self.gapless_pending.lock();
        if self.decode_epoch.load(Ordering::Acquire) != epoch {
            return;
        }
        if pending.as_ref().is_some_and(|p| p.to_epoch == epoch) {
            self.next_decode_eof.store(eof, Ordering::Release);
        } else if self.load_epoch.load(Ordering::Acquire) == epoch {
            self.decode_eof.store(eof, Ordering::Release);
        }
    }

    // Caller owns gapless_pending and the PCM consumer. No decoding or device work here.
    fn commit_gapless_handoff(
        &self,
        mut handoff: GaplessPendingHandoff,
        event_tx: &tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) -> bool {
        if self.load_epoch.load(Ordering::Acquire) != handoff.from_epoch
            || self.decode_epoch.load(Ordering::Acquire) != handoff.to_epoch
        {
            return false;
        }
        handoff.remaining_frames = 0;
        self.position_us.store(0, Ordering::Release);
        self.duration_ms.store(handoff.next_duration_ms, Ordering::Release);
        *self.current_track_rg.lock() = handoff.next_replay_gain;
        self.rg_gain_bits.store(handoff.next_rg_gain.to_bits(), Ordering::Release);
        self.decode_eof.store(self.next_decode_eof.load(Ordering::Acquire), Ordering::Release);
        self.ended_emitted.store(false, Ordering::Release);
        self.waiting_emitted.store(false, Ordering::Release);
        self.load_epoch.store(handoff.to_epoch, Ordering::Release);
        let _ = event_tx.send(AudioInternalEvent::GaplessTransition {
            from_epoch: handoff.from_epoch,
            to_epoch: handoff.to_epoch,
            duration_ms: handoff.next_duration_ms,
        });
        true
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
    prod_pcm: Mutex<Option<HeapProd<f32>>>,
    stream_holder: Mutex<StreamHolder>,
    event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
}

impl AudioEngine {
    pub fn new(
        audio_proxy: Arc<AudioProxy>,
        event_tx: tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) -> Arc<Self> {
        let (spec_prod, spec_cons) = HeapRb::<f32>::new(8192).split();
        let shared = Arc::new(AudioShared {
            volume_bits: AtomicU32::new(1.0_f32.to_bits()),
            muted: AtomicBool::new(false),
            playback_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
            playing: AtomicBool::new(false),
            has_source: AtomicBool::new(false),
            loading: AtomicBool::new(false),
            seeking: AtomicBool::new(false),
            decode_eof: AtomicBool::new(false),
            ended_emitted: AtomicBool::new(false),
            waiting_emitted: AtomicBool::new(false),
            status_code: AtomicU8::new(0),
            error_code: AtomicU32::new(0),
            load_epoch: AtomicU64::new(0),
            decode_epoch: AtomicU64::new(0),
            next_epoch_counter: AtomicU64::new(0),
            next_preload_epoch: AtomicU64::new(0),
            gapless_enabled: AtomicBool::new(true),
            gapless_pending: Mutex::new(None),
            gapless_countdown_frames: AtomicU64::new(0),
            next_decode_eof: AtomicBool::new(false),
            rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
            rg_config: Mutex::new(ReplayGainConfig::default()),
            current_track_rg: Mutex::new(None),
            duration_ms: AtomicU64::new(0),
            position_us: AtomicU64::new(0),
            out_sample_rate: AtomicU32::new(48000),
            spectrum_low_freq: AtomicBool::new(false),
            spectrum_full_bins: AtomicBool::new(false),
            dsp_dirty: AtomicU64::new(0),
            dsp: Mutex::new(DspParams::default()),
            cons_pcm: Mutex::new(None),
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
        // 2000ms stereo f32 ring buffer (~768 KiB at 48kHz) cushions decode/resampling & HTTP chunk jitter
        let frames = ((out_sr as usize) * 2).max(16384);
        let rb = HeapRb::<f32>::new(frames * 2);
        let (prod, cons) = rb.split();
        *self.prod_pcm.lock() = Some(prod);
        *self.shared.cons_pcm.lock() = Some(cons);
    }

    fn ensure_stream_prepared(&self) -> Result<(), String> {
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

        if let Some(ref mut cons) = *self.shared.cons_pcm.lock() {
            cons.clear();
        }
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
        if let Some(ref mut cons) = *self.shared.cons_pcm.lock() {
            cons.clear();
        }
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
        if !enabled {
            self.clear_next();
        }
    }

    pub fn set_replay_gain(&self, mode: String, pre_amp_db: f32, prevent_clipping: bool) {
        // Same lock order as the boundary callback: pending -> config -> current RG.
        let mut pending = self.shared.gapless_pending.lock();
        let mut config = self.shared.rg_config.lock();
        *config = ReplayGainConfig {
            mode: ReplayGainMode::parse(&mode),
            pre_amp_db: if pre_amp_db.is_nan() { 0.0 } else { pre_amp_db.clamp(-12.0, 12.0) },
            prevent_clipping,
        };
        let current = self.shared.current_track_rg.lock();
        self.shared.rg_gain_bits.store(config.gain(current.as_ref()).to_bits(), Ordering::Release);
        if let Some(next) = pending.as_mut() {
            next.next_rg_gain = config.gain(next.next_replay_gain.as_ref());
        }
    }

    pub fn preload_next(
        &self,
        src: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
    ) -> u64 {
        // Queue edits replace even a successor that has already been decoded.
        self.clear_next();
        let next_epoch = self.shared.next_epoch_counter.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.next_preload_epoch.store(next_epoch, Ordering::Release);
        let for_epoch = self.shared.load_epoch.load(Ordering::Acquire);
        let _ = self.decode_tx.send(DecodeCmd::PreloadNext { for_epoch, next_epoch, src, proxy, headers });
        next_epoch
    }

    pub fn clear_next(&self) {
        self.shared.next_preload_epoch.store(0, Ordering::Release);
        self.clear_pending_handoff();
        let _ = self.decode_tx.send(DecodeCmd::ClearNext);
    }

    fn clear_pending_handoff(&self) {
        // Only the control/decode threads block here. The renderer uses try_lock on
        // cons_pcm, and holds it until its popped frames and clock are committed.
        let mut producer = self.prod_pcm.lock();
        let mut consumer = self.shared.cons_pcm.lock();
        let mut pending = self.shared.gapless_pending.lock();
        let remaining = self.shared.gapless_countdown_frames.swap(0, Ordering::AcqRel);
        if let Some(handoff) = pending.take() {
            if self.shared.load_epoch.load(Ordering::Acquire) == handoff.from_epoch {
                self.shared.decode_epoch.store(handoff.from_epoch, Ordering::Release);
                // Remove queued B without discarding A's still-unplayed samples.
                if let (Some(prod), Some(cons)) = (producer.as_mut(), consumer.as_mut()) {
                    let keep_samples = (remaining.min((cons.occupied_len() / 2) as u64) as usize) * 2;
                    let mut tail = vec![0.0; keep_samples];
                    cons.pop_slice(&mut tail);
                    cons.clear();
                    prod.push_slice(&tail);
                }
                self.shared.decode_eof.store(true, Ordering::Release);
            }
        }
        self.shared.next_decode_eof.store(false, Ordering::Release);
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
            status: self.shared.status(),
            position_ms: self.shared.position_us.load(Ordering::Acquire) / 1000,
            duration_ms: self.shared.duration_ms.load(Ordering::Acquire),
            playback_rate: f32::from_bits(self.shared.playback_rate_bits.load(Ordering::Relaxed)),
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
    last_out_l: f32,
    last_out_r: f32,
    underrun_frames_acc: usize,
    waiting_hysteresis_frames: usize,
    frac_ns: f64,
    clock_epoch: u64,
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
            last_out_l: 0.0_f32,
            last_out_r: 0.0_f32,
            underrun_frames_acc: 0usize,
            waiting_hysteresis_frames: (sample_rate as usize / 10).max(512),
            frac_ns: 0.0_f64,
            clock_epoch: u64::MAX,
            tap_scratch: Vec::with_capacity(2048),
            pop_scratch: Vec::with_capacity(4096),
        }
    }

    fn advance_position(&mut self, shared: &AudioShared, frames: usize) {
        let rate = f32::from_bits(shared.playback_rate_bits.load(Ordering::Relaxed)) as f64;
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

    /// Renders interleaved stereo `f32` frames into `out_stereo` (`out_stereo.len() / 2` frames).
    fn render_stereo_f32(
        &mut self,
        out_stereo: &mut [f32],
        shared: &AudioShared,
        event_tx: &tokio_mpsc::UnboundedSender<AudioInternalEvent>,
    ) {
        let frames_total = out_stereo.len() / 2;
        if frames_total == 0 {
            return;
        }

        let is_playing = shared.playing.load(Ordering::Acquire)
            && !shared.loading.load(Ordering::Acquire)
            && !shared.seeking.load(Ordering::Acquire)
            && !shared.ended_emitted.load(Ordering::Acquire);
        let vol = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
        let muted = shared.muted.load(Ordering::Relaxed);
        let volume_gain = if is_playing && !muted {
            perceptual_volume_gain(vol)
        } else {
            0.0
        };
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
            self.underrun_frames_acc = 0;
            return;
        }

        let mut frames_popped = 0usize;
        let mut ring_empty_after = false;
        self.tap_scratch.clear();
        let need_spectrum = shared.spectrum_low_freq.load(Ordering::Relaxed)
            || shared.spectrum_full_bins.load(Ordering::Relaxed);

        // Keep this nonblocking consumer guard through rendering/clock updates.
        // A publisher can then snapshot exactly the A frames still in the ring,
        // without overlooking an in-flight callback's already-popped scratch data.
        let mut cons_guard = shared.cons_pcm.try_lock();
        if let Some(cons) = cons_guard.as_mut().and_then(|guard| guard.as_mut()) {
            let avail_frames = cons.occupied_len() / 2;
            let take_frames = avail_frames.min(frames_total);
            if take_frames > 0 {
                let needed_samples = take_frames * 2;
                if self.pop_scratch.len() < needed_samples {
                    self.pop_scratch.resize(needed_samples, 0.0);
                }
                let popped = cons.pop_slice(&mut self.pop_scratch[..needed_samples]);
                frames_popped = popped / 2;
            }
            ring_empty_after = cons.is_empty();
        }

        let mut frame_start = 0;
        while frame_start < frames_popped {
            let countdown = shared.gapless_countdown_frames.load(Ordering::Acquire);
            let segment_frames = if countdown > 0 {
                (frames_popped - frame_start).min(countdown as usize)
            } else {
                frames_popped - frame_start
            };
            let rg_gain = f32::from_bits(shared.rg_gain_bits.load(Ordering::Acquire));
            let target_gain = volume_gain * rg_gain;
            for frame_idx in frame_start..frame_start + segment_frames {
                let l = self.pop_scratch[frame_idx * 2];
                let r = self.pop_scratch[frame_idx * 2 + 1];
                // Smooth volume AND ReplayGain, including transitions inside a callback.
                self.gain_cur += (target_gain - self.gain_cur) * 0.015;
                if (target_gain - self.gain_cur).abs() < 1e-5 {
                    self.gain_cur = target_gain;
                }
                let out_l = soft_limit_sample(l * self.gain_cur);
                let out_r = soft_limit_sample(r * self.gain_cur);
                self.last_out_l = out_l;
                self.last_out_r = out_r;
                out_stereo[frame_idx * 2] = out_l;
                out_stereo[frame_idx * 2 + 1] = out_r;
                if need_spectrum {
                    let vis_g = if muted { 0.0 } else { vol * rg_gain };
                    self.tap_scratch.push(l * vis_g);
                    self.tap_scratch.push(r * vis_g);
                }
            }
            self.advance_position(shared, segment_frames);
            frame_start += segment_frames;
            if countdown > 0 {
                let before = shared.gapless_countdown_frames.fetch_sub(segment_frames as u64, Ordering::AcqRel);
                if before == segment_frames as u64 {
                    // The ONLY blocking handoff lock in the hardware callback:
                    // exactly after A's last frame, before B's first frame.
                    let mut pending = shared.gapless_pending.lock();
                    if let Some(handoff) = pending.take() {
                        debug_assert!(handoff.remaining_frames >= before);
                        if shared.commit_gapless_handoff(handoff, event_tx) {
                            self.frac_ns = 0.0;
                            self.clock_epoch = shared.load_epoch.load(Ordering::Acquire);
                        }
                    }
                }
            }
        }

        if frames_popped < frames_total {
            // Micro-fadeout over up to 32 frames on underrun/EOF so discontinuity never clicks
            let rem = frames_total - frames_popped;
            let fade = rem.min(32);
            if fade > 0 && (self.last_out_l.abs() > 1e-5 || self.last_out_r.abs() > 1e-5) {
                for step in 0..fade {
                    let k = 1.0 - ((step + 1) as f32 / fade as f32);
                    let frame_idx = frames_popped + step;
                    out_stereo[frame_idx * 2] = self.last_out_l * k;
                    out_stereo[frame_idx * 2 + 1] = self.last_out_r * k;
                }
                for s in &mut out_stereo[(frames_popped + fade) * 2..] {
                    *s = 0.0;
                }
            } else {
                for s in &mut out_stereo[frames_popped * 2..] {
                    *s = 0.0;
                }
            }
            self.last_out_l = 0.0;
            self.last_out_r = 0.0;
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
                let _ = event_tx.send(AudioInternalEvent::Playing { epoch });
            }
        } else if shared.decode_eof.load(Ordering::Acquire) && ring_empty_after {
            if !shared.ended_emitted.swap(true, Ordering::AcqRel) {
                shared.playing.store(false, Ordering::Release);
                shared.set_status(PlaybackStatus::Ended);
                let dur_us = shared.duration_ms.load(Ordering::Relaxed) * 1000;
                if dur_us > 0 {
                    shared.position_us.store(dur_us, Ordering::Relaxed);
                }
                let epoch = shared.load_epoch.load(Ordering::Relaxed);
                let _ = event_tx.send(AudioInternalEvent::Ended { epoch });
            }
        } else if !shared.decode_eof.load(Ordering::Acquire) {
            self.underrun_frames_acc = self.underrun_frames_acc.saturating_add(frames_total);
            if self.underrun_frames_acc >= self.waiting_hysteresis_frames
                && !shared.waiting_emitted.swap(true, Ordering::AcqRel)
            {
                let epoch = shared.load_epoch.load(Ordering::Relaxed);
                let _ = event_tx.send(AudioInternalEvent::Waiting { epoch });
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
    let mut stereo_scratch = Vec::<f32>::with_capacity(4096 * 2);

    device
        .build_output_stream(
            config,
            move |output: &mut [T], _: &OutputCallbackInfo| {
                let frames_total = output.len() / out_ch.max(1);
                if frames_total == 0 {
                    return;
                }
                let needed_samples = frames_total * 2;
                if stereo_scratch.len() < needed_samples {
                    stereo_scratch.resize(needed_samples, 0.0);
                }
                render_state.render_stereo_f32(
                    &mut stereo_scratch[..needed_samples],
                    &shared,
                    &event_tx,
                );
                for frame_idx in 0..frames_total {
                    let out_l = stereo_scratch[frame_idx * 2];
                    let out_r = stereo_scratch[frame_idx * 2 + 1];
                    write_stereo_frame(output, out_ch, frame_idx, out_l, out_r);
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
            | DecodeCmd::PreloadNext { .. } | DecodeCmd::ClearNext => continue,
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
    Samples { sample_rate: u32 },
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
                                return DecoderRead::Samples { sample_rate: sr };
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
        DecoderRead::Samples { sample_rate } => Ok(OpenedDecoder {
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
        DecoderRead::Samples { sample_rate } => Ok(OpenedDecoder {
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
    wsola: WsolaTimeScaler,
    resampler: ResampleStage,
    last_dsp_ver: u64,
    loaded_ir_ptr: Option<(usize, usize)>,
}

impl DspPipeline {
    fn new(in_sr: u32, out_sr: u32) -> Self {
        Self {
            in_sr: in_sr.max(8000),
            out_sr: out_sr.max(8000),
            eq: BiquadEq::new(in_sr),
            panner: StereoPanner::new(out_sr),
            convolver: FftConvolver::new(),
            wsola: WsolaTimeScaler::new(in_sr),
            resampler: ResampleStage::new(in_sr, out_sr),
            last_dsp_ver: u64::MAX,
            loaded_ir_ptr: None,
        }
    }

    fn reset(&mut self) {
        self.eq.reset();
        self.wsola.reset();
        self.resampler.reset();
        self.convolver.reset();
        self.panner.reset();
    }

    fn handle_input_sample_rate(&mut self, next_in_sr: u32, engine: &Arc<AudioEngine>) {
        let sr = next_in_sr.max(8000);
        if sr != self.in_sr {
            self.in_sr = sr;
            self.eq.set_sample_rate(sr);
            self.wsola = WsolaTimeScaler::new(sr);
            self.last_dsp_ver = u64::MAX; // force re-applying speed/rate settings cleanly
            self.sync_params(engine);
        }
    }

    fn sync_params(&mut self, engine: &Arc<AudioEngine>) {
        let cur_out_sr = engine.shared.out_sample_rate.load(Ordering::Relaxed);
        let dsp_ver = engine.shared.dsp_dirty.load(Ordering::Acquire);
        if dsp_ver == self.last_dsp_ver && cur_out_sr == self.out_sr {
            return;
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
            self.wsola.set_speed((rate / pitch) as f64);
            self.resampler.set_rates(self.in_sr, self.out_sr, pitch as f64);
        } else {
            self.wsola.set_speed(1.0);
            self.resampler.set_rates(self.in_sr, self.out_sr, rate as f64);
        }
        self.last_dsp_ver = snapshot.10.max(dsp_ver);
    }

    fn process_chunk(&mut self, stereo_buf: &mut [f32]) -> Vec<f32> {
        self.eq.process_interleaved(stereo_buf);
        let after_wsola = self.wsola.process_interleaved(stereo_buf, false);
        let mut out_pcm = self.resampler.process_interleaved(&after_wsola, false);
        self.convolver.process_interleaved(&mut out_pcm);
        self.panner.process_interleaved(&mut out_pcm);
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

struct PreviousTrack {
    epoch: u64,
    decoder: ActiveDecoder,
    pipeline: DspPipeline,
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
    let _consumer = engine.shared.cons_pcm.lock();
    let mut pending = engine.shared.gapless_pending.lock();
    let shared = &engine.shared;
    if cancel.load(Ordering::Acquire)
        || shared.decode_epoch.load(Ordering::Acquire) != spec.for_epoch
        || shared.load_epoch.load(Ordering::Acquire) != spec.for_epoch
        || !shared.gapless_enabled.load(Ordering::Acquire)
        || shared.seeking.load(Ordering::Acquire)
        || shared.ended_emitted.load(Ordering::Acquire)
        || pending.is_some()
        || shared.next_preload_epoch.compare_exchange(spec.next_epoch, 0, Ordering::AcqRel, Ordering::Acquire).is_err()
    {
        return None;
    }
    // A keeps draining during the open. Re-snapshot with the callback excluded:
    // the earlier EOF snapshot alone would put the transition late by the IO time.
    let remaining_frames = (producer.as_ref()?.occupied_len() / 2) as u64;
    debug_assert!(remaining_frames <= boundary_frames_before_open);
    let next_rg_gain = shared.rg_config.lock().gain(replay_gain.as_ref());
    shared.next_decode_eof.store(first_eof, Ordering::Release);
    shared.decode_epoch.store(spec.next_epoch, Ordering::Release);
    *pending = Some(GaplessPendingHandoff {
        from_epoch: spec.for_epoch,
        to_epoch: spec.next_epoch,
        remaining_frames,
        next_duration_ms: duration_ms,
        next_rg_gain,
        next_replay_gain: replay_gain,
    });
    shared.gapless_countdown_frames.store(remaining_frames.max(1), Ordering::Release);
    if remaining_frames == 0 {
        // No phantom A frame: transition before the very first B sample is queued.
        shared.gapless_countdown_frames.store(0, Ordering::Release);
        shared.commit_gapless_handoff(pending.take().unwrap(), &engine.event_tx);
    }
    Some(producer.as_mut()?.push_slice(first_pcm))
}

#[allow(clippy::too_many_arguments)]
fn run_track_session(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    mut epoch: u64,
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    auto_play: bool,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Option<DecodeCmd> {
    // Negotiate the device once; gapless successors never restart hardware or clear PCM.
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
    let mut pipeline = DspPipeline::new(opened.in_sr, out_sr);
    pipeline.sync_params(engine);
    let mut decode_done = opened.first_eof;
    let mut clean_eof = opened.first_eof;
    let mut stereo_buf = opened.first_pcm;
    let mut staged_next: Option<StagedNextSpec> = None;
    let mut previous_track: Option<PreviousTrack> = None;
    let mut pending_cmd = None;
    let mut startup = true;

    // An outgoing session may have pushed residual PCM after load() cleared it.
    if let Some(cons) = engine.shared.cons_pcm.lock().as_mut() {
        cons.clear();
    }
    if !stereo_buf.is_empty() {
        let pcm = pipeline.process_chunk(&mut stereo_buf);
        push_pcm_blocking(engine, rx, epoch, &cancel, &pcm);
    }
    if decode_done {
        flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
        engine.shared.set_decoder_eof(epoch, true);
    }

    'session: loop {
        if let Some(previous) = previous_track.as_ref() {
            if engine.shared.load_epoch.load(Ordering::Acquire) == epoch {
                // A is no longer audible; release its decoder/DSP off the audio thread.
                previous_track = None;
            } else if engine.shared.decode_epoch.load(Ordering::Acquire) == previous.epoch {
                // clear_next()/seek() cancelled a queued B. A's decoder is retained
                // until the boundary so a pre-boundary seek still targets A.
                let previous = previous_track.take().unwrap();
                epoch = previous.epoch;
                active = previous.decoder;
                pipeline = previous.pipeline;
                decode_done = true;
                clean_eof = true;
                stereo_buf.clear();
                staged_next = None;
            }
        }
        if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
            return drain_latest_control(rx);
        }

        while let Some(cmd) = pending_cmd.take().or_else(|| rx.try_recv().ok()) {
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch {
                // A seek/clear can restore A while this loop still owns B. Keep
                // the command until PreviousTrack has been restored above.
                pending_cmd = Some(cmd);
                continue 'session;
            }
            match cmd {
                c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => return Some(c),
                DecodeCmd::Stop { epoch: e } if e >= epoch => return None,
                DecodeCmd::Seek { epoch: e, sec } if e == epoch => {
                    staged_next = None;
                    apply_active_seek(engine, rx, epoch, &cancel, &mut active, sec, &mut pipeline, &mut stereo_buf, &mut decode_done);
                    clean_eof = decode_done;
                }
                DecodeCmd::PreloadNext { for_epoch, next_epoch, src, proxy, headers }
                    if for_epoch == epoch
                        && engine.shared.gapless_enabled.load(Ordering::Acquire)
                        && engine.shared.next_preload_epoch.load(Ordering::Acquire) == next_epoch =>
                {
                    staged_next = Some(StagedNextSpec { for_epoch, next_epoch, src, proxy, headers });
                }
                DecodeCmd::ClearNext => staged_next = None,
                DecodeCmd::Seek { .. } | DecodeCmd::Stop { .. } | DecodeCmd::Wake | DecodeCmd::PreloadNext { .. } => {}
            }
        }
        // A control call can cancel a handoff while its command is being drained.
        if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch {
            continue;
        }
        pipeline.sync_params(engine);
        let (vacant_samples, occupied_samples) = engine.prod_pcm.lock().as_ref()
            .map(|p| (p.vacant_len(), p.occupied_len())).unwrap_or((0, 0));

        if startup && (decode_done || occupied_samples >= (pipeline.out_sr as usize / 4) * 2) {
            // Pending seeks were applied while loading, so position-zero PCM cannot blip.
            if decode_done && staged_next.is_some() && engine.shared.gapless_enabled.load(Ordering::Acquire) {
                engine.shared.set_decoder_eof(epoch, false);
            }
            if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
                return drain_latest_control(rx);
            }
            engine.shared.loading.store(false, Ordering::Release);
            let _ = engine.event_tx.send(AudioInternalEvent::CanPlay { epoch, duration_ms });
            if engine.shared.playing.load(Ordering::Acquire) && auto_play {
                if let Err(e) = engine.ensure_stream_active() {
                    emit_decode_error(engine, epoch, 4, e);
                    return None;
                }
                engine.shared.set_status(PlaybackStatus::Playing);
                let _ = engine.event_tx.send(AudioInternalEvent::Playing { epoch });
            } else if engine.shared.status() == PlaybackStatus::Loading {
                engine.shared.set_status(PlaybackStatus::Paused);
            }
            startup = false;
            continue;
        }

        if !startup && decode_done && clean_eof && previous_track.is_none() {
            if let Some(spec) = staged_next.take() {
                if engine.shared.gapless_enabled.load(Ordering::Acquire)
                    && engine.shared.next_preload_epoch.load(Ordering::Acquire) == spec.next_epoch
                    && !engine.shared.ended_emitted.load(Ordering::Acquire)
                {
                    engine.shared.set_decoder_eof(epoch, false);
                    // The DSP tail has already been flushed exactly once at DecoderRead::Eof.
                    let boundary_frames = (engine.prod_pcm.lock().as_ref().map(|p| p.occupied_len()).unwrap_or(0) / 2) as u64;
                    match open_active_decoder(engine, &spec.src, &spec.proxy, &spec.headers, &cancel, &cancel_notify) {
                        Ok(mut next) => {
                            let rg = source_replay_gain(&spec.src);
                            let mut next_pipeline = DspPipeline::new(next.in_sr, pipeline.out_sr);
                            next_pipeline.sync_params(engine);
                            let first_pcm = next_pipeline.process_chunk(&mut next.first_pcm);
                            if let Some(pushed) = queue_gapless_handoff(engine, &spec, boundary_frames, next.duration_ms, rg, next.first_eof, &first_pcm, &cancel) {
                                previous_track = Some(PreviousTrack {
                                    epoch,
                                    decoder: std::mem::replace(&mut active, next.decoder),
                                    pipeline: std::mem::replace(&mut pipeline, next_pipeline),
                                });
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
                // Failure/stale/disabled successor: let A end normally, without an Error.
                engine.shared.set_decoder_eof(epoch, true);
            }
        }

        let paused_and_full = !engine.shared.playing.load(Ordering::Acquire)
            && occupied_samples >= (pipeline.out_sr as usize / 4) * 2;
        if decode_done || vacant_samples < 1024 || (!startup && paused_and_full) {
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(cmd) => pending_cmd = Some(cmd),
                Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                Err(std_mpsc::RecvTimeoutError::Disconnected) => return Some(DecodeCmd::Shutdown),
            }
            continue;
        }
        match active.next_stereo_chunk(&mut stereo_buf, &cancel) {
            DecoderRead::Samples { sample_rate } => {
                pipeline.handle_input_sample_rate(sample_rate, engine);
                let pcm = pipeline.process_chunk(&mut stereo_buf);
                push_pcm_blocking(engine, rx, epoch, &cancel, &pcm);
            }
            DecoderRead::Eof => {
                decode_done = true;
                clean_eof = true;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
                let will_handoff = staged_next.as_ref().is_some_and(|s| s.next_epoch == engine.shared.next_preload_epoch.load(Ordering::Acquire))
                    && previous_track.is_none() && engine.shared.gapless_enabled.load(Ordering::Acquire);
                engine.shared.set_decoder_eof(epoch, !will_handoff);
            }
            DecoderRead::Interrupted => return drain_latest_control(rx),
            DecoderRead::Fatal(e) => {
                eprintln!("[lx-audio] decode stream stopped: {e}");
                decode_done = true;
                clean_eof = false;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline, true);
                engine.shared.set_decoder_eof(epoch, true);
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
) {
    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Acquire) {
        return;
    }
    let seek_ok = active.seek(sec);
    if engine.shared.decode_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Acquire) {
        return;
    }
    if seek_ok {
        pipeline.sync_params(engine);
        pipeline.reset();
        if let Some(ref mut cons) = *engine.shared.cons_pcm.lock() {
            cons.clear();
        }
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
                DecoderRead::Samples { sample_rate } => {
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
        return;
    }
    engine.shared.seeking.store(false, Ordering::Release);
    let _ = engine.event_tx.send(AudioInternalEvent::Progress {
        epoch,
        position_ms: engine.shared.position_us.load(Ordering::Relaxed) / 1000,
        duration_ms: engine.shared.duration_ms.load(Ordering::Relaxed),
        playback_rate: f32::from_bits(engine.shared.playback_rate_bits.load(Ordering::Relaxed)),
        sent_unix_ms: crate::ipc_router::now_unix_ms(),
    });
    if engine.shared.playing.load(Ordering::Acquire) && !engine.shared.loading.load(Ordering::Acquire) {
        engine.shared.set_status(PlaybackStatus::Playing);
        let _ = engine.event_tx.send(AudioInternalEvent::Playing { epoch });
    }
}

fn flush_dsp_tail_pipeline(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    pipeline: &mut DspPipeline,
    abort_on_seeking: bool,
) {
    let wsola_tail = pipeline.wsola.process_interleaved(&[], true);
    let mut tail = pipeline.resampler.process_interleaved(&wsola_tail, true);
    pipeline.convolver.process_interleaved(&mut tail);
    pipeline.panner.process_interleaved(&mut tail);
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
            prod.push_slice(&data[offset..])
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
                let playback_rate =
                    f32::from_bits(engine.shared.playback_rate_bits.load(Ordering::Relaxed));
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

    struct TestEngine {
        engine: Arc<AudioEngine>,
        rx: std_mpsc::Receiver<DecodeCmd>,
        events: tokio_mpsc::UnboundedReceiver<AudioInternalEvent>,
        cache_dir: std::path::PathBuf,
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
            let shared = Arc::new(AudioShared {
                volume_bits: AtomicU32::new(1.0_f32.to_bits()),
                muted: AtomicBool::new(false),
                playback_rate_bits: AtomicU32::new(1.0_f32.to_bits()),
                playing: AtomicBool::new(false),
                has_source: AtomicBool::new(true),
                loading: AtomicBool::new(false),
                seeking: AtomicBool::new(false),
                decode_eof: AtomicBool::new(false),
                ended_emitted: AtomicBool::new(false),
                waiting_emitted: AtomicBool::new(false),
                status_code: AtomicU8::new(0),
                error_code: AtomicU32::new(0),
                load_epoch: AtomicU64::new(0),
                decode_epoch: AtomicU64::new(0),
                next_epoch_counter: AtomicU64::new(0),
                next_preload_epoch: AtomicU64::new(0),
                gapless_enabled: AtomicBool::new(true),
                gapless_pending: Mutex::new(None),
                gapless_countdown_frames: AtomicU64::new(0),
                next_decode_eof: AtomicBool::new(false),
                rg_gain_bits: AtomicU32::new(1.0_f32.to_bits()),
                rg_config: Mutex::new(ReplayGainConfig::default()),
                current_track_rg: Mutex::new(None),
                duration_ms: AtomicU64::new(0),
                position_us: AtomicU64::new(0),
                out_sample_rate: AtomicU32::new(48000),
                spectrum_low_freq: AtomicBool::new(false),
                spectrum_full_bins: AtomicBool::new(false),
                dsp_dirty: AtomicU64::new(0),
                dsp: Mutex::new(DspParams::default()),
                cons_pcm: Mutex::new(None),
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
            });
            engine.allocate_ring_buffer(48000);
            Self {
                engine,
                rx,
                events,
                cache_dir,
            }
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
            assert_eq!(engine.prod_pcm.lock().as_mut().unwrap().push_slice(&current_pcm), current_pcm.len());
            let spec = StagedNextSpec {
                for_epoch: from_epoch,
                next_epoch,
                src: "next.wav".into(),
                proxy: None,
                headers: None,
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
            let _ = std::fs::remove_dir_all(&self.cache_dir);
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
            render.render_stereo_f32(&mut first, shared, &engine.event_tx);
            assert_eq!(first, [0.25, -0.25, 0.25, -0.25]);
            assert_eq!(shared.gapless_countdown_frames.load(Ordering::Acquire), 1);
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
            assert_eq!(shared.position_us.load(Ordering::Acquire), 9_000_041);
            assert_eq!(shared.duration_ms.load(Ordering::Acquire), 20_000);
            assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), 1.0_f32.to_bits());
            assert!(matches!(fixture.events.try_recv(), Err(tokio_mpsc::error::TryRecvError::Empty)));

            let mut last_current_frame = [f32::NAN; 2];
            render.render_stereo_f32(&mut last_current_frame, shared, &engine.event_tx);
            assert_eq!(last_current_frame, [0.25, -0.25]);
            assert_eq!(render.gain_cur, 1.0, "B's gain must not affect A's last frame");
            assert_eq!(render.frac_ns, 0.0);
            assert_eq!(shared.gapless_countdown_frames.load(Ordering::Acquire), 0);
            assert!(shared.gapless_pending.lock().is_none());
            assert_eq!(shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
            assert_eq!(shared.position_us.load(Ordering::Acquire), 0);
            assert_eq!(shared.duration_ms.load(Ordering::Acquire), 12_345);
            assert_eq!(shared.rg_gain_bits.load(Ordering::Acquire), next_gain.to_bits());
            assert_eq!(*shared.current_track_rg.lock(), Some(next_rg));
            assert_eq!(shared.decode_eof.load(Ordering::Acquire), next_eof);
            assert!(shared.playing.load(Ordering::Acquire));
            assert!(!shared.ended_emitted.load(Ordering::Acquire));
            assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
                from_epoch, to_epoch, duration_ms: 12_345,
            } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));

            let mut next_frames = [f32::NAN; 4];
            render.render_stereo_f32(&mut next_frames, shared, &engine.event_tx);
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
        render.render_stereo_f32(&mut out, shared, &engine.event_tx);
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
        assert_eq!(shared.gapless_countdown_frames.load(Ordering::Acquire), 0);
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
            from_epoch, to_epoch, ..
        } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn gapless_empty_boundary_transitions_before_queueing_the_first_next_frame() {
        let mut fixture = TestEngine::new();
        let (spec, next_rg) = fixture.stage_gapless(0, 2, false);
        let engine = &fixture.engine;
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), spec.next_epoch);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 0);
        assert_eq!(engine.shared.duration_ms.load(Ordering::Acquire), 12_345);
        assert_eq!(engine.shared.gapless_countdown_frames.load(Ordering::Acquire), 0);
        assert!(engine.shared.gapless_pending.lock().is_none());
        let gain = compute_replay_gain_linear(ReplayGainMode::Track, Some(&next_rg), 0.0, false);
        assert_eq!(engine.shared.rg_gain_bits.load(Ordering::Acquire), gain.to_bits());
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::GaplessTransition {
            from_epoch, to_epoch, ..
        } if from_epoch == spec.for_epoch && to_epoch == spec.next_epoch));
        let mut render = StereoRenderState::new(48000);
        render.gain_cur = gain;
        let mut out = [f32::NAN; 2];
        render.render_stereo_f32(&mut out, &engine.shared, &engine.event_tx);
        assert_eq!(out, [0.25 * gain, -0.25 * gain]);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 20);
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
        assert_eq!(engine.shared.gapless_countdown_frames.load(Ordering::Acquire), 3);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 9_000_000);
        assert_eq!(engine.shared.load_epoch.load(Ordering::Acquire), spec.for_epoch);
        engine.shared.playing.store(false, Ordering::Release);
        render.render_stereo_f32(&mut out, &engine.shared, &engine.event_tx);
        assert_eq!(engine.shared.gapless_countdown_frames.load(Ordering::Acquire), 3);
        assert!(fixture.events.try_recv().is_err());
    }

    #[test]
    fn gapless_renderer_does_not_lock_pending_before_the_boundary() {
        let mut fixture = TestEngine::new();
        fixture.stage_gapless(3, 2, false);
        let engine = &fixture.engine;
        let pending = engine.shared.gapless_pending.lock();
        let (done_tx, done_rx) = std_mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut render = StereoRenderState::new(48000);
                let mut out = [0.0; 2];
                render.render_stereo_f32(&mut out, &engine.shared, &engine.event_tx);
                let _ = done_tx.send(out);
            });
            let result = done_rx.recv_timeout(Duration::from_secs(2));
            drop(pending); // Always unlock before joining, including on regression.
            let out = result.expect("pre-boundary callback must not wait for gapless_pending");
            assert!(out[0] > 0.0 && out[1] < 0.0);
        });
        assert_eq!(engine.shared.gapless_countdown_frames.load(Ordering::Acquire), 2);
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
        render.render_stereo_f32(&mut [0.0; 4], shared, &engine.event_tx);
        assert_eq!(shared.gapless_countdown_frames.load(Ordering::Acquire), 3);
        let position = shared.position_us.load(Ordering::Acquire);
        engine.clear_next();
        assert_eq!(shared.gapless_countdown_frames.load(Ordering::Acquire), 0);
        assert!(shared.gapless_pending.lock().is_none());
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
        render.render_stereo_f32(&mut remaining, shared, &engine.event_tx);
        assert_eq!(remaining, [0.25, -0.25, 0.25, -0.25, 0.25, -0.25]);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 0);
        render.render_stereo_f32(&mut [0.0; 2], shared, &engine.event_tx);
        assert!(matches!(fixture.events.try_recv().unwrap(), AudioInternalEvent::Ended { epoch } if epoch == spec.for_epoch));
        assert!(fixture.events.try_recv().is_err(), "cancelled handoff must never emit GaplessTransition");
    }

    fn test_seek_decoder() -> ActiveDecoder {
        let frames = 8192_u32;
        let data_len = frames * 2 * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&48000_u32.to_le_bytes());
        bytes.extend_from_slice(&(48000_u32 * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for _ in 0..frames * 2 {
            bytes.extend_from_slice(&8192_i16.to_le_bytes());
        }
        try_open_symphonia_primed(Box::new(std::io::Cursor::new(bytes)), Some("wav"), &AtomicBool::new(false))
            .expect("in-memory PCM WAV must decode").decoder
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
        apply_active_seek(engine, &fixture.rx, 1, &AtomicBool::new(false), &mut active, 0.0, &mut pipeline, &mut stereo, &mut decode_done);
        assert!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len() >= 6000 * 2);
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
        engine.prod_pcm.lock().as_mut().unwrap().push_slice(&[0.5; 8]);
        let mut active = test_seek_decoder();
        let mut pipeline = DspPipeline::new(48000, 48000);
        let mut stereo = Vec::new();
        let mut decode_done = true;
        apply_active_seek(engine, &fixture.rx, 0, &AtomicBool::new(false), &mut active, 0.0, &mut pipeline, &mut stereo, &mut decode_done);
        assert_eq!(engine.prod_pcm.lock().as_ref().unwrap().occupied_len(), 8);
        assert_eq!(engine.shared.position_us.load(Ordering::Acquire), 123_456);
        assert!(engine.shared.seeking.load(Ordering::Acquire));
        assert!(decode_done);
        assert!(fixture.events.try_recv().is_err());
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
            assert_eq!(prod.push_slice(&vec![0.25; vacant]), vacant);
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
    fn perceptual_volume_curve_rejects_nan_and_handles_infinities() {
        assert_eq!(perceptual_volume_gain(f32::NAN), 0.0);
        assert_eq!(perceptual_volume_gain(f32::NEG_INFINITY), 0.0);
        assert_eq!(perceptual_volume_gain(f32::INFINITY), 1.0);
        assert!((perceptual_volume_gain(0.9999) - 1.0).abs() < 1e-6);
        assert_eq!(perceptual_volume_gain(0.0001), 0.0);
    }
}
