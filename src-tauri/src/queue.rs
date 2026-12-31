use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::mpsc as tokio_mpsc;

use crate::audio::engine::{AudioEngine, AudioInternalEvent, AudioSnapshot};
use crate::http_bridge::ProxyConfig;
use crate::ipc_router::WindowState;
use crate::platform::smtc::{SmtcAction, SmtcController, SmtcPlayState};
use crate::storage::db::SqliteDb;
use crate::storage::AppStorage;
use crate::user_api::UserApiManager;
use crate::windows::ensure_main_window;

const TRY_QUALITIES: &[&str] = &["flac24bit", "flac", "320k"];
static BG_REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueTrack {
    pub id: String,
    pub name: String,
    pub singer: String,
    #[serde(default)]
    pub album_name: String,
    #[serde(default)]
    pub interval: String,
    pub source: String,
    #[serde(default)]
    pub meta: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TempPlayItem {
    pub list_id: Option<String>,
    pub music_info: QueueTrack,
    #[serde(default = "default_true")]
    pub is_temp_play: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSyncPayload {
    pub list_id: Option<String>,
    pub player_list: Option<Vec<QueueTrack>>,
    pub list_revision: Option<u64>,
    pub player_play_index: Option<i64>,
    pub play_index: Option<i64>,
    pub temp_play_list: Option<Vec<TempPlayItem>>,
    pub current_track: Option<QueueTrack>,
    pub current_list_id: Option<String>,
    pub is_temp_play: Option<bool>,
    pub pic_url: Option<String>,
    pub toggle_play_method: Option<String>,
    pub play_quality: Option<String>,
    pub quality_list: Option<HashMap<String, Vec<String>>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerFullStateDto {
    pub active: bool,
    pub background_advanced: bool,
    pub current_track: Option<QueueTrack>,
    pub current_list_id: Option<String>,
    pub list_id: Option<String>,
    pub player_play_index: i64,
    pub play_index: i64,
    pub is_temp_play: bool,
    pub temp_play_list: Vec<TempPlayItem>,
    pub pic_url: String,
    pub snapshot: AudioSnapshot,
}

pub struct PlayQueueState {
    list_id: Option<String>,
    player_list: Vec<QueueTrack>,
    list_revision: u64,
    temp_play_list: Vec<TempPlayItem>,
    current_track: Option<QueueTrack>,
    current_list_id: Option<String>,
    is_temp_play: bool,
    pic_url: String,
    player_play_index: i64,
    play_index: i64,
    toggle_play_method: String,
    play_quality: String,
    quality_list: HashMap<String, Vec<String>>,
    background_advanced: bool,
    error_retry_count: u8,
    track_generation: u64,
}

impl Default for PlayQueueState {
    fn default() -> Self {
        Self {
            list_id: None,
            player_list: Vec::new(),
            list_revision: 0,
            temp_play_list: Vec::new(),
            current_track: None,
            current_list_id: None,
            is_temp_play: false,
            pic_url: String::new(),
            player_play_index: -1,
            play_index: -1,
            toggle_play_method: "listLoop".to_string(),
            play_quality: "128k".to_string(),
            quality_list: HashMap::new(),
            background_advanced: false,
            error_retry_count: 0,
            track_generation: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrackSelection {
    generation: u64,
    track_id: String,
    source: String,
    player_play_index: i64,
    play_index: i64,
    current_list_id: Option<String>,
    is_temp_play: bool,
}

impl PlayQueueState {
    fn selection(&self) -> Option<TrackSelection> {
        self.current_track.as_ref().map(|track| TrackSelection {
            generation: self.track_generation,
            track_id: track.id.clone(),
            source: track.source.clone(),
            player_play_index: self.player_play_index,
            play_index: self.play_index,
            current_list_id: self.current_list_id.clone(),
            is_temp_play: self.is_temp_play,
        })
    }

    fn is_current_selection(&self, selection: &TrackSelection) -> bool {
        self.selection().as_ref() == Some(selection)
    }
}

pub struct BackgroundQueueController {
    state: Mutex<PlayQueueState>,
    audio: Arc<AudioEngine>,
    smtc: Arc<SmtcController>,
    app: Mutex<Option<AppHandle>>,
    resolve_lock: tokio::sync::Mutex<()>,
}

impl BackgroundQueueController {
    pub fn new(audio: Arc<AudioEngine>, smtc: Arc<SmtcController>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(PlayQueueState::default()),
            audio,
            smtc,
            app: Mutex::new(None),
            resolve_lock: tokio::sync::Mutex::new(()),
        })
    }

    pub fn attach_app(&self, handle: AppHandle) {
        *self.app.lock() = Some(handle);
    }

    fn main_window(&self) -> Option<tauri::WebviewWindow> {
        let app = self.app.lock().clone();
        app.and_then(|app| app.get_webview_window("main"))
    }

    pub fn sync_from_frontend(&self, payload: QueueSyncPayload) {
        let mut metadata_changed = false;
        let (snapshot_meta, has_track) = {
            let mut st = self.state.lock();
            let is_empty_boot_probe = payload.current_track.is_none()
                && payload.list_revision == Some(0)
                && payload.player_list.as_ref().is_some_and(|l| l.is_empty());
            if is_empty_boot_probe && st.current_track.is_some() && !st.player_list.is_empty() {
                return;
            }
            let previous_selection = st.selection();
            if let Some(lid) = payload.list_id {
                st.list_id = if lid.is_empty() { None } else { Some(lid) };
            }
            if let Some(list) = payload.player_list {
                let rev = payload.list_revision.unwrap_or(st.list_revision + 1);
                if rev != st.list_revision || st.player_list.len() != list.len() {
                    st.player_list = list;
                    st.list_revision = rev;
                }
            }
            if let Some(idx) = payload.player_play_index {
                st.player_play_index = idx;
            }
            if let Some(idx) = payload.play_index {
                st.play_index = idx;
            }
            if let Some(temp) = payload.temp_play_list {
                st.temp_play_list = temp;
            }
            if let Some(tr) = payload.current_track {
                let changed = st.current_track.as_ref().map(|t| (&t.id, &t.source))
                    != Some((&tr.id, &tr.source));
                if changed {
                    st.error_retry_count = 0;
                    st.background_advanced = false;
                    metadata_changed = true;
                }
                st.current_track = Some(tr);
            }
            if let Some(cid) = payload.current_list_id {
                st.current_list_id = if cid.is_empty() { None } else { Some(cid) };
            }
            if let Some(is_tmp) = payload.is_temp_play {
                st.is_temp_play = is_tmp;
            }
            if let Some(pic) = payload.pic_url {
                if st.pic_url != pic {
                    st.pic_url = pic;
                    metadata_changed = true;
                }
            }
            if let Some(mode) = payload.toggle_play_method {
                st.toggle_play_method = mode;
            }
            if let Some(q) = payload.play_quality {
                st.play_quality = q;
            }
            if let Some(ql) = payload.quality_list {
                st.quality_list = ql;
            }
            if st.selection() != previous_selection {
                st.track_generation = st.track_generation.saturating_add(1);
            }
            let has_track = st.current_track.is_some();
            let snapshot_meta = if metadata_changed {
                st.current_track.as_ref().map(|t| {
                    (
                        t.name.clone(),
                        t.singer.clone(),
                        t.album_name.clone(),
                        if st.pic_url.is_empty() {
                            None
                        } else {
                            Some(st.pic_url.clone())
                        },
                        parse_interval_ms(&t.interval),
                    )
                })
            } else {
                None
            };
            (snapshot_meta, has_track)
        };

        let app_opt = self.app.lock().clone();
        if let Some(app) = app_opt {
            app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                .update_state(&app, Some(has_track), None, None);
        }

        if let Some((title, artist, album, pic, dur_hint_ms)) = snapshot_meta {
            let dur = {
                let snap_dur = self.audio.snapshot().duration_ms;
                if snap_dur > 0 { snap_dur } else { dur_hint_ms }
            };
            self.smtc.update_metadata(title.clone(), artist.clone(), album, pic, dur);
            self.update_tray_tooltip(&title, &artist);
        }
    }

    pub fn full_state(&self) -> PlayerFullStateDto {
        let mut st = self.state.lock();
        let snapshot = self.audio.snapshot();
        let active = snapshot.has_source && st.current_track.is_some();
        let background_advanced = st.background_advanced;
        st.background_advanced = false;
        PlayerFullStateDto {
            active,
            background_advanced,
            current_track: st.current_track.clone(),
            current_list_id: st.current_list_id.clone(),
            list_id: st.list_id.clone(),
            player_play_index: st.player_play_index,
            play_index: st.play_index,
            is_temp_play: st.is_temp_play,
            temp_play_list: st.temp_play_list.clone(),
            pic_url: st.pic_url.clone(),
            snapshot,
        }
    }

    fn update_tray_tooltip(&self, name: &str, singer: &str) {
        let Some(app) = self.app.lock().clone() else {
            return;
        };
        let win_state = app.state::<Arc<WindowState>>();
        let tip = if !name.is_empty() && !singer.is_empty() {
            format!("{name} - {singer}")
        } else if !name.is_empty() {
            name.to_string()
        } else if cfg!(debug_assertions) {
            "LX Music [Dev Preview]".to_string()
        } else {
            "LX Music".to_string()
        };
        win_state.set_tray_tooltip(tip);
    }

    pub fn handle_tray_action(self: &Arc<Self>, action: &str) {
        if let Some(win) = self.main_window() {
            let _ = win.emit("winMain_player_action_on_button_click", json!({ "action": action }));
            return;
        }
        let me = Arc::clone(self);
        let act = action.to_string();
        tauri::async_runtime::spawn(async move {
            match act.as_str() {
                "play" => {
                    let _ = me.audio.play();
                }
                "pause" => me.audio.pause(),
                "next" => {
                    let _ = me.play_next(false).await;
                }
                "prev" => {
                    let _ = me.play_prev().await;
                }
                _ => {}
            }
        });
    }

    pub fn handle_global_hotkey(self: &Arc<Self>, lx_key: &str) -> bool {
        if let Some(win) = self.main_window() {
            let _ = win.emit("winMain_key_down", json!({ "type": "global", "key": lx_key }));
            return true;
        }

        // Map config action keys when window is destroyed
        let Some(app) = self.app.lock().clone() else {
            return false;
        };
        let storage = app.state::<Arc<AppStorage>>();
        let cfg = storage.get_hot_key_config();
        let action = cfg
            .get("global")
            .and_then(|g| g.get("keys"))
            .and_then(|k| k.get(lx_key))
            .and_then(|entry| entry.get("action"))
            .and_then(|a| a.as_str())
            .unwrap_or("");

        match action {
            "common_toggle_hide" | "common_toggle_min" | "common_toggle_close" | "common_min" => {
                let _ = ensure_main_window(&app);
            }
            "player_toggle_play" => self.handle_smtc_action(SmtcAction::Toggle),
            "player_next" => self.handle_tray_action("next"),
            "player_prev" => self.handle_tray_action("prev"),
            "player_seekforward" => self.handle_smtc_action(SmtcAction::SeekForward),
            "player_seekbackward" => self.handle_smtc_action(SmtcAction::SeekBackward),
            "player_volume_up" => self.adjust_volume(0.04),
            "player_volume_down" => self.adjust_volume(-0.04),
            "player_volume_mute" => {
                let next_mute = !self.audio.snapshot().muted;
                self.audio.set_mute(next_mute);
                let _ = storage.save_setting(json!({ "player.isMute": next_mute }));
            }
            _ => {}
        }
        true
    }

    fn adjust_volume(&self, delta: f32) {
        let cur = self.audio.snapshot().volume;
        let next = (cur + delta).clamp(0.0, 1.0);
        self.audio.set_volume(next);
        let app_opt = self.app.lock().clone();
        if let Some(app) = app_opt {
            let storage = app.state::<Arc<AppStorage>>();
            let _ = storage.save_setting(json!({ "player.volume": next }));
        }
    }

    pub fn handle_smtc_action(self: &Arc<Self>, action: SmtcAction) {
        if let Some(win) = self.main_window() {
            let msg = match action {
                SmtcAction::Play => json!({ "action": "play" }),
                SmtcAction::Pause => json!({ "action": "pause" }),
                SmtcAction::Toggle => {
                    let act = if self.audio.is_playing() { "pause" } else { "play" };
                    json!({ "action": act })
                }
                SmtcAction::Next => json!({ "action": "next" }),
                SmtcAction::Previous => json!({ "action": "prev" }),
                SmtcAction::Stop => {
                    self.audio.stop();
                    return;
                }
                SmtcAction::SeekForward => {
                    let snap = self.audio.snapshot();
                    let next = ((snap.position_ms as f64 / 1000.0) + 5.0)
                        .min(snap.duration_ms as f64 / 1000.0);
                    json!({ "action": "seek", "data": next })
                }
                SmtcAction::SeekBackward => {
                    let snap = self.audio.snapshot();
                    let next = ((snap.position_ms as f64 / 1000.0) - 5.0).max(0.0);
                    json!({ "action": "seek", "data": next })
                }
                SmtcAction::SetPositionSec(sec) => json!({ "action": "seek", "data": sec }),
            };
            let _ = win.emit("winMain_player_action_on_button_click", msg);
            return;
        }

        let me = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            match action {
                SmtcAction::Play => {
                    let _ = me.audio.play();
                }
                SmtcAction::Pause => me.audio.pause(),
                SmtcAction::Toggle => {
                    if me.audio.is_playing() {
                        me.audio.pause();
                    } else {
                        let _ = me.audio.play();
                    }
                }
                SmtcAction::Next => {
                    let _ = me.play_next(false).await;
                }
                SmtcAction::Previous => {
                    let _ = me.play_prev().await;
                }
                SmtcAction::Stop => me.audio.stop(),
                SmtcAction::SeekForward => {
                    let snap = me.audio.snapshot();
                    let next = ((snap.position_ms as f64 / 1000.0) + 5.0)
                        .min(snap.duration_ms as f64 / 1000.0);
                    me.audio.seek(next);
                }
                SmtcAction::SeekBackward => {
                    let snap = me.audio.snapshot();
                    let next = ((snap.position_ms as f64 / 1000.0) - 5.0).max(0.0);
                    me.audio.seek(next);
                }
                SmtcAction::SetPositionSec(sec) => me.audio.seek(sec),
            }
        });
    }

    pub async fn run_event_loops(
        self: Arc<Self>,
        mut audio_rx: tokio_mpsc::UnboundedReceiver<AudioInternalEvent>,
        mut smtc_rx: tokio_mpsc::UnboundedReceiver<SmtcAction>,
    ) {
        let mut last_smtc_pos_sync = std::time::Instant::now();
        loop {
            tokio::select! {
                Some(first_evt) = audio_rx.recv() => {
                    let mut batch = vec![first_evt];
                    while let Ok(more) = audio_rx.try_recv() {
                        batch.push(more);
                    }
                    for evt in coalesce_audio_events(batch) {
                    // Clone the AppHandle and release `self.app` lock BEFORE any cross-thread
                    // state queries or emits. Holding the mutex across emit / Win32 marshalling
                    // can stall the background audio loop when the window is hidden or occluded.
                    let app_handle = self.app.lock().clone();
                    let main_win = app_handle
                        .as_ref()
                        .and_then(|app| app.get_webview_window("main"));
                    let has_main = main_win.is_some();
                    match &evt {
                        AudioInternalEvent::Playing { .. } => {
                            if let Some(app) = app_handle.as_ref() {
                                app.state::<Arc<WindowState>>().is_playing.store(true, Ordering::Relaxed);
                                app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                                    .update_state(app, None, Some(true), None);
                            }
                            let pos = self.audio.snapshot().position_ms;
                            self.smtc.update_playback(SmtcPlayState::Playing, pos);
                        }
                        AudioInternalEvent::Paused { .. } => {
                            if let Some(app) = app_handle.as_ref() {
                                app.state::<Arc<WindowState>>().is_playing.store(false, Ordering::Relaxed);
                                app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                                    .update_state(app, None, Some(false), None);
                            }
                            let pos = self.audio.snapshot().position_ms;
                            self.smtc.update_playback(SmtcPlayState::Paused, pos);
                        }
                        AudioInternalEvent::Emptied { .. } => {
                            if let Some(app) = app_handle.as_ref() {
                                app.state::<Arc<WindowState>>().is_playing.store(false, Ordering::Relaxed);
                                app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                                    .update_state(app, None, Some(false), None);
                            }
                            self.smtc.update_playback(SmtcPlayState::Stopped, 0);
                        }
                        AudioInternalEvent::LoadedData { duration_ms, .. } | AudioInternalEvent::CanPlay { duration_ms, .. } => {
                            if *duration_ms > 0 {
                                let meta_opt = {
                                    let st = self.state.lock();
                                    st.current_track.as_ref().map(|t| (
                                        t.name.clone(),
                                        t.singer.clone(),
                                        t.album_name.clone(),
                                        if st.pic_url.is_empty() { None } else { Some(st.pic_url.clone()) },
                                    ))
                                };
                                if let Some((title, artist, album, pic)) = meta_opt {
                                    self.smtc.update_metadata(title, artist, album, pic, *duration_ms);
                                }
                            }
                        }
                        AudioInternalEvent::Progress { position_ms, .. } => {
                            if last_smtc_pos_sync.elapsed() >= std::time::Duration::from_secs(1) {
                                last_smtc_pos_sync = std::time::Instant::now();
                                self.smtc.update_playback(SmtcPlayState::Playing, *position_ms);
                            }
                        }
                        AudioInternalEvent::GaplessTransition { from_epoch, to_epoch, .. }
                        | AudioInternalEvent::AutoMixTransition { from_epoch, to_epoch, .. } if !has_main => {
                            // Main-window teardown clears the frontend-staged successor;
                            // normal headless advancement must use Ended -> play_next.
                            eprintln!(
                                "[lx-queue] Unexpected headless audio transition {from_epoch} -> {to_epoch}; expected Ended -> play_next"
                            );
                        }
                        AudioInternalEvent::Ended { .. } => {
                            if let Some(app) = app_handle.as_ref() {
                                app.state::<Arc<WindowState>>().is_playing.store(false, Ordering::Relaxed);
                                app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                                    .update_state(app, None, Some(false), None);
                            }
                            if !has_main {
                                let me = Arc::clone(&self);
                                tauri::async_runtime::spawn(async move {
                                    let _ = me.play_next(true).await;
                                });
                            }
                        }
                        AudioInternalEvent::Error { .. } => {
                            if let Some(app) = app_handle.as_ref() {
                                app.state::<Arc<WindowState>>().is_playing.store(false, Ordering::Relaxed);
                                app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                                    .update_state(app, None, Some(false), None);
                            }
                            if !has_main {
                                let selection = self.state.lock().selection();
                                if let Some(selection) = selection {
                                    let me = Arc::clone(&self);
                                    tauri::async_runtime::spawn(async move {
                                        let _ = me.handle_background_error(selection).await;
                                    });
                                }
                            }
                        }
                        _ => {}
                    }

                    if let Some(win) = main_win {
                        let can_emit_live = app_handle
                            .as_ref()
                            .map(|app| {
                                app.state::<Arc<WindowState>>().can_emit_live_stream()
                            })
                            .unwrap_or(false);
                        match evt {
                            AudioInternalEvent::Progress { .. } => {
                                if can_emit_live {
                                    let _ = win.emit("audio_progress", &evt);
                                }
                            }
                            AudioInternalEvent::LowFreq { value } => {
                                if can_emit_live {
                                    let _ = win.emit("audio_low_freq", value);
                                }
                            }
                            AudioInternalEvent::Spectrum { bins } => {
                                if can_emit_live {
                                    let _ = win.emit("audio_spectrum", bins);
                                }
                            }
                            AudioInternalEvent::GaplessTransition { from_epoch, to_epoch, duration_ms } => {
                                let _ = win.emit("audio_gapless_transition", json!({
                                    "fromEpoch": from_epoch,
                                    "toEpoch": to_epoch,
                                    "durationMs": duration_ms,
                                }));
                            }
                            AudioInternalEvent::AutoMixState { phase, strategy, from_bpm, to_bpm, mix_duration_ms } => {
                                let _ = win.emit("audio_automix_state", json!({
                                    "phase": phase,
                                    "strategy": strategy.map(|strategy| strategy.as_str()),
                                    "fromBpm": from_bpm,
                                    "toBpm": to_bpm,
                                    "mixDurationMs": mix_duration_ms,
                                }));
                            }
                            AudioInternalEvent::AutoMixTransition { from_epoch, to_epoch, duration_ms, position_ms, effective_playback_rate } => {
                                let _ = win.emit("audio_automix_transition", json!({
                                    "fromEpoch": from_epoch,
                                    "toEpoch": to_epoch,
                                    "durationMs": duration_ms,
                                    "positionMs": position_ms,
                                    "effectivePlaybackRate": effective_playback_rate,
                                }));
                            }
                            AudioInternalEvent::DeviceChanged => {
                                let _ = win.emit("audio_device_changed", Value::Null);
                            }
                            other => {
                                let _ = win.emit("audio_event", &other);
                            }
                        }
                    }
                    }
                }
                Some(act) = smtc_rx.recv() => {
                    self.handle_smtc_action(act);
                }
                else => break,
            }
        }
    }

    async fn handle_background_error(
        self: &Arc<Self>,
        selection: TrackSelection,
    ) -> Result<(), String> {
        let (track, should_retry) = {
            let mut st = self.state.lock();
            if !st.is_current_selection(&selection) {
                return Ok(());
            }
            let Some(track) = st.current_track.clone() else {
                return Ok(());
            };
            let should_retry = st.error_retry_count < 2;
            if should_retry {
                st.error_retry_count += 1;
            }
            (track, should_retry)
        };

        // Resolve without blocking Next/Prev. The selection is checked atomically with
        // audio.load(), so an in-flight refresh can never replace a newer selection.
        if should_retry && self.resolve_and_load(&track, true, &selection).await.is_ok() {
            return Ok(());
        }

        let auto_skip = {
            let app_opt = self.app.lock().clone();
            app_opt
                .as_ref()
                .map(|app| app.state::<Arc<AppStorage>>().get_setting_bool("player.autoSkipOnError", true))
                .unwrap_or(true)
        };
        if auto_skip {
            self.play_next_if_current(true, Some(&selection)).await?;
        }
        Ok(())
    }

    pub async fn play_next(self: &Arc<Self>, is_auto: bool) -> Result<(), String> {
        self.play_next_if_current(is_auto, None).await
    }

    async fn play_next_if_current(
        self: &Arc<Self>,
        is_auto: bool,
        expected_selection: Option<&TrackSelection>,
    ) -> Result<(), String> {
        let _guard = self.resolve_lock.lock().await;
        let (track, selection) = {
            let mut st = self.state.lock();
            if expected_selection.is_some_and(|selection| !st.is_current_selection(selection)) {
                return Ok(());
            }
            st.track_generation = st.track_generation.saturating_add(1);
            let next = if !st.temp_play_list.is_empty() {
                let first = st.temp_play_list.remove(0);
                st.is_temp_play = true;
                st.current_list_id = first.list_id.or_else(|| st.list_id.clone());
                st.current_track = Some(first.music_info.clone());
                st.error_retry_count = 0;
                st.background_advanced = true;
                Some(first.music_info)
            } else {
                let mut method = st.toggle_play_method.clone();
                if !is_auto && matches!(method.as_str(), "list" | "singleLoop" | "none") {
                    method = "listLoop".to_string();
                }
                if method == "singleLoop" && is_auto {
                    st.current_track.clone()
                } else if st.player_list.is_empty() {
                    None
                } else {
                    let cur_idx = st
                        .current_track
                        .as_ref()
                        .and_then(|c| st.player_list.iter().position(|t| t.id == c.id))
                        .unwrap_or_else(|| (st.player_play_index.max(0) as usize).min(st.player_list.len() - 1));
                    let next_idx = match method.as_str() {
                        "listLoop" | "random" => Some((cur_idx + 1) % st.player_list.len()),
                        "list" => {
                            if cur_idx + 1 < st.player_list.len() {
                                Some(cur_idx + 1)
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some(ni) = next_idx {
                        let track = st.player_list[ni].clone();
                        st.player_play_index = ni as i64;
                        st.play_index = ni as i64;
                        st.is_temp_play = false;
                        st.current_list_id = st.list_id.clone();
                        st.current_track = Some(track.clone());
                        st.error_retry_count = 0;
                        st.background_advanced = true;
                        Some(track)
                    } else {
                        None
                    }
                }
            };
            let Some(track) = next else {
                self.audio.stop();
                return Ok(());
            };
            let Some(selection) = st.selection() else {
                return Ok(());
            };
            (track, selection)
        };

        if self.resolve_and_load(&track, false, &selection).await.is_err() {
            let st = self.state.lock();
            if st.is_current_selection(&selection) {
                self.audio.stop();
            }
        }
        Ok(())
    }

    pub async fn play_prev(self: &Arc<Self>) -> Result<(), String> {
        let _guard = self.resolve_lock.lock().await;
        let (track, selection) = {
            let mut st = self.state.lock();
            st.track_generation = st.track_generation.saturating_add(1);
            let prev = if st.player_list.is_empty() {
                None
            } else {
                let cur_idx = st
                    .current_track
                    .as_ref()
                    .and_then(|c| st.player_list.iter().position(|t| t.id == c.id))
                    .unwrap_or_else(|| (st.player_play_index.max(0) as usize).min(st.player_list.len() - 1));
                let prev_idx = if cur_idx == 0 {
                    st.player_list.len() - 1
                } else {
                    cur_idx - 1
                };
                let track = st.player_list[prev_idx].clone();
                st.player_play_index = prev_idx as i64;
                st.play_index = prev_idx as i64;
                st.is_temp_play = false;
                st.current_list_id = st.list_id.clone();
                st.current_track = Some(track.clone());
                st.error_retry_count = 0;
                st.background_advanced = true;
                Some(track)
            };
            let Some(track) = prev else {
                self.audio.stop();
                return Ok(());
            };
            let Some(selection) = st.selection() else {
                return Ok(());
            };
            (track, selection)
        };

        self.resolve_and_load(&track, false, &selection).await
    }

    async fn resolve_and_load(
        &self,
        track: &QueueTrack,
        is_refresh: bool,
        selection: &TrackSelection,
    ) -> Result<(), String> {
        if !self.state.lock().is_current_selection(selection) {
            return Ok(());
        }
        let app = self
            .app
            .lock()
            .clone()
            .ok_or_else(|| "AppHandle not attached".to_string())?;
        let storage = app.state::<Arc<AppStorage>>();
        let db = app.state::<Arc<SqliteDb>>();
        let user_api = app.state::<Arc<UserApiManager>>();
        let proxy_cfg = storage.get_proxy_config();

        if track.source == "local" {
            let fp = track
                .meta
                .get("filePath")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if !fp.is_empty() && Path::new(fp).is_file() {
                self.load_track_if_current(track, selection, fp.to_string(), None, &app);
                return Ok(());
            }
        }

        let target_quality = self.pick_quality(track, &user_api);
        let cache_key = format!("{}_{}", track.id, target_quality);
        if !is_refresh {
            if let Ok(cached) = db.get_music_url(&cache_key) {
                if !cached.is_empty() {
                    self.load_track_if_current(track, selection, cached, proxy_cfg, &app);
                    return Ok(());
                }
            }
        }

        let seq = BG_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
        let req_key = format!("bg_req_{seq}");
        let old_info = build_old_music_info_json(track);
        let res = user_api
            .request_user_api(
                req_key,
                json!({
                    "source": track.source,
                    "action": "musicUrl",
                    "info": {
                        "type": target_quality,
                        "musicInfo": old_info,
                    }
                }),
            )
            .await?;

        let url = res
            .get("data")
            .and_then(|d| d.get("url"))
            .and_then(|u| u.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if url.is_empty() {
            return Err("empty url from user_api".to_string());
        }
        let actual_q = res
            .get("data")
            .and_then(|d| d.get("type"))
            .and_then(|t| t.as_str())
            .unwrap_or(&target_quality);
        let _ = db.save_music_url(&format!("{}_{}", track.id, actual_q), &url);

        self.load_track_if_current(track, selection, url, proxy_cfg, &app);
        Ok(())
    }

    fn pick_quality(&self, track: &QueueTrack, user_api: &UserApiManager) -> String {
        let (pref, cached_qualities) = {
            let st = self.state.lock();
            (
                st.play_quality.clone(),
                st.quality_list.get(&track.source).cloned().unwrap_or_default(),
            )
        };
        let supported = if cached_qualities.is_empty() {
            user_api.get_supported_qualities(&track.source)
        } else {
            cached_qualities
        };
        let meta_qs = track.meta.get("_qualitys");

        if let Some(start_idx) = TRY_QUALITIES.iter().position(|&q| q == pref) {
            for &q in &TRY_QUALITIES[start_idx..] {
                let track_has = meta_qs.and_then(|m| m.get(q)).is_some_and(|v| !v.is_null());
                let api_has = supported.is_empty() || supported.iter().any(|s| s == q);
                if track_has && api_has {
                    return q.to_string();
                }
            }
        }
        "128k".to_string()
    }

    fn load_track_if_current(
        &self,
        track: &QueueTrack,
        selection: &TrackSelection,
        src: String,
        proxy: Option<ProxyConfig>,
        app: &AppHandle,
    ) {
        let pic_url = track
            .meta
            .get("picUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let (list_id, index) = {
            let mut st = self.state.lock();
            if !st.is_current_selection(selection) {
                return;
            }
            // Hold the selection lock through the synchronous load commit, including
            // local/cache hits; frontend sync must not race the check and load.
            self.audio.load(src, proxy, None, true);
            st.pic_url = pic_url.clone();
            (st.current_list_id.clone(), st.play_index)
        };
        let dur_ms = parse_interval_ms(&track.interval);
        self.smtc.update_metadata(
            track.name.clone(),
            track.singer.clone(),
            track.album_name.clone(),
            if pic_url.is_empty() { None } else { Some(pic_url) },
            dur_ms,
        );
        self.update_tray_tooltip(&track.name, &track.singer);

        if let Some(lid) = list_id {
            let storage = app.state::<Arc<AppStorage>>();
            let _ = storage.save_data(
                "playInfo",
                json!({
                    "time": 0,
                    "maxTime": (dur_ms as f64) / 1000.0,
                    "listId": lid,
                    "index": index,
                }),
            );
        }
    }
}

fn is_coalescable_stream_pair(a: &AudioInternalEvent, b: &AudioInternalEvent) -> bool {
    matches!(
        (a, b),
        (
            AudioInternalEvent::Progress { .. },
            AudioInternalEvent::Progress { .. }
        ) | (
            AudioInternalEvent::LowFreq { .. },
            AudioInternalEvent::LowFreq { .. }
        ) | (
            AudioInternalEvent::Spectrum { .. },
            AudioInternalEvent::Spectrum { .. }
        )
    )
}

fn coalesce_audio_events(events: Vec<AudioInternalEvent>) -> Vec<AudioInternalEvent> {
    let mut out: Vec<AudioInternalEvent> = Vec::with_capacity(events.len());
    for evt in events {
        let replace = out
            .last()
            .is_some_and(|last| is_coalescable_stream_pair(last, &evt));
        if replace {
            out.pop();
        }
        out.push(evt);
    }
    out
}

fn parse_interval_ms(interval: &str) -> u64 {
    let mut parts = interval.trim().split(':');
    let (Some(a), Some(b)) = (parts.next(), parts.next()) else {
        return 0;
    };
    let mins: u64 = a.parse().unwrap_or(0);
    let secs: u64 = b.parse().unwrap_or(0);
    mins.saturating_mul(60)
        .saturating_add(secs)
        .saturating_mul(1000)
}

pub fn build_old_music_info_json(minfo: &QueueTrack) -> Value {
    let songmid = minfo
        .meta
        .get("songId")
        .cloned()
        .unwrap_or_else(|| Value::String(minfo.id.clone()));
    let img = minfo
        .meta
        .get("picUrl")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()));
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), Value::String(minfo.name.clone()));
    obj.insert("singer".into(), Value::String(minfo.singer.clone()));
    obj.insert("source".into(), Value::String(minfo.source.clone()));
    obj.insert("songmid".into(), songmid);
    obj.insert("interval".into(), Value::String(minfo.interval.clone()));
    obj.insert("albumName".into(), Value::String(minfo.album_name.clone()));
    obj.insert("img".into(), img);
    obj.insert("typeUrl".into(), json!({}));

    if minfo.source == "local" {
        obj.insert(
            "filePath".into(),
            minfo.meta.get("filePath").cloned().unwrap_or(Value::Null),
        );
        obj.insert(
            "ext".into(),
            minfo.meta.get("ext").cloned().unwrap_or(Value::Null),
        );
        obj.insert("albumId".into(), Value::String(String::new()));
        obj.insert("types".into(), json!([]));
        obj.insert("_types".into(), json!({}));
    } else {
        obj.insert(
            "albumId".into(),
            minfo.meta.get("albumId").cloned().unwrap_or_else(|| Value::String(String::new())),
        );
        obj.insert(
            "types".into(),
            minfo.meta.get("qualitys").cloned().unwrap_or_else(|| json!([])),
        );
        obj.insert(
            "_types".into(),
            minfo.meta.get("_qualitys").cloned().unwrap_or_else(|| json!({})),
        );
        if minfo.meta.get("explicit").and_then(|v| v.as_bool()).unwrap_or(false) {
            obj.insert("explicit".into(), Value::Bool(true));
        }
        match minfo.source.as_str() {
            "kg" => {
                if let Some(v) = minfo.meta.get("hash") {
                    obj.insert("hash".into(), v.clone());
                }
                if let Some(v) = minfo.meta.get("albumAudioId") {
                    obj.insert("albumAudioId".into(), v.clone());
                }
            }
            "tx" => {
                if let Some(v) = minfo.meta.get("strMediaMid") {
                    obj.insert("strMediaMid".into(), v.clone());
                }
                if let Some(v) = minfo.meta.get("albumMid") {
                    obj.insert("albumMid".into(), v.clone());
                }
                if let Some(v) = minfo.meta.get("id") {
                    obj.insert("songId".into(), v.clone());
                }
            }
            "mg" => {
                for k in ["copyrightId", "lrcUrl", "mrcUrl", "trcUrl"] {
                    if let Some(v) = minfo.meta.get(k) {
                        obj.insert(k.into(), v.clone());
                    }
                }
            }
            _ => {}
        }
    }
    Value::Object(obj)
}

#[tauri::command]
pub async fn player_sync_queue(
    payload: QueueSyncPayload,
    queue: State<'_, Arc<BackgroundQueueController>>,
) -> Result<(), String> {
    queue.sync_from_frontend(payload);
    Ok(())
}

#[tauri::command]
pub async fn player_get_full_state(
    queue: State<'_, Arc<BackgroundQueueController>>,
) -> Result<PlayerFullStateDto, String> {
    Ok(queue.full_state())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_retry_rejects_changed_generation_index_or_local_track() {
        let track: QueueTrack = serde_json::from_value(json!({
            "id": "online_1", "name": "Song", "singer": "Singer", "source": "wy"
        }))
        .unwrap();
        let mut st = PlayQueueState {
            current_track: Some(track.clone()),
            player_play_index: 0,
            play_index: 0,
            ..PlayQueueState::default()
        };
        let original = st.selection().unwrap();
        assert!(st.is_current_selection(&original));

        // Re-selecting the same ID/index still invalidates an older in-flight retry.
        st.track_generation += 1;
        assert!(!st.is_current_selection(&original));
        let retry = st.selection().unwrap();
        assert!(st.is_current_selection(&retry));

        st.player_play_index = 1;
        assert!(!st.is_current_selection(&retry));
        st.player_play_index = 0;
        st.play_index = 1;
        assert!(!st.is_current_selection(&retry));
        st.play_index = 0;

        // Also check identity independently of generation/index, including local Play.
        st.current_track = Some(QueueTrack {
            id: "local_2".into(),
            source: "local".into(),
            meta: json!({ "filePath": "F:/Music/local.wav" }),
            ..track.clone()
        });
        assert!(!st.is_current_selection(&retry));
        st.current_track = Some(track);
        st.track_generation += 1;
        assert!(!st.is_current_selection(&retry), "away-and-back must stay stale");
    }

    #[test]
    fn old_music_info_maps_source_specific_fields() {
        let track = QueueTrack {
            id: "tx_001".to_string(),
            name: "Song".to_string(),
            singer: "Singer".to_string(),
            album_name: "Album".to_string(),
            interval: "03:30".to_string(),
            source: "tx".to_string(),
            meta: json!({
                "songId": "001ABC",
                "strMediaMid": "001MID",
                "albumMid": "002ALB",
                "id": 123456,
                "qualitys": [{"type":"320k","size":"8MB"}],
                "_qualitys": {"320k": {"size":"8MB"}}
            }),
        };
        let mapped = build_old_music_info_json(&track);
        assert_eq!(mapped["songmid"], "001ABC");
        assert_eq!(mapped["strMediaMid"], "001MID");
        assert_eq!(mapped["songId"], 123456);
    }

    #[test]
    fn parse_interval_ms_handles_edge_cases_without_overflow() {
        assert_eq!(parse_interval_ms("03:30"), 210_000);
        assert_eq!(parse_interval_ms(" 00:05 "), 5_000);
        assert_eq!(parse_interval_ms(""), 0);
        assert_eq!(parse_interval_ms("42"), 0);
        assert_eq!(parse_interval_ms("aa:bb"), 0);
        assert_eq!(parse_interval_ms("184467440737095516:0"), u64::MAX);
        assert_eq!(parse_interval_ms("99999999999999999999:0"), 0);
    }

    #[test]
    fn coalesce_audio_events_merges_only_consecutive_stream_updates() {
        let events = vec![
            AudioInternalEvent::Progress {
                epoch: 1,
                position_ms: 1,
                duration_ms: 10,
                playback_rate: 1.0,
                sent_unix_ms: 1,
            },
            AudioInternalEvent::Progress {
                epoch: 1,
                position_ms: 2,
                duration_ms: 10,
                playback_rate: 1.0,
                sent_unix_ms: 2,
            },
            AudioInternalEvent::LowFreq { value: 0.1 },
            AudioInternalEvent::LowFreq { value: 0.2 },
            AudioInternalEvent::Spectrum { bins: vec![1, 2] },
            AudioInternalEvent::Progress {
                epoch: 1,
                position_ms: 3,
                duration_ms: 10,
                playback_rate: 1.0,
                sent_unix_ms: 3,
            },
            AudioInternalEvent::Paused { epoch: 1 },
            AudioInternalEvent::Paused { epoch: 1 },
            AudioInternalEvent::Progress {
                epoch: 1,
                position_ms: 4,
                duration_ms: 10,
                playback_rate: 1.0,
                sent_unix_ms: 4,
            },
            AudioInternalEvent::Spectrum { bins: vec![3] },
            AudioInternalEvent::Spectrum { bins: vec![4, 5] },
        ];
        let out = coalesce_audio_events(events);
        assert_eq!(out.len(), 8);
        assert!(matches!(&out[0], AudioInternalEvent::Progress { position_ms: 2, .. }));
        assert!(matches!(&out[1], AudioInternalEvent::LowFreq { value } if (*value - 0.2).abs() < 1e-6));
        assert!(matches!(&out[2], AudioInternalEvent::Spectrum { bins } if bins == &vec![1u8, 2]));
        assert!(matches!(&out[3], AudioInternalEvent::Progress { position_ms: 3, .. }));
        assert!(matches!(&out[4], AudioInternalEvent::Paused { .. }));
        assert!(matches!(&out[5], AudioInternalEvent::Paused { .. }));
        assert!(matches!(&out[6], AudioInternalEvent::Progress { position_ms: 4, .. }));
        assert!(matches!(&out[7], AudioInternalEvent::Spectrum { bins } if bins == &vec![4u8, 5]));
    }

    #[test]
    fn coalesce_audio_events_preserves_every_automix_state_and_handoff() {
        let state = AudioInternalEvent::AutoMixState {
            phase: crate::audio::automix_types::AutoMixPhase::Mixing,
            strategy: Some(crate::audio::automix_types::TransitionStrategy::SmoothEnergyFade),
            from_bpm: Some(120.0), to_bpm: Some(124.0), mix_duration_ms: Some(5000),
        };
        let transition = AudioInternalEvent::AutoMixTransition {
            from_epoch: 1, to_epoch: 2, duration_ms: 50_000, position_ms: 4500, effective_playback_rate: 0.99,
        };
        let events = coalesce_audio_events(vec![state.clone(), state, transition.clone(), transition]);
        assert_eq!(events.len(), 4);
        assert!(matches!(events[0], AudioInternalEvent::AutoMixState { .. }));
        assert!(matches!(events[1], AudioInternalEvent::AutoMixState { .. }));
        assert!(matches!(events[2], AudioInternalEvent::AutoMixTransition { .. }));
        assert!(matches!(events[3], AudioInternalEvent::AutoMixTransition { .. }));
    }

    #[test]
    fn old_music_info_maps_local_kg_mg_and_explicit_fields() {
        let local = QueueTrack {
            id: "local_1".into(),
            name: "Local".into(),
            singer: "S".into(),
            album_name: String::new(),
            interval: "00:30".into(),
            source: "local".into(),
            meta: json!({ "filePath": "C:\\a.mp3", "ext": "mp3" }),
        };
        let mapped = build_old_music_info_json(&local);
        assert_eq!(mapped["filePath"], "C:\\a.mp3");
        assert_eq!(mapped["ext"], "mp3");
        assert_eq!(mapped["types"], json!([]));
        assert!(mapped.get("hash").is_none());

        let kg = QueueTrack {
            id: "kg_1".into(),
            name: "KG".into(),
            singer: "S".into(),
            album_name: "Al".into(),
            interval: "01:00".into(),
            source: "kg".into(),
            meta: json!({ "hash": "HASH", "albumAudioId": 42, "explicit": true }),
        };
        let mapped_kg = build_old_music_info_json(&kg);
        assert_eq!(mapped_kg["hash"], "HASH");
        assert_eq!(mapped_kg["albumAudioId"], 42);
        assert_eq!(mapped_kg["explicit"], true);
        assert_eq!(mapped_kg["albumId"], "");

        let mg = QueueTrack {
            id: "mg_1".into(),
            name: "MG".into(),
            singer: "S".into(),
            album_name: "Al".into(),
            interval: "02:00".into(),
            source: "mg".into(),
            meta: json!({
                "copyrightId": "C1",
                "lrcUrl": "L",
                "mrcUrl": "M",
                "trcUrl": "T",
                "explicit": false
            }),
        };
        let mapped_mg = build_old_music_info_json(&mg);
        assert_eq!(mapped_mg["copyrightId"], "C1");
        assert_eq!(mapped_mg["lrcUrl"], "L");
        assert_eq!(mapped_mg["mrcUrl"], "M");
        assert_eq!(mapped_mg["trcUrl"], "T");
        assert!(mapped_mg.get("explicit").is_none());
    }

    #[test]
    fn queue_sync_payload_deserializes_with_defaults() {
        let minimal: QueueSyncPayload = serde_json::from_value(json!({})).unwrap();
        assert!(minimal.list_id.is_none());
        assert!(minimal.player_list.is_none());
        assert!(minimal.temp_play_list.is_none());

        let full: QueueSyncPayload = serde_json::from_value(json!({
            "listId": "userlist_1",
            "playerList": [{ "id": "m1", "name": "N", "singer": "S", "source": "wy" }],
            "listRevision": 7,
            "playerPlayIndex": 0,
            "playIndex": 0,
            "tempPlayList": [{ "musicInfo": { "id": "m2", "name": "T", "singer": "S", "source": "tx" } }],
            "togglePlayMethod": "random",
            "playQuality": "320k"
        }))
        .unwrap();
        assert_eq!(full.list_id.as_deref(), Some("userlist_1"));
        let tracks = full.player_list.as_ref().unwrap();
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].album_name, "");
        assert_eq!(full.temp_play_list.as_ref().unwrap()[0].is_temp_play, true);
        assert_eq!(full.toggle_play_method.as_deref(), Some("random"));
    }
}
