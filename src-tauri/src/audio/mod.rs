pub mod dsp;
pub mod engine;
pub mod mf_decoder;
pub mod source;
pub mod wasapi_exclusive;

use std::collections::HashMap;
use std::sync::Arc;

use tauri::State;

use crate::http_bridge::ProxyConfig;
use crate::storage::AppStorage;
use engine::{AudioDeviceInfo, AudioEngine, AudioSnapshot, ExclusiveModeResult};

#[tauri::command]
pub async fn audio_load(
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    auto_play: Option<bool>,
    engine: State<'_, Arc<AudioEngine>>,
    storage: State<'_, Arc<AppStorage>>,
) -> Result<u64, String> {
    let effective_proxy = proxy.or_else(|| storage.get_proxy_config());
    Ok(engine.load(src, effective_proxy, headers, auto_play.unwrap_or(true)))
}

#[tauri::command]
pub async fn audio_preload_next(
    src: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    engine: State<'_, Arc<AudioEngine>>,
    storage: State<'_, Arc<AppStorage>>,
) -> Result<u64, String> {
    let effective_proxy = proxy.or_else(|| storage.get_proxy_config());
    Ok(engine.preload_next(src, effective_proxy, headers))
}

#[tauri::command]
pub async fn audio_clear_next(engine: State<'_, Arc<AudioEngine>>) -> Result<(), String> {
    engine.clear_next();
    Ok(())
}

#[tauri::command]
pub fn audio_set_gapless(enabled: bool, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_gapless(enabled);
}

#[tauri::command]
pub fn audio_set_replay_gain(
    mode: String,
    pre_amp_db: f32,
    prevent_clipping: bool,
    engine: State<'_, Arc<AudioEngine>>,
) {
    engine.set_replay_gain(mode, pre_amp_db, prevent_clipping);
}

#[tauri::command]
pub async fn audio_play(engine: State<'_, Arc<AudioEngine>>) -> Result<(), String> {
    engine.play()
}

#[tauri::command]
pub async fn audio_pause(engine: State<'_, Arc<AudioEngine>>) -> Result<(), String> {
    engine.pause();
    Ok(())
}

#[tauri::command]
pub async fn audio_stop(engine: State<'_, Arc<AudioEngine>>) -> Result<(), String> {
    engine.stop();
    Ok(())
}

#[tauri::command]
pub async fn audio_seek(time_sec: f64, engine: State<'_, Arc<AudioEngine>>) -> Result<(), String> {
    engine.seek(time_sec);
    Ok(())
}

#[tauri::command]
pub fn audio_set_volume(volume: f32, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_volume(volume);
}

#[tauri::command]
pub fn audio_set_mute(is_mute: bool, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_mute(is_mute);
}

#[tauri::command]
pub fn audio_set_playback_rate(rate: f32, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_playback_rate(rate);
}

#[tauri::command]
pub fn audio_set_preserves_pitch(preserves_pitch: bool, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_preserves_pitch(preserves_pitch);
}

#[tauri::command]
pub fn audio_set_pitch_shifter(val: f32, engine: State<'_, Arc<AudioEngine>>) {
    engine.set_pitch_shifter(val);
}

#[tauri::command]
pub fn audio_set_eq(gains: Vec<f32>, engine: State<'_, Arc<AudioEngine>>) {
    let mut arr = [0.0_f32; 10];
    for (i, v) in gains.iter().take(10).enumerate() {
        arr[i] = *v;
    }
    engine.set_eq(arr);
}

#[tauri::command]
pub fn audio_set_panner(
    enabled: bool,
    sound_r: f32,
    speed: f32,
    engine: State<'_, Arc<AudioEngine>>,
) {
    engine.set_panner(enabled, sound_r, speed);
}

#[tauri::command]
pub async fn audio_set_convolution(
    wav_bytes: Option<Vec<u8>>,
    main_gain: f32,
    send_gain: f32,
    clear: Option<bool>,
    engine: State<'_, Arc<AudioEngine>>,
) -> Result<(), String> {
    if clear.unwrap_or(false) {
        engine.clear_convolution();
    } else {
        engine.set_convolution(wav_bytes, main_gain, send_gain);
    }
    Ok(())
}

#[tauri::command]
pub async fn audio_list_devices(
    engine: State<'_, Arc<AudioEngine>>,
) -> Result<Vec<AudioDeviceInfo>, String> {
    Ok(engine.list_devices())
}

#[tauri::command]
pub async fn audio_set_device(
    device_id: String,
    exclusive_mode: Option<bool>,
    engine: State<'_, Arc<AudioEngine>>,
) -> Result<(), String> {
    if let Some(enabled) = exclusive_mode {
        engine.set_exclusive_mode(enabled)?;
    }
    engine.set_device(device_id)
}

#[tauri::command]
pub async fn audio_set_exclusive_mode(
    enabled: bool,
    engine: State<'_, Arc<AudioEngine>>,
) -> Result<ExclusiveModeResult, String> {
    engine.set_exclusive_mode(enabled)
}

#[tauri::command]
pub async fn audio_set_max_channels(
    enable: bool,
    engine: State<'_, Arc<AudioEngine>>,
) -> Result<(), String> {
    engine.set_max_channels(enable)
}

#[tauri::command]
pub fn audio_set_spectrum_mode(
    low_freq: bool,
    full_bins: bool,
    engine: State<'_, Arc<AudioEngine>>,
) {
    engine.set_spectrum_mode(low_freq, full_bins);
}

#[tauri::command]
pub fn audio_get_snapshot(engine: State<'_, Arc<AudioEngine>>) -> AudioSnapshot {
    engine.snapshot()
}
