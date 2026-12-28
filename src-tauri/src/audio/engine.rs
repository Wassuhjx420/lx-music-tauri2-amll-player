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
    BiquadEq, FftConvolver, ResampleStage, SpectrumAnalyser, StereoPanner, WsolaTimeScaler,
};
use crate::audio::mf_decoder::{MfAudioDecoder, MfPacketResult};
use crate::audio::source::{open_audio_source, OpenedSource, StreamedMediaSource};
use crate::audio::wasapi_exclusive::WasapiExclusiveStream;
use crate::audio_proxy::AudioProxy;
use crate::http_bridge::ProxyConfig;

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
            holder.stream.is_none() || self.shared.stream_needs_rebuild.swap(false, Ordering::AcqRel);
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
        let epoch = self.shared.load_epoch.fetch_add(1, Ordering::AcqRel) + 1;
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
        let epoch = self.shared.load_epoch.fetch_add(1, Ordering::AcqRel) + 1;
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
        if holder.device_id == next {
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
            tap_scratch: Vec::with_capacity(2048),
            pop_scratch: Vec::with_capacity(4096),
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
        let target_gain = if is_playing && !muted {
            perceptual_volume_gain(vol)
        } else {
            0.0
        };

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

        if let Some(mut cons_guard) = shared.cons_pcm.try_lock() {
            if let Some(cons) = cons_guard.as_mut() {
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
        }

        if frames_popped > 0 {
            for frame_idx in 0..frames_popped {
                let l = self.pop_scratch[frame_idx * 2];
                let r = self.pop_scratch[frame_idx * 2 + 1];
                // Smooth ~5ms gain ramp to eliminate click/pop on mute/volume/resume
                self.gain_cur += (target_gain - self.gain_cur) * 0.015;
                if (target_gain - self.gain_cur).abs() < 1e-5 {
                    self.gain_cur = target_gain;
                }
                let out_l = (l * self.gain_cur).clamp(-1.0, 1.0);
                let out_r = (r * self.gain_cur).clamp(-1.0, 1.0);
                self.last_out_l = out_l;
                self.last_out_r = out_r;
                out_stereo[frame_idx * 2] = out_l;
                out_stereo[frame_idx * 2 + 1] = out_r;
                if need_spectrum {
                    let vis_g = if muted { 0.0 } else { vol };
                    self.tap_scratch.push(l * vis_g);
                    self.tap_scratch.push(r * vis_g);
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
            let rate = f32::from_bits(shared.playback_rate_bits.load(Ordering::Relaxed)) as f64;
            self.frac_ns += (frames_popped as f64 / self.sample_rate as f64)
                * rate
                * 1_000_000_000.0;
            if self.frac_ns >= 1000.0 {
                let add_us = (self.frac_ns / 1000.0).floor() as u64;
                self.frac_ns -= (add_us as f64) * 1000.0;
                let dur_us = shared.duration_ms.load(Ordering::Relaxed) * 1000;
                let prev = shared.position_us.fetch_add(add_us, Ordering::Relaxed);
                if dur_us > 0 && prev + add_us > dur_us {
                    shared.position_us.store(dur_us, Ordering::Relaxed);
                }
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
            DecodeCmd::Stop { .. } | DecodeCmd::Wake | DecodeCmd::Seek { .. } => continue,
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

#[allow(clippy::too_many_arguments)]
fn run_track_session(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    auto_play: bool,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Option<DecodeCmd> {
    // Ensure output sample rate & ring buffer match actual WASAPI device BEFORE pre-buffering
    let _ = engine.ensure_stream_prepared();

    let (first_source, ext_hint) =
        match open_raw_media_source(&src, &proxy, &headers, engine, &cancel, &cancel_notify) {
            Ok(v) => v,
            Err((code, msg)) => {
                if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
                    || cancel.load(Ordering::Relaxed)
                {
                    return drain_latest_control(rx);
                }
                eprintln!("[lx-audio] open source failed ({src}): {msg}");
                emit_decode_error(engine, epoch, code, msg);
                return None;
            }
        };

    if engine.shared.load_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
        return drain_latest_control(rx);
    }

    let is_stream_io_failure = |msg: &str| {
        msg.contains("timeout")
            || msg.contains("stream failed")
            || msg.contains("stream canceled")
            || msg.contains("connection aborted")
            || msg.contains("connect err")
            || msg.contains("upstream status")
            || msg.contains("unexpected content-type")
            || msg.contains("source unavailable")
            || msg.contains("interrupted")
    };

    let mut opened_opt = try_open_symphonia_primed(first_source, ext_hint.as_deref(), &cancel);
    if let Err(ref sym_err) = opened_opt {
        if !is_stream_io_failure(sym_err) {
            if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
                || cancel.load(Ordering::Relaxed)
            {
                return drain_latest_control(rx);
            }
            // Fallback 1: hint-less Symphonia magic-byte probe (recovers wrong server Content-Type/ext)
            if ext_hint.is_some() {
                if let Ok((fresh_src, _)) =
                    open_raw_media_source(&src, &proxy, &headers, engine, &cancel, &cancel_notify)
                {
                    if let Ok(ok_dec) = try_open_symphonia_primed(fresh_src, None, &cancel) {
                        opened_opt = Ok(ok_dec);
                    }
                }
            }
        }
    }

    if let Err(ref prev_err) = opened_opt {
        if !is_stream_io_failure(prev_err) {
            if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
                || cancel.load(Ordering::Relaxed)
            {
                return drain_latest_control(rx);
            }
            // Fallback 2: Windows Media Foundation (supports HE-AAC/SBR, Opus, WMA, quirky MP3/MP4)
            if let Ok((fresh_src, fresh_ext)) =
                open_raw_media_source(&src, &proxy, &headers, engine, &cancel, &cancel_notify)
            {
                match try_open_mf_primed(fresh_src, fresh_ext.as_deref(), &cancel) {
                    Ok(ok_mf) => {
                        eprintln!("[lx-audio] decoded via Windows Media Foundation fallback: {src}");
                        opened_opt = Ok(ok_mf);
                    }
                    Err(mf_err) => {
                        let sym_err = opened_opt.as_ref().err().cloned().unwrap_or_default();
                        opened_opt = Err(format!("{sym_err}; mf fallback: {mf_err}"));
                    }
                }
            }
        }
    }

    let opened = match opened_opt {
        Ok(o) => o,
        Err(e) => {
            if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
                || cancel.load(Ordering::Relaxed)
            {
                return drain_latest_control(rx);
            }
            eprintln!("[lx-audio] all decoders failed ({src}): {e}");
            emit_decode_error(engine, epoch, 3, e);
            return None;
        }
    };

    let duration_ms = opened.duration_ms;
    engine.shared.duration_ms.store(duration_ms, Ordering::Release);
    let _ = engine
        .event_tx
        .send(AudioInternalEvent::LoadedData { epoch, duration_ms });

    let out_sr = engine.shared.out_sample_rate.load(Ordering::Relaxed);
    let mut active = opened.decoder;
    let mut pipeline = DspPipeline::new(opened.in_sr, out_sr);
    pipeline.sync_params(engine);
    let mut decode_done = opened.first_eof;
    let mut stereo_buf = opened.first_pcm;

    // The outgoing decode thread has fully exited by the time this epoch starts, so clear
    // any residual PCM it may have pushed after `load()` cleared the ring buffer on the IPC thread.
    if let Some(ref mut cons) = *engine.shared.cons_pcm.lock() {
        cons.clear();
    }

    // Push primed first packet and pre-buffer ~250ms before starting WASAPI playback
    if !stereo_buf.is_empty() {
        let out_pcm = pipeline.process_chunk(&mut stereo_buf);
        if !out_pcm.is_empty() {
            push_pcm_blocking(engine, rx, epoch, &cancel, &out_pcm);
        }
    }
    if decode_done {
        flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline);
        engine.shared.decode_eof.store(true, Ordering::Release);
    }

    let startup_prebuffer_samples = ((out_sr as usize) / 4) * 2;
    let mut pending_cmd: Option<DecodeCmd> = None;
    while !decode_done && pending_cmd.is_none() {
        if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
            || cancel.load(Ordering::Relaxed)
        {
            return drain_latest_control(rx);
        }
        let occ = engine
            .prod_pcm
            .lock()
            .as_ref()
            .map(|p| p.occupied_len())
            .unwrap_or(0);
        if occ >= startup_prebuffer_samples {
            break;
        }
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => return Some(c),
                DecodeCmd::Stop { epoch: e } if e == epoch => return None,
                c @ DecodeCmd::Seek { .. } => {
                    pending_cmd = Some(c);
                    break;
                }
                DecodeCmd::Stop { .. } | DecodeCmd::Wake => {}
            }
        }
        if pending_cmd.is_some() {
            break;
        }
        match active.next_stereo_chunk(&mut stereo_buf, &cancel) {
            DecoderRead::Samples { sample_rate } => {
                pipeline.handle_input_sample_rate(sample_rate, engine);
                let out_pcm = pipeline.process_chunk(&mut stereo_buf);
                if !out_pcm.is_empty() {
                    push_pcm_blocking(engine, rx, epoch, &cancel, &out_pcm);
                }
            }
            DecoderRead::Eof => {
                decode_done = true;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline);
                engine.shared.decode_eof.store(true, Ordering::Release);
            }
            DecoderRead::Interrupted => return drain_latest_control(rx),
            DecoderRead::Fatal(e) => {
                eprintln!("[lx-audio] prebuffer decode err: {e}");
                decode_done = true;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline);
                engine.shared.decode_eof.store(true, Ordering::Release);
            }
        }
    }

    if engine.shared.load_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
        return drain_latest_control(rx);
    }

    // Drain any control commands already queued during prebuffer before clearing `loading`
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => return Some(c),
            DecodeCmd::Stop { epoch: e } if e == epoch => return None,
            c @ DecodeCmd::Seek { epoch: e, .. } if e == epoch => {
                pending_cmd = Some(c);
            }
            DecodeCmd::Stop { .. } | DecodeCmd::Seek { .. } | DecodeCmd::Wake => {}
        }
    }

    // Apply a pending seek BEFORE clearing `loading` and starting playback so audio at
    // position 0 does not blip before the seek takes effect.
    if let Some(DecodeCmd::Seek { epoch: e, sec }) = pending_cmd.take() {
        if e == epoch {
            apply_active_seek(
                engine,
                rx,
                epoch,
                &cancel,
                &mut active,
                sec,
                &mut pipeline,
                &mut stereo_buf,
                &mut decode_done,
            );
        }
    }

    if engine.shared.load_epoch.load(Ordering::Acquire) != epoch || cancel.load(Ordering::Relaxed) {
        return drain_latest_control(rx);
    }

    engine.shared.loading.store(false, Ordering::Release);
    let _ = engine
        .event_tx
        .send(AudioInternalEvent::CanPlay { epoch, duration_ms });

    let should_play = engine.shared.playing.load(Ordering::Acquire) && auto_play;
    if should_play {
        if let Err(e) = engine.ensure_stream_active() {
            emit_decode_error(engine, epoch, 4, e);
            return None;
        }
        engine.shared.set_status(PlaybackStatus::Playing);
        let _ = engine.event_tx.send(AudioInternalEvent::Playing { epoch });
    } else if engine.shared.status() == PlaybackStatus::Loading {
        engine.shared.set_status(PlaybackStatus::Paused);
    }

    loop {
        if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
            || cancel.load(Ordering::Relaxed)
        {
            return drain_latest_control(rx);
        }

        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => return Some(c),
                DecodeCmd::Stop { epoch: e } if e == epoch => return None,
                DecodeCmd::Stop { .. } => {}
                DecodeCmd::Seek { epoch: e, sec } if e == epoch => {
                    apply_active_seek(
                        engine,
                        rx,
                        epoch,
                        &cancel,
                        &mut active,
                        sec,
                        &mut pipeline,
                        &mut stereo_buf,
                        &mut decode_done,
                    );
                }
                DecodeCmd::Seek { .. } | DecodeCmd::Wake => {}
            }
        }

        pipeline.sync_params(engine);

        let (vacant_samples, occupied_samples) = engine
            .prod_pcm
            .lock()
            .as_ref()
            .map(|p| (p.vacant_len(), p.occupied_len()))
            .unwrap_or((0, 0));
        let prebuffer_paused = ((pipeline.out_sr as usize) / 4) * 2;
        let paused_and_full =
            !engine.shared.playing.load(Ordering::Acquire) && occupied_samples >= prebuffer_paused;

        if decode_done || vacant_samples < 1024 || paused_and_full {
            match rx.recv_timeout(Duration::from_millis(25)) {
                Ok(cmd) => match cmd {
                    c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown) => return Some(c),
                    DecodeCmd::Stop { epoch: e } if e == epoch => return None,
                    DecodeCmd::Seek { epoch: e, sec } if e == epoch => {
                        apply_active_seek(
                            engine,
                            rx,
                            epoch,
                            &cancel,
                            &mut active,
                            sec,
                            &mut pipeline,
                            &mut stereo_buf,
                            &mut decode_done,
                        );
                    }
                    DecodeCmd::Stop { .. } | DecodeCmd::Seek { .. } | DecodeCmd::Wake => {}
                },
                Err(std_mpsc::RecvTimeoutError::Timeout) => {}
                Err(std_mpsc::RecvTimeoutError::Disconnected) => return Some(DecodeCmd::Shutdown),
            }
            continue;
        }

        match active.next_stereo_chunk(&mut stereo_buf, &cancel) {
            DecoderRead::Samples { sample_rate } => {
                pipeline.handle_input_sample_rate(sample_rate, engine);
                let out_pcm = pipeline.process_chunk(&mut stereo_buf);
                if !out_pcm.is_empty() {
                    push_pcm_blocking(engine, rx, epoch, &cancel, &out_pcm);
                }
            }
            DecoderRead::Eof => {
                decode_done = true;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline);
                engine.shared.decode_eof.store(true, Ordering::Release);
            }
            DecoderRead::Interrupted => return drain_latest_control(rx),
            DecoderRead::Fatal(e) => {
                eprintln!("[lx-audio] decode stream stopped: {e}");
                decode_done = true;
                flush_dsp_tail_pipeline(engine, rx, epoch, &cancel, &mut pipeline);
                engine.shared.decode_eof.store(true, Ordering::Release);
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
    let seek_ok = active.seek(sec);
    if seek_ok {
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
            if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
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
                        // Push directly without checking `seeking` since we are inside seek pre-buffer
                        if let Some(ref mut prod) = *engine.prod_pcm.lock() {
                            prod.push_slice(&out_pcm);
                        }
                    }
                }
                DecoderRead::Eof => {
                    *decode_done = true;
                    flush_dsp_tail_pipeline(engine, rx, epoch, cancel, pipeline);
                    engine.shared.decode_eof.store(true, Ordering::Release);
                    break;
                }
                DecoderRead::Interrupted | DecoderRead::Fatal(_) => {
                    *decode_done = true;
                    break;
                }
            }
        }
    } else {
        eprintln!(
            "[lx-audio] seek to {sec:.2}s failed; preserving actual playback position"
        );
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
) {
    let wsola_tail = pipeline.wsola.process_interleaved(&[], true);
    let mut tail = pipeline.resampler.process_interleaved(&wsola_tail, true);
    pipeline.convolver.process_interleaved(&mut tail);
    pipeline.panner.process_interleaved(&mut tail);
    if !tail.is_empty() {
        push_pcm_blocking(engine, rx, epoch, cancel, &tail);
    }
}

fn push_pcm_blocking(
    engine: &Arc<AudioEngine>,
    rx: &std_mpsc::Receiver<DecodeCmd>,
    epoch: u64,
    cancel: &AtomicBool,
    data: &[f32],
) {
    let mut offset = 0;
    while offset < data.len() {
        if engine.shared.load_epoch.load(Ordering::Acquire) != epoch
            || cancel.load(Ordering::Relaxed)
            || engine.shared.seeking.load(Ordering::Acquire)
        {
            return;
        }
        let pushed = if let Some(ref mut prod) = *engine.prod_pcm.lock() {
            prod.push_slice(&data[offset..])
        } else {
            0
        };
        offset += pushed;
        if offset < data.len() {
            // Yield ~5ms cleanly until CPAL callback consumes samples or Seek/Load interrupts
            if let Ok(cmd) = rx.recv_timeout(Duration::from_millis(5)) {
                match cmd {
                    DecodeCmd::Seek { epoch: e, sec } if e == epoch => {
                        let _ = engine.decode_tx.send(DecodeCmd::Seek { epoch: e, sec });
                        return;
                    }
                    c @ (DecodeCmd::Load { .. } | DecodeCmd::Shutdown | DecodeCmd::Stop { .. }) => {
                        let _ = engine.decode_tx.send(c);
                        return;
                    }
                    _ => {}
                }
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

fn event_tick_loop(engine_weak: std::sync::Weak<AudioEngine>) {
    let mut analyser = SpectrumAnalyser::new();
    let mut sample_scratch = [0.0_f32; 2048];
    let mut last_progress_tick = Instant::now();
    let mut last_low_freq_tick = Instant::now();
    let mut last_low_freq_sent: f32 = -1.0;

    loop {
        std::thread::sleep(Duration::from_millis(32));
        let Some(engine) = engine_weak.upgrade() else {
            break;
        };

        let playing = engine.shared.playing.load(Ordering::Acquire)
            && !engine.shared.loading.load(Ordering::Acquire)
            && !engine.shared.seeking.load(Ordering::Acquire)
            && !engine.shared.ended_emitted.load(Ordering::Acquire);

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
    use super::perceptual_volume_gain;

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
