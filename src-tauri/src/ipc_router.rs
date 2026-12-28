use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use parking_lot::{Mutex, RwLock};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tokio::sync::oneshot;

use crate::lyric_decode::{decode_kw_lyric_internal, decode_qrc_internal};
use crate::storage::db::{
    ArtistAvatarCacheEntry, DislikeMusicInfo, LibraryAlbumInfo, LibraryArtistInfo, LyricInfo,
    SqliteDb, UserListInfo,
};
use crate::storage::AppStorage;
use crate::user_api::UserApiManager;

pub const WINDOW_SIZES: &[(u32, u32)] = &[
    (828, 540),
    (960, 620),
    (1140, 736),
    (1440, 900),
    (1460, 920),
    (1580, 990),
    (1700, 1070),
];

pub fn size_for_id(id: usize) -> (u32, u32) {
    WINDOW_SIZES.get(id).copied().unwrap_or((1440, 900))
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_mono_ms() -> u64 {
    static MONO_EPOCH: OnceLock<Instant> = OnceLock::new();
    let origin = MONO_EPOCH.get_or_init(Instant::now);
    origin.elapsed().as_millis() as u64
}

pub struct WindowState {
    pub inited_sent: AtomicBool,
    pub is_playing: AtomicBool,
    pub last_maximized: AtomicBool,
    pub last_fullscreen: AtomicBool,
    pub last_minimized: AtomicBool,
    pub window_hidden: AtomicBool,
    pub frontend_visible: AtomicBool,
    pub last_renderer_heartbeat_ms: AtomicU64,
    pub tray_icon: Mutex<Option<tauri::tray::TrayIcon>>,
    pub last_tray_tooltip: Mutex<String>,
}

impl WindowState {
    pub fn new() -> Self {
        Self {
            inited_sent: AtomicBool::new(false),
            is_playing: AtomicBool::new(false),
            last_maximized: AtomicBool::new(false),
            last_fullscreen: AtomicBool::new(false),
            last_minimized: AtomicBool::new(false),
            window_hidden: AtomicBool::new(false),
            frontend_visible: AtomicBool::new(true),
            last_renderer_heartbeat_ms: AtomicU64::new(now_mono_ms()),
            tray_icon: Mutex::new(None),
            last_tray_tooltip: Mutex::new(String::new()),
        }
    }

    pub fn touch_renderer_heartbeat(&self) {
        self.last_renderer_heartbeat_ms
            .store(now_mono_ms(), Ordering::Relaxed);
    }

    /// Lock-free, cross-thread-safe check used on the background queue hot path.
    /// Never call `WebviewWindow::is_visible()` / `is_minimized()` here: on non-main
    /// threads they round-trip through the Win32 UI thread and block on `rx.recv()`.
    pub fn can_emit_live_stream(&self) -> bool {
        if self.window_hidden.load(Ordering::Relaxed)
            || self.last_minimized.load(Ordering::Relaxed)
            || !self.frontend_visible.load(Ordering::Relaxed)
        {
            return false;
        }
        now_mono_ms().saturating_sub(self.last_renderer_heartbeat_ms.load(Ordering::Relaxed)) <= 4_500
    }

    pub fn set_tray_tooltip(&self, tip: String) {
        {
            let mut last = self.last_tray_tooltip.lock();
            if *last == tip {
                return;
            }
            *last = tip.clone();
        }
        // Release tray_icon mutex before tray.set_tooltip(), which marshals to the main
        // thread via run_item_main_thread! + rx.recv() and would deadlock against main-thread callers.
        let Some(tray) = self.tray_icon.lock().clone() else {
            return;
        };
        tauri::async_runtime::spawn_blocking(move || {
            let _ = tray.set_tooltip(Some(tip));
        });
    }
}

pub struct HotkeyManager {
    registered_status: RwLock<HashMap<String, Value>>,
    registered_shortcuts: Mutex<HashMap<u32, String>>,
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            registered_status: RwLock::new(HashMap::new()),
            registered_shortcuts: Mutex::new(HashMap::new()),
        }
    }

    pub fn status_value(&self) -> Value {
        let guard = self.registered_status.read();
        let mut obj = serde_json::Map::new();
        for (k, v) in guard.iter() {
            obj.insert(k.clone(), v.clone());
        }
        Value::Object(obj)
    }

    pub fn sync_from_config(&self, app: &AppHandle, storage: &AppStorage) {
        let cfg = storage.get_hot_key_config();
        let global = cfg.get("global").unwrap_or(&Value::Null);
        let enable = global
            .get("enable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let gs = app.global_shortcut();
        let _ = gs.unregister_all();
        self.registered_shortcuts.lock().clear();

        let mut status_map = HashMap::new();
        if let Some(keys) = global.get("keys").and_then(|v| v.as_object()) {
            for (lx_key, info) in keys {
                let mut ok = false;
                if enable {
                    if let Some(shortcut) = parse_lx_shortcut(lx_key) {
                        let shortcut_id = shortcut.id();
                        let lx_key_owned = lx_key.clone();
                        let reg_res = gs.on_shortcut(shortcut, move |app_handle, _, event| {
                            if event.state == ShortcutState::Pressed {
                                if let Some(queue) = app_handle
                                    .try_state::<Arc<crate::queue::BackgroundQueueController>>()
                                {
                                    queue.handle_global_hotkey(&lx_key_owned);
                                } else {
                                    let _ = app_handle.emit(
                                        "winMain_key_down",
                                        json!({ "type": "global", "key": lx_key_owned }),
                                    );
                                }
                            }
                        });
                        if reg_res.is_ok() {
                            self.registered_shortcuts
                                .lock()
                                .insert(shortcut_id, lx_key.clone());
                            ok = true;
                        }
                    }
                }
                status_map.insert(
                    lx_key.clone(),
                    json!({
                        "status": ok,
                        "info": info,
                    }),
                );
            }
        }
        *self.registered_status.write() = status_map;
    }

    pub fn handle_set_config(
        &self,
        app: &AppHandle,
        storage: &AppStorage,
        payload: &Value,
    ) -> Result<Value, String> {
        let action = payload.get("action").and_then(|v| v.as_str()).unwrap_or("");
        let data = payload.get("data").cloned().unwrap_or(Value::Null);
        let source = payload.get("source").and_then(|v| v.as_str());

        let mut cfg = storage.get_hot_key_config();
        let target_group = match source {
            Some("local") => "local",
            _ => "global",
        };

        match action {
            "config" => {
                cfg = data;
                storage.save_hot_key_config(cfg.clone())?;
                self.sync_from_config(app, storage);
                let _ = app.emit("winMain_set_hot_key_config", &cfg);
            }
            "enable" => {
                let enable = data.as_bool().unwrap_or(false);
                if let Some(g) = cfg.get_mut("global").and_then(|v| v.as_object_mut()) {
                    g.insert("enable".to_string(), Value::Bool(enable));
                }
                storage.save_hot_key_config(cfg)?;
                self.sync_from_config(app, storage);
            }
            "register" => {
                if let (Some(key), Some(info)) = (
                    data.get("key").and_then(|v| v.as_str()),
                    data.get("info").cloned(),
                ) {
                    if let Some(g) = cfg.get_mut(target_group).and_then(|v| v.as_object_mut()) {
                        let keys = g
                            .entry("keys")
                            .or_insert_with(|| Value::Object(serde_json::Map::new()));
                        if let Some(map) = keys.as_object_mut() {
                            map.insert(key.to_string(), info);
                        }
                    }
                    storage.save_hot_key_config(cfg.clone())?;
                    self.sync_from_config(app, storage);
                    let _ = app.emit("winMain_set_hot_key_config", &cfg);
                }
            }
            "unregister" => {
                if let Some(key) = data.as_str() {
                    if let Some(g) = cfg.get_mut(target_group).and_then(|v| v.as_object_mut()) {
                        if let Some(map) = g.get_mut("keys").and_then(|v| v.as_object_mut()) {
                            map.remove(key);
                        }
                    }
                    storage.save_hot_key_config(cfg.clone())?;
                    self.sync_from_config(app, storage);
                    let _ = app.emit("winMain_set_hot_key_config", &cfg);
                }
            }
            _ => {}
        }

        Ok(self.status_value())
    }
}

fn parse_lx_shortcut(lx_key: &str) -> Option<Shortcut> {
    let parts: Vec<&str> = lx_key.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return None;
    }
    let mut mods = Modifiers::empty();
    let key_part = parts[parts.len() - 1].to_ascii_lowercase();
    for &m in &parts[..parts.len() - 1] {
        match m.to_ascii_lowercase().as_str() {
            "mod" | "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" | "option" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "meta" | "super" | "win" | "command" => mods |= Modifiers::SUPER,
            _ => {}
        }
    }

    let code = match key_part.as_str() {
        "arrowleft" | "left" => Code::ArrowLeft,
        "arrowright" | "right" => Code::ArrowRight,
        "arrowup" | "up" => Code::ArrowUp,
        "arrowdown" | "down" => Code::ArrowDown,
        "space" => Code::Space,
        "enter" | "return" => Code::Enter,
        "escape" | "esc" => Code::Escape,
        "tab" => Code::Tab,
        "backspace" => Code::Backspace,
        "delete" | "del" => Code::Delete,
        "home" => Code::Home,
        "end" => Code::End,
        "pageup" => Code::PageUp,
        "pagedown" => Code::PageDown,
        "-" | "minus" => Code::Minus,
        "=" | "equal" => Code::Equal,
        "[" => Code::BracketLeft,
        "]" => Code::BracketRight,
        "," => Code::Comma,
        "." => Code::Period,
        "/" => Code::Slash,
        ";" => Code::Semicolon,
        "'" => Code::Quote,
        "`" => Code::Backquote,
        "\\" => Code::Backslash,
        "0" => Code::Digit0,
        "1" => Code::Digit1,
        "2" => Code::Digit2,
        "3" => Code::Digit3,
        "4" => Code::Digit4,
        "5" => Code::Digit5,
        "6" => Code::Digit6,
        "7" => Code::Digit7,
        "8" => Code::Digit8,
        "9" => Code::Digit9,
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        "f7" => Code::F7,
        "f8" => Code::F8,
        "f9" => Code::F9,
        "f10" => Code::F10,
        "f11" => Code::F11,
        "f12" => Code::F12,
        "media_play_pause" => Code::MediaPlayPause,
        "media_stop" => Code::MediaStop,
        "media_track_next" | "medianexttrack" => Code::MediaTrackNext,
        "media_track_previous" | "mediaprevtrack" => Code::MediaTrackPrevious,
        _ => return None,
    };

    let opt_mods = if mods.is_empty() { None } else { Some(mods) };
    Some(Shortcut::new(opt_mods, code))
}

#[tauri::command]
pub async fn lx_ipc_invoke(
    channel: String,
    payload: Option<Value>,
    app: AppHandle,
    storage: State<'_, Arc<AppStorage>>,
    db: State<'_, Arc<SqliteDb>>,
    user_api: State<'_, Arc<UserApiManager>>,
    win_state: State<'_, Arc<WindowState>>,
    hotkeys: State<'_, Arc<HotkeyManager>>,
) -> Result<Value, String> {
    let payload = payload.unwrap_or(Value::Null);

    match channel.as_str() {
        // ===== Common =====
        "common_get_app_setting" => Ok(storage.get_setting()),
        "common_set_app_setting" => {
            storage.save_setting(payload.clone())?;
            if let Some(size_id) = payload.get("common.windowSizeId").and_then(|v| v.as_u64()) {
                if let Some(win) = app.get_webview_window("main") {
                    let (raw_w, raw_h) = size_for_id(size_id as usize);
                    let (w, h) = crate::windows::clamp_to_monitor_work_area(&win, raw_w, raw_h);
                    let _ = win.set_size(LogicalSize::new(w as f64, h as f64));
                }
            }
            let _ = app.emit("winMain_on_config_change", &payload);
            Ok(Value::Null)
        }
        "common_get_env_params" => Ok(build_env_params(&app)),
        "common_get_system_fonts" => Ok(json!(storage.get_system_fonts())),
        "common_get_system_font_families" => Ok(json!(storage.get_system_font_families())),

        // ===== List CRUD (all mutations emit back to renderer!) =====
        "player_list_get" => {
            let lists = db.get_all_user_lists()?;
            serde_json::to_value(lists).map_err(|e| e.to_string())
        }
        "player_list_add" => {
            let pos = payload
                .get("position")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let list_infos: Vec<UserListInfo> = serde_json::from_value(
                payload.get("listInfos").cloned().unwrap_or_else(|| json!([])),
            )
            .map_err(|e| e.to_string())?;
            db.add_user_lists(pos, &list_infos)?;
            let _ = app.emit("player_list_add", &payload);
            Ok(Value::Null)
        }
        "player_list_remove" => {
            let ids: Vec<String> = serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.remove_user_lists(&ids)?;
            let _ = app.emit("player_list_remove", &payload);
            Ok(Value::Null)
        }
        "player_list_update" => {
            let infos: Vec<UserListInfo> =
                serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.update_user_lists(&infos)?;
            let _ = app.emit("player_list_update", &payload);
            Ok(Value::Null)
        }
        "player_list_update_position" => {
            let pos = payload
                .get("position")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let ids: Vec<String> =
                serde_json::from_value(payload.get("ids").cloned().unwrap_or_else(|| json!([])))
                    .map_err(|e| e.to_string())?;
            db.update_user_list_position(pos, &ids)?;
            let _ = app.emit("player_list_update_position", &payload);
            Ok(Value::Null)
        }
        "player_list_data_overwire" => {
            db.overwrite_list_data(&payload)?;
            let _ = app.emit("player_list_data_overwire", &payload);
            Ok(Value::Null)
        }
        "player_list_music_get" => {
            let list_id = payload.as_str().unwrap_or_default();
            let list = db.get_music_list(list_id)?;
            Ok(Value::Array(list))
        }
        "player_list_music_add" => {
            let list_id = payload
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing list id".to_string())?;
            let tracks = payload
                .get("musicInfos")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let loc_type = payload
                .get("addMusicLocationType")
                .and_then(|v| v.as_str())
                .unwrap_or("top");
            db.add_music_to_list(list_id, tracks, loc_type)?;
            let _ = app.emit("player_list_music_add", &payload);
            Ok(Value::Null)
        }
        "player_list_music_move" => {
            let from_id = payload
                .get("fromId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing fromId".to_string())?;
            let to_id = payload
                .get("toId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing toId".to_string())?;
            let tracks = payload
                .get("musicInfos")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let loc_type = payload
                .get("addMusicLocationType")
                .and_then(|v| v.as_str())
                .unwrap_or("top");
            db.move_music_across_lists(from_id, to_id, tracks, loc_type)?;
            let _ = app.emit("player_list_music_move", &payload);
            Ok(Value::Null)
        }
        "player_list_music_remove" => {
            let list_id = payload
                .get("listId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing listId".to_string())?;
            let ids: Vec<String> =
                serde_json::from_value(payload.get("ids").cloned().unwrap_or_else(|| json!([])))
                    .map_err(|e| e.to_string())?;
            db.remove_music_from_list(list_id, &ids)?;
            let _ = app.emit("player_list_music_remove", &payload);
            Ok(Value::Null)
        }
        "player_list_music_update" => {
            let updates = payload.as_array().map(Vec::as_slice).unwrap_or(&[]);
            db.update_music_in_lists(updates)?;
            let _ = app.emit("player_list_music_update", &payload);
            Ok(Value::Null)
        }
        "player_list_music_update_position" => {
            let list_id = payload
                .get("listId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing listId".to_string())?;
            let pos = payload
                .get("position")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let ids: Vec<String> =
                serde_json::from_value(payload.get("ids").cloned().unwrap_or_else(|| json!([])))
                    .map_err(|e| e.to_string())?;
            db.update_music_position(list_id, pos, &ids)?;
            let _ = app.emit("player_list_music_update_position", &payload);
            Ok(Value::Null)
        }
        "player_list_music_overwrite" => {
            let list_id = payload
                .get("listId")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing listId".to_string())?;
            let tracks = payload
                .get("musicInfos")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            db.overwrite_music_list(list_id, tracks)?;
            let _ = app.emit("player_list_music_overwrite", &payload);
            Ok(Value::Null)
        }
        "player_list_music_clear" => {
            let ids: Vec<String> = serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.clear_music_lists(&ids)?;
            // Bugfix vs original Electron: emit `list_music_clear` instead of `list_data_overwire`.
            let _ = app.emit("player_list_music_clear", &payload);
            Ok(Value::Null)
        }
        "player_list_music_check_exist" => {
            let list_id = payload
                .get("listId")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let music_id = payload
                .get("musicInfoId")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            Ok(Value::Bool(db.check_music_exist_list(list_id, music_id)?))
        }
        "player_list_music_get_list_ids" => {
            let music_id = payload.as_str().unwrap_or_default();
            let ids = db.get_music_exist_list_ids(music_id)?;
            serde_json::to_value(ids).map_err(|e| e.to_string())
        }

        // ===== Library Entities (albums / artists / avatar cache / legacy migration) =====
        "library_album_get_all" => {
            let albums = db.get_all_library_albums()?;
            serde_json::to_value(albums).map_err(|e| e.to_string())
        }
        "library_album_save" => {
            let info: LibraryAlbumInfo =
                serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.save_library_album(&info)?;
            let _ = app.emit("library_album_save", &payload);
            Ok(Value::Null)
        }
        "library_album_remove" => {
            let id = extract_library_id(&payload)
                .ok_or_else(|| "missing library album id".to_string())?;
            db.remove_library_album(&id)?;
            let _ = app.emit("library_album_remove", &payload);
            Ok(Value::Null)
        }
        "library_album_overwrite" => {
            let raw = if payload.is_array() {
                payload.clone()
            } else {
                payload
                    .get("albums")
                    .or_else(|| payload.get("list"))
                    .cloned()
                    .unwrap_or_else(|| json!([]))
            };
            let list: Vec<LibraryAlbumInfo> =
                serde_json::from_value(raw).map_err(|e| e.to_string())?;
            db.overwrite_library_albums(&list)?;
            let _ = app.emit("library_album_overwrite", &payload);
            Ok(Value::Null)
        }
        "library_artist_get_all" => {
            let artists = db.get_all_library_artists()?;
            serde_json::to_value(artists).map_err(|e| e.to_string())
        }
        "library_artist_save" => {
            let info: LibraryArtistInfo =
                serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.save_library_artist(&info)?;
            let _ = app.emit("library_artist_save", &payload);
            Ok(Value::Null)
        }
        "library_artist_remove" => {
            let id = extract_library_id(&payload)
                .ok_or_else(|| "missing library artist id".to_string())?;
            db.remove_library_artist(&id)?;
            let _ = app.emit("library_artist_remove", &payload);
            Ok(Value::Null)
        }
        "library_artist_overwrite" => {
            let raw = if payload.is_array() {
                payload.clone()
            } else {
                payload
                    .get("artists")
                    .or_else(|| payload.get("list"))
                    .cloned()
                    .unwrap_or_else(|| json!([]))
            };
            let list: Vec<LibraryArtistInfo> =
                serde_json::from_value(raw).map_err(|e| e.to_string())?;
            db.overwrite_library_artists(&list)?;
            let _ = app.emit("library_artist_overwrite", &payload);
            Ok(Value::Null)
        }
        "library_avatar_cache_get_all" => {
            let entries = db.get_all_artist_avatar_cache()?;
            serde_json::to_value(entries).map_err(|e| e.to_string())
        }
        "library_avatar_cache_set" => {
            let raw = if payload.is_array() {
                payload.clone()
            } else {
                payload
                    .get("entries")
                    .or_else(|| payload.get("list"))
                    .cloned()
                    .unwrap_or_else(|| json!([]))
            };
            let entries: Vec<ArtistAvatarCacheEntry> =
                serde_json::from_value(raw).map_err(|e| e.to_string())?;
            db.upsert_artist_avatar_cache(&entries)?;
            let _ = app.emit("library_avatar_cache_set", &payload);
            Ok(Value::Null)
        }
        "library_migrate_legacy" => {
            let force = payload
                .as_bool()
                .or_else(|| payload.get("force").and_then(|v| v.as_bool()))
                .unwrap_or(false);
            let report = db.migrate_legacy_library(force)?;
            serde_json::to_value(report).map_err(|e| e.to_string())
        }

        // ===== Dislike =====
        "dislike_get_dislike_music_infos" => {
            let dto = db.get_dislike_music_infos()?;
            serde_json::to_value(dto).map_err(|e| e.to_string())
        }
        "dislike_add_dislike_music_infos" => {
            let infos: Vec<DislikeMusicInfo> =
                serde_json::from_value(payload.clone()).map_err(|e| e.to_string())?;
            db.add_dislike_music_infos(&infos)?;
            let _ = app.emit("dislike_add_dislike_music_infos", &payload);
            Ok(Value::Null)
        }
        "dislike_overwrite_dislike_music_infos" => {
            let rules = payload.as_str().unwrap_or_default();
            db.overwrite_dislike_music_infos(rules)?;
            let _ = app.emit("dislike_overwrite_dislike_music_infos", &payload);
            Ok(Value::Null)
        }
        "dislike_clear_dislike_music_infos" | "winMain_clear_dislike_music_infos" => {
            db.clear_dislike_music_infos()?;
            let _ = app.emit("dislike_clear_dislike_music_infos", Value::Null);
            Ok(Value::Null)
        }

        // ===== App Data & Theme =====
        "winMain_get_data" => Ok(storage.get_data(payload.as_str())),
        "winMain_get_themes" => Ok(storage.get_themes()),
        "winMain_save_theme" => {
            storage.save_theme(payload)?;
            Ok(Value::Null)
        }
        "winMain_remove_theme" => {
            let id = payload.as_str().unwrap_or_default();
            storage.remove_theme(id)?;
            Ok(Value::Null)
        }
        "winMain_get_hot_key" => Ok(storage.get_hot_key_config()),

        // ===== Sound Effect Presets =====
        "winMain_get_sound_effect_eq_preset" => Ok(storage.get_sound_effect_key("eqPresets")),
        "winMain_get_sound_effect_convolution_preset" => {
            Ok(storage.get_sound_effect_key("convolutionPresets"))
        }
        "winMain_get_sound_effect_pitch_shifter_preset" => {
            Ok(storage.get_sound_effect_key("pitchShifterPresets"))
        }
        "winMain_save_sound_effect_eq_preset" => {
            storage.save_sound_effect_key("eqPresets", payload)?;
            Ok(Value::Null)
        }
        "winMain_save_sound_effect_convolution_preset" => {
            storage.save_sound_effect_key("convolutionPresets", payload)?;
            Ok(Value::Null)
        }
        "winMain_save_sound_effect_pitch_shifter_preset" => {
            storage.save_sound_effect_key("pitchShifterPresets", payload)?;
            Ok(Value::Null)
        }

        // ===== User API =====
        "winMain_get_user_api_list" => {
            let list = storage.get_user_api_info_list();
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "winMain_set_user_api" => {
            let id = payload.as_str().unwrap_or_default();
            user_api.set_user_api(id).await?;
            Ok(Value::Null)
        }
        "winMain_import_user_api" => {
            let file_text = payload.as_str().unwrap_or_default();
            user_api.import_user_api(file_text)
        }
        "winMain_remove_user_api" => {
            let ids: Vec<String> = serde_json::from_value(payload).map_err(|e| e.to_string())?;
            let list = user_api.remove_user_api(&ids)?;
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "winMain_user_api_set_allow_update_alert" => {
            let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            let enable = payload
                .get("enable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            user_api.set_allow_show_update_alert(id, enable)?;
            Ok(Value::Null)
        }
        "winMain_request_user_api" => {
            let request_key = payload
                .get("requestKey")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let data = payload.get("data").cloned().unwrap_or(Value::Null);
            let res = user_api.request_user_api(request_key, data).await;
            #[cfg(debug_assertions)]
            match &res {
                Ok(v) => eprintln!("[user_api_res] ok: {}", v.to_string().chars().take(160).collect::<String>()),
                Err(e) => eprintln!("[user_api_res] err: {}", e),
            }
            res
        }

        // ===== Music URL & Lyrics & Other Source Cache =====
        "winMain_get_music_url" => {
            let id = payload.as_str().unwrap_or_default();
            Ok(Value::String(db.get_music_url(id)?))
        }
        "winMain_save_music_url" => {
            let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            let url = payload
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            db.save_music_url(id, url)?;
            Ok(Value::Null)
        }
        "winMain_clear_music_url" => {
            db.clear_music_url()?;
            Ok(Value::Null)
        }
        "winMain_get_music_url_count" => Ok(json!(db.get_music_url_count()?)),

        // Note: `get_palyer_lyric` preserves legacy typo from src/common/ipcNames.ts
        "winMain_get_palyer_lyric" => {
            let id = payload.as_str().unwrap_or_default();
            let res = db.get_player_lyric(id)?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "winMain_get_lyric_raw" => {
            let id = payload.as_str().unwrap_or_default();
            let res = db.get_lyric_by_source(id, "raw")?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "winMain_get_lyric_edited" => {
            let id = payload.as_str().unwrap_or_default();
            let res = db.get_lyric_by_source(id, "edited")?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "winMain_save_lyric_raw" => handle_save_lyric(&db, "raw", &payload),
        "winMain_save_lyric_edited" => handle_save_lyric(&db, "edited", &payload),
        "winMain_remove_lyric_edited" => {
            let id = payload.as_str().unwrap_or_default();
            db.remove_lyric_edited(id)?;
            Ok(Value::Null)
        }
        "winMain_clear_lyric_raw" => {
            db.clear_lyric_by_source("raw")?;
            Ok(Value::Null)
        }
        "winMain_clear_lyric_edited" => {
            db.clear_lyric_by_source("edited")?;
            Ok(Value::Null)
        }
        "winMain_get_lyric_raw_count" => Ok(json!(db.get_lyric_count_by_source("raw")?)),
        "winMain_get_lyric_edited_count" => Ok(json!(db.get_lyric_count_by_source("edited")?)),

        "winMain_get_other_source" => {
            let id = payload.as_str().unwrap_or_default();
            Ok(Value::Array(db.get_other_source(id)?))
        }
        "winMain_save_other_source" => {
            let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default();
            let list = payload
                .get("list")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            db.save_other_source(id, list)?;
            Ok(Value::Null)
        }
        "winMain_clear_other_source" => {
            db.clear_other_source()?;
            Ok(Value::Null)
        }
        "winMain_get_other_source_count" => Ok(json!(db.get_other_source_count()?)),

        // ===== Lyric Native Decoders (TX QRC / KW LRCX) =====
        "winMain_handle_tx_decode_lyric" => {
            let lrc = payload.get("lrc").and_then(|v| v.as_str()).unwrap_or("");
            let tlrc = payload.get("tlrc").and_then(|v| v.as_str()).unwrap_or("");
            let rlrc = payload.get("rlrc").and_then(|v| v.as_str()).unwrap_or("");
            let decoded = decode_qrc_internal(lrc, tlrc, rlrc)?;
            serde_json::to_value(decoded).map_err(|e| e.to_string())
        }
        "winMain_handle_kw_decode_lyric" => {
            let lrc_b64 = payload
                .get("lrcBase64")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let is_lyricx = payload
                .get("isGetLyricx")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let out = decode_kw_lyric_internal(lrc_b64, is_lyricx)?;
            Ok(Value::String(out))
        }

        // ===== Download list =====
        "winMain_download_list_get" => Ok(Value::Array(db.get_download_list()?)),
        "winMain_download_list_add" => {
            let list = payload
                .get("list")
                .and_then(|v| v.as_array())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let loc_type = payload
                .get("addMusicLocationType")
                .and_then(|v| v.as_str())
                .unwrap_or("top");
            db.add_download_list(list, loc_type)?;
            Ok(Value::Null)
        }
        "winMain_download_list_update" => {
            let list = payload.as_array().map(Vec::as_slice).unwrap_or(&[]);
            db.update_download_list(list)?;
            Ok(Value::Null)
        }
        "winMain_download_list_remove" => {
            let ids: Vec<String> = serde_json::from_value(payload).map_err(|e| e.to_string())?;
            db.remove_download_list(&ids)?;
            Ok(Value::Null)
        }
        "winMain_download_list_clear" => {
            db.clear_download_list()?;
            Ok(Value::Null)
        }

        // ===== Native Dialogs =====
        "winMain_show_select_dialog" => handle_select_dialog(&app, &payload).await,
        "winMain_show_save_dialog" => handle_save_dialog(&app, &payload).await,

        // ===== Window Queries & Cache =====
        "winMain_fullscreen" => {
            let want = payload.as_bool().unwrap_or(false);
            if let Some(win) = app.get_webview_window("main") {
                if win.set_fullscreen(want).is_ok() {
                    win_state.last_fullscreen.store(want, Ordering::Relaxed);
                    Ok(Value::Bool(want))
                } else {
                    Ok(Value::Bool(win.is_fullscreen().unwrap_or(false)))
                }
            } else {
                Ok(Value::Bool(false))
            }
        }
        "winMain_is_maximized" => {
            let max = app
                .get_webview_window("main")
                .map(|w| !w.is_fullscreen().unwrap_or(false) && w.is_maximized().unwrap_or(false))
                .unwrap_or(false);
            Ok(Value::Bool(max))
        }
        "winMain_is_fullscreen" => {
            let full = app
                .get_webview_window("main")
                .and_then(|w| w.is_fullscreen().ok())
                .unwrap_or(false);
            Ok(Value::Bool(full))
        }
        "winMain_get_cache_size" => Ok(json!(db.estimate_cache_bytes()?)),
        "winMain_clear_cache" => {
            db.clear_runtime_cache()?;
            crate::storage::trim_backend_memory_sync();
            Ok(Value::Null)
        }

        // ===== HotKeys =====
        "hotKey_status" => Ok(hotkeys.status_value()),
        "hotKey_enable" => {
            let enable = payload.as_bool().unwrap_or(false);
            hotkeys.handle_set_config(
                &app,
                &storage,
                &json!({ "action": "enable", "data": enable }),
            )?;
            Ok(Value::Null)
        }
        "hotKey_set_config" => hotkeys.handle_set_config(&app, &storage, &payload),

        // ===== Phase 3 stubs (Sync / OpenAPI / Updater) =====
        "winMain_sync_action" => Ok(json!({ "status": false, "message": "Sync server not enabled in Phase 1" })),
        "winMain_sync_get_server_devices" => Ok(json!([])),
        "winMain_sync_remove_server_device" => Ok(Value::Null),
        "winMain_open_api_action" => Ok(json!({ "status": false, "message": "OpenAPI not enabled in Phase 1" })),

        _ => Ok(Value::Null),
    }
}

#[tauri::command]
pub async fn lx_ipc_send(
    channel: String,
    payload: Option<Value>,
    app: AppHandle,
    storage: State<'_, Arc<AppStorage>>,
    user_api: State<'_, Arc<UserApiManager>>,
    win_state: State<'_, Arc<WindowState>>,
    hotkeys: State<'_, Arc<HotkeyManager>>,
) -> Result<(), String> {
    let payload = payload.unwrap_or(Value::Null);
    match channel.as_str() {
        "common_clear_env_params_deeplink" => {}
        "winMain_save_data" => {
            if let Some(key) = payload.get("path").and_then(|v| v.as_str()) {
                let data = payload.get("data").cloned().unwrap_or(Value::Null);
                storage.save_data(key, data)?;
            }
        }
        "winMain_request_user_api_cancel" => {
            if let Some(req_key) = payload.as_str() {
                user_api.cancel_request(req_key.to_string());
            }
        }
        "winMain_inited" => {
            let already = win_state.inited_sent.swap(true, Ordering::Relaxed);
            if !already {
                hotkeys.sync_from_config(&app, &storage);
                let api_source = storage.get_setting_str("common.apiSource");
                if api_source.starts_with("user_api_") {
                    let cur_status = user_api.get_status();
                    if cur_status.status {
                        user_api.emit_status(&cur_status);
                    } else {
                        let ua = Arc::clone(&user_api);
                        tauri::async_runtime::spawn(async move {
                            let _ = ua.set_user_api(&api_source).await;
                        });
                    }
                }
            } else {
                user_api.emit_status(&user_api.get_status());
            }
            if let Some(win) = app.get_webview_window("main") {
                if !storage.get_setting_bool("tray.enable", false) {
                    let _ = win.show();
                }
            }
        }
        "winMain_min" => {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.minimize();
            }
        }
        "winMain_max" => {
            if let Some(win) = app.get_webview_window("main") {
                if !win.is_fullscreen().unwrap_or(false) {
                    if win.is_maximized().unwrap_or(false) {
                        let _ = win.unmaximize();
                    } else {
                        let _ = win.maximize();
                    }
                }
            }
        }
        "winMain_min_toggle" => {
            if let Some(win) = app.get_webview_window("main") {
                if win.is_minimized().unwrap_or(false) {
                    let _ = crate::windows::ensure_main_window(&app);
                } else {
                    let _ = win.minimize();
                }
            } else {
                let _ = crate::windows::ensure_main_window(&app);
            }
        }
        "winMain_hide_toggle" => {
            if let Some(win) = app.get_webview_window("main") {
                if win.is_visible().unwrap_or(true) {
                    win_state.window_hidden.store(true, Ordering::Relaxed);
                    win_state.frontend_visible.store(false, Ordering::Relaxed);
                    let _ = win.emit(
                        "winMain_window_visibility_change",
                        json!({ "visible": false, "minimized": false }),
                    );
                    let _ = win.hide();
                    if let Some(lc) = app.try_state::<Arc<crate::windows::TrayLifecycleManager>>() {
                        lc.schedule_destroy(app.clone(), 5000);
                    }
                } else {
                    let _ = crate::windows::ensure_main_window(&app);
                }
            } else {
                let _ = crate::windows::ensure_main_window(&app);
            }
        }
        "winMain_focus" => {
            let _ = crate::windows::ensure_main_window(&app);
        }
        "winMain_close" => {
            if storage.get_setting_bool("tray.enable", false) {
                win_state.window_hidden.store(true, Ordering::Relaxed);
                win_state.frontend_visible.store(false, Ordering::Relaxed);
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit(
                        "winMain_window_visibility_change",
                        json!({ "visible": false, "minimized": false }),
                    );
                    let _ = win.hide();
                }
                if let Some(lc) = app.try_state::<Arc<crate::windows::TrayLifecycleManager>>() {
                    lc.schedule_destroy(app.clone(), 5000);
                }
            } else {
                app.exit(0);
            }
        }
        "winMain_start_dragging" => {
            if let Some(win) = app.get_webview_window("main") {
                if win.is_fullscreen().unwrap_or(false) {
                    return Ok(());
                }
                #[cfg(target_os = "windows")]
                {
                    let win_clone = win.clone();
                    let _ = win.run_on_main_thread(move || unsafe {
                        use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT};
                        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                            GetAsyncKeyState, ReleaseCapture, VK_LBUTTON, VK_RBUTTON,
                        };
                        use windows_sys::Win32::UI::WindowsAndMessaging::{
                            GetCursorPos, GetSystemMetrics, PostMessageW, HTCAPTION, SM_SWAPBUTTON,
                            WM_NCLBUTTONDOWN,
                        };

                        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
                            VK_RBUTTON
                        } else {
                            VK_LBUTTON
                        };
                        if (GetAsyncKeyState(vk as i32) as u16 & 0x8000) == 0 {
                            return;
                        }
                        let Ok(raw_hwnd) = win_clone.hwnd() else {
                            return;
                        };
                        let hwnd = raw_hwnd.0 as HWND;
                        let _ = ReleaseCapture();
                        let mut pt = POINT { x: 0, y: 0 };
                        let _ = GetCursorPos(&mut pt);
                        let packed = (((pt.y as i16 as u16 as u32) << 16)
                            | (pt.x as i16 as u16 as u32)) as isize;
                        let _ = PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, packed as LPARAM);
                    });
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = win.start_dragging();
                }
            }
        }
        "winMain_quit" | "winMain_quit_update" => {
            app.exit(0);
        }
        "winMain_set_window_size" => {
            if let Some(win) = app.get_webview_window("main") {
                let cur_size = win.inner_size().ok();
                let scale = win.scale_factor().unwrap_or(1.0);
                let w = payload
                    .get("width")
                    .and_then(|v| v.as_f64())
                    .unwrap_or_else(|| cur_size.map(|s| s.width as f64 / scale).unwrap_or(1114.0));
                let h = payload
                    .get("height")
                    .and_then(|v| v.as_f64())
                    .unwrap_or_else(|| cur_size.map(|s| s.height as f64 / scale).unwrap_or(718.0));
                let _ = win.set_size(LogicalSize::new(w.max(828.0), h.max(540.0)));
            }
        }
        "winMain_open_dir_in_explorer" => {
            if let Some(p) = payload.as_str() {
                let _ = show_item_in_folder(p.to_string());
            }
        }
        "winMain_open_dev_tools" => {
            if let Some(win) = app.get_webview_window("main") {
                open_devtools_if_enabled(&win);
            }
        }
        "winMain_player_status" => {
            let status_opt = payload.get("status").and_then(|v| v.as_str());
            let collect_opt = payload.get("collect").and_then(|v| v.as_bool());
            let name_opt = payload.get("name").and_then(|v| v.as_str());
            if let Some(status) = status_opt {
                win_state
                    .is_playing
                    .store(status == "playing", Ordering::Relaxed);
            }
            if name_opt.is_some() || status_opt == Some("stoped") {
                let name = name_opt.unwrap_or("");
                let singer = payload.get("singer").and_then(|v| v.as_str()).unwrap_or("");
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
            let active_opt = if status_opt == Some("stoped") {
                Some(false)
            } else if let Some(name) = name_opt {
                Some(!name.is_empty())
            } else {
                None
            };
            let playing_opt = status_opt.map(|s| s == "playing");
            app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
                .update_state(&app, active_opt, playing_opt, collect_opt);
        }
        _ => {}
    }
    Ok(())
}

#[tauri::command]
pub fn show_item_in_folder(path: String) -> Result<(), String> {
    if path.is_empty() {
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let clean = path.replace('/', "\\");
        let p = Path::new(&clean);
        let mut cmd = std::process::Command::new("explorer.exe");
        if p.is_file() {
            cmd.raw_arg(format!("/select,\"{clean}\""));
        } else if p.is_dir() {
            cmd.arg(&clean);
        } else if let Some(parent) = p.parent().filter(|d| d.exists()) {
            cmd.arg(parent);
        } else {
            return Err(format!("path does not exist: {path}"));
        }
        cmd.spawn().map_err(|e| format!("failed to open explorer: {e}"))?;
    }
    Ok(())
}

#[allow(unused_variables)]
fn open_devtools_if_enabled(win: &WebviewWindow) {
    #[cfg(debug_assertions)]
    {
        if win.is_devtools_open() {
            win.close_devtools();
        } else {
            win.open_devtools();
        }
    }
}

fn extract_library_id(payload: &Value) -> Option<String> {
    payload
        .as_str()
        .map(str::to_string)
        .or_else(|| payload.get("id").and_then(|v| v.as_str()).map(str::to_string))
}

fn handle_save_lyric(db: &SqliteDb, source: &str, payload: &Value) -> Result<Value, String> {
    let id = payload
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "missing music id".to_string())?;
    let provider = payload.get("provider").and_then(|v| v.as_str());
    let lyrics: LyricInfo = serde_json::from_value(
        payload
            .get("lyrics")
            .cloned()
            .unwrap_or_else(|| json!({ "lyric": "" })),
    )
    .map_err(|e| e.to_string())?;
    db.save_lyric(id, source, provider, &lyrics)?;
    Ok(Value::Null)
}

fn build_env_params(app: &AppHandle) -> Value {
    let work_area = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| {
            let size = m.size();
            let scale = m.scale_factor();
            json!({
                "width": ((size.width as f64) / scale).round() as u32,
                "height": ((size.height as f64) / scale).round() as u32,
            })
        })
        .unwrap_or_else(|| json!({ "width": 1920, "height": 1080 }));

    json!({
        "cmdParams": {},
        "deeplink": null,
        "workAreaSize": work_area,
    })
}

async fn handle_select_dialog(app: &AppHandle, payload: &Value) -> Result<Value, String> {
    let mut builder = app.dialog().file();
    if let Some(title) = payload.get("title").and_then(|v| v.as_str()) {
        builder = builder.set_title(title);
    }
    if let Some(default_path) = payload.get("defaultPath").and_then(|v| v.as_str()) {
        if !default_path.is_empty() {
            let p = Path::new(default_path);
            if p.is_dir() {
                builder = builder.set_directory(p);
            } else if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
                builder = builder.set_directory(parent);
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    builder = builder.set_file_name(name);
                }
            }
        }
    }
    if let Some(filters) = payload.get("filters").and_then(|v| v.as_array()) {
        for f in filters {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("Files");
            if let Some(exts) = f.get("extensions").and_then(|v| v.as_array()) {
                let ext_strs: Vec<&str> = exts.iter().filter_map(|e| e.as_str()).collect();
                if !ext_strs.is_empty() {
                    builder = builder.add_filter(name, &ext_strs);
                }
            }
        }
    }

    let props: Vec<&str> = payload
        .get("properties")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(|p| p.as_str()).collect())
        .unwrap_or_default();
    let is_dir = props.contains(&"openDirectory");
    let is_multi = props.contains(&"multiSelections");

    let (tx, rx) = oneshot::channel::<Vec<String>>();
    if is_dir {
        builder.pick_folder(move |fp| {
            let paths = fp
                .and_then(|f| f.into_path().ok())
                .map(|p| vec![p.to_string_lossy().into_owned()])
                .unwrap_or_default();
            let _ = tx.send(paths);
        });
    } else if is_multi {
        builder.pick_files(move |fps| {
            let paths = fps
                .map(|list| {
                    list.into_iter()
                        .filter_map(|f| f.into_path().ok())
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            let _ = tx.send(paths);
        });
    } else {
        builder.pick_file(move |fp| {
            let paths = fp
                .and_then(|f| f.into_path().ok())
                .map(|p| vec![p.to_string_lossy().into_owned()])
                .unwrap_or_default();
            let _ = tx.send(paths);
        });
    }

    let file_paths = rx.await.unwrap_or_default();
    Ok(json!({
        "canceled": file_paths.is_empty(),
        "filePaths": file_paths,
    }))
}

async fn handle_save_dialog(app: &AppHandle, payload: &Value) -> Result<Value, String> {
    let mut builder = app.dialog().file();
    if let Some(title) = payload.get("title").and_then(|v| v.as_str()) {
        builder = builder.set_title(title);
    }
    if let Some(default_path) = payload.get("defaultPath").and_then(|v| v.as_str()) {
        if !default_path.is_empty() {
            let p = Path::new(default_path);
            if p.is_dir() {
                builder = builder.set_directory(p);
            } else {
                if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
                    builder = builder.set_directory(parent);
                }
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    builder = builder.set_file_name(name);
                }
            }
        }
    }
    if let Some(filters) = payload.get("filters").and_then(|v| v.as_array()) {
        for f in filters {
            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("Files");
            if let Some(exts) = f.get("extensions").and_then(|v| v.as_array()) {
                let ext_strs: Vec<&str> = exts.iter().filter_map(|e| e.as_str()).collect();
                if !ext_strs.is_empty() {
                    builder = builder.add_filter(name, &ext_strs);
                }
            }
        }
    }

    let (tx, rx) = oneshot::channel::<Option<String>>();
    builder.save_file(move |fp| {
        let out = fp
            .and_then(|f| f.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(out);
    });

    let file_path = rx.await.ok().flatten();
    Ok(json!({
        "canceled": file_path.is_none(),
        "filePath": file_path,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_size_lookup_uses_safe_fallback() {
        assert_eq!(size_for_id(0), (828, 540));
        assert_eq!(
            size_for_id(WINDOW_SIZES.len() - 1),
            *WINDOW_SIZES.last().unwrap()
        );
        assert_eq!(size_for_id(999), (1440, 900));
        assert_eq!(size_for_id(usize::MAX), (1440, 900));
    }

    #[test]
    fn parse_lx_shortcut_parses_modifiers_and_rejects_invalid() {
        let canonical = parse_lx_shortcut("Control+Shift+A");
        let reordered = parse_lx_shortcut("shift+ctrl+a");
        assert_eq!(canonical, reordered);
        assert_eq!(
            canonical,
            Some(Shortcut::new(
                Some(Modifiers::CONTROL | Modifiers::SHIFT),
                Code::KeyA
            ))
        );
        assert!(parse_lx_shortcut("alt+f4").is_some());
        assert!(parse_lx_shortcut("Mod+1").is_some());
        assert_eq!(
            parse_lx_shortcut("media_play_pause"),
            Some(Shortcut::new(None, Code::MediaPlayPause))
        );
        assert!(parse_lx_shortcut("").is_none());
        assert!(parse_lx_shortcut("+").is_none());
        assert!(parse_lx_shortcut("ctrl+").is_none());
        assert!(parse_lx_shortcut("ctrl+not_a_key").is_none());
    }

    #[test]
    fn window_state_live_stream_gating_and_tooltip() {
        let state = WindowState::new();
        assert!(state.can_emit_live_stream());

        state.window_hidden.store(true, Ordering::Relaxed);
        assert!(!state.can_emit_live_stream());
        state.window_hidden.store(false, Ordering::Relaxed);
        assert!(state.can_emit_live_stream());

        state.last_minimized.store(true, Ordering::Relaxed);
        assert!(!state.can_emit_live_stream());
        state.last_minimized.store(false, Ordering::Relaxed);
        assert!(state.can_emit_live_stream());

        state.frontend_visible.store(false, Ordering::Relaxed);
        assert!(!state.can_emit_live_stream());
        state.frontend_visible.store(true, Ordering::Relaxed);
        state.touch_renderer_heartbeat();
        assert!(state.can_emit_live_stream());

        // No tray icon attached yet: must dedupe and return without panicking.
        state.set_tray_tooltip("Song - Singer".to_string());
        state.set_tray_tooltip("Song - Singer".to_string());

        let hotkeys = HotkeyManager::new();
        assert_eq!(hotkeys.status_value(), json!({}));
    }

    #[test]
    fn extract_library_id_and_show_item_in_folder_edges() {
        assert_eq!(extract_library_id(&json!("abc")), Some("abc".to_string()));
        assert_eq!(
            extract_library_id(&json!({ "id": "x" })),
            Some("x".to_string())
        );
        assert_eq!(extract_library_id(&json!({ "id": 5 })), None);
        assert_eq!(extract_library_id(&Value::Null), None);

        assert!(show_item_in_folder(String::new()).is_ok());
        #[cfg(target_os = "windows")]
        {
            let missing = "C:\\LX_MUSIC_NONEXISTENT_PATH_9f8e7d\\missing.mp3";
            assert!(show_item_in_folder(missing.to_string()).is_err());
        }
    }
}
