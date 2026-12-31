mod audio;
mod audio_proxy;
mod download;
mod http_bridge;
mod ipc_router;
mod local_meta;
mod local_watcher;
mod lyric_decode;
mod platform;
mod queue;
mod storage;
mod user_api;
mod windows;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde_json::{json, Value};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

use audio::{
    audio_clear_next, audio_get_snapshot, audio_list_devices, audio_load, audio_pause, audio_play,
    audio_preload_next, audio_seek, audio_set_automix, audio_set_convolution, audio_set_device, audio_set_eq,
    audio_set_exclusive_mode, audio_set_gapless, audio_set_max_channels, audio_set_mute,
    audio_set_panner, audio_set_pitch_shifter, audio_set_playback_rate, audio_set_preserves_pitch,
    audio_set_replay_gain, audio_set_spectrum_mode, audio_set_volume, audio_stop,
};
use audio::engine::{AudioEngine, PlaybackStatus};
use audio_proxy::{audio_prefetch_source, audio_register_source, AudioProxy};
use download::{
    download_pause, download_remove, download_start, download_update_url, download_write_meta,
    local_read_lyric, local_read_meta, local_read_pic, local_scan_dir,
};
use http_bridge::{deflate_raw, http_cancel, http_request, http_request_bin, HttpBridge};
use ipc_router::{lx_ipc_invoke, lx_ipc_send, show_item_in_folder, HotkeyManager, WindowState};
use local_watcher::{
    local_watch_add_dir, local_watch_list_dirs, local_watch_reconcile_all, local_watch_remove_dir,
    local_watch_rescan_dir,
};
use lyric_decode::decode_krc;
use platform::smtc::SmtcController;
use queue::{player_get_full_state, player_sync_queue, BackgroundQueueController};
use storage::db::{LegacyLxDetectResult, LegacyLxImportReport, SqliteDb};
use storage::{
    fs_check_and_create_dir, fs_check_path, fs_copy_file, fs_create_dir, fs_get_file_stats,
    fs_gunzip, fs_gzip, fs_move_file, fs_read_file, fs_read_lx_config, fs_remove_file,
    fs_save_lx_config, fs_write_file, get_init_state, trim_backend_memory, AppStorage,
};
use user_api::UserApiManager;
use windows::{
    apply_initial_window_geometry, apply_win11_dwm_style, ensure_main_window, TrayLifecycleManager,
};

pub fn run() {
    let storage = Arc::new(AppStorage::init().expect("failed to initialize LX storage"));
    let db = Arc::new(SqliteDb::open(&storage.db_path()).expect("failed to initialize SQLite db"));
    let local_watcher = Arc::new(local_watcher::LocalLibraryWatcher::new(Arc::clone(&db)));
    let http_bridge = Arc::new(HttpBridge::new());
    let audio_proxy = Arc::new(AudioProxy::new(storage.data_dir().join("audio_cache")));
    let user_api = Arc::new(UserApiManager::new(
        Arc::clone(&storage),
        Arc::clone(&http_bridge),
    ));
    let win_state = Arc::new(WindowState::new());
    let hotkeys = Arc::new(HotkeyManager::new());

    let (audio_evt_tx, audio_evt_rx) = tokio::sync::mpsc::unbounded_channel();
    let (smtc_evt_tx, smtc_evt_rx) = tokio::sync::mpsc::unbounded_channel();
    let audio_engine = AudioEngine::new_with_db(Arc::clone(&audio_proxy), Some(Arc::clone(&db)), audio_evt_tx);
    if storage.get_setting_bool("player.wasapiExclusive", false) {
        if let Err(err) = audio_engine.set_exclusive_mode(true) {
            eprintln!("[lx-audio] failed to preset WASAPI exclusive mode on startup: {err}");
        }
    }
    let smtc = Arc::new(SmtcController::new(smtc_evt_tx));
    let queue_ctrl =
        BackgroundQueueController::new(Arc::clone(&audio_engine), Arc::clone(&smtc));
    let tray_lifecycle = Arc::new(TrayLifecycleManager::new());
    let taskbar_controller = Arc::new(platform::taskbar::TaskbarController::new());

    let storage_setup = Arc::clone(&storage);
    let taskbar_setup = Arc::clone(&taskbar_controller);
    let user_api_setup = Arc::clone(&user_api);
    let win_state_setup = Arc::clone(&win_state);
    let queue_setup = Arc::clone(&queue_ctrl);
    let mut audio_evt_rx_setup = Some(audio_evt_rx);
    let mut smtc_evt_rx_setup = Some(smtc_evt_rx);

    let storage_events = Arc::clone(&storage);
    let win_state_events = Arc::clone(&win_state);
    let tray_lifecycle_events = Arc::clone(&tray_lifecycle);

    let mut builder = tauri::Builder::default();
    if !cfg!(debug_assertions) && std::env::var_os("LX_ALLOW_MULTI_INSTANCE").is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let _ = ensure_main_window(app);
        }));
    }

    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(storage)
        .manage(db)
        .manage(Arc::clone(&local_watcher))
        .manage(http_bridge)
        .manage(Arc::clone(&audio_proxy))
        .manage(user_api)
        .manage(win_state)
        .manage(hotkeys)
        .manage(audio_engine)
        .manage(smtc)
        .manage(queue_ctrl)
        .manage(tray_lifecycle)
        .manage(Arc::clone(&taskbar_controller))
        .manage(Arc::new(download::DownloadManager::new()))
        .register_asynchronous_uri_scheme_protocol("lxaudio", move |_ctx, req, responder| {
            let proxy = Arc::clone(&audio_proxy);
            tauri::async_runtime::spawn(async move {
                let resp = proxy.handle_protocol_request(req).await;
                responder.respond(resp);
            });
        })
        .invoke_handler(tauri::generate_handler![
            lx_ipc_invoke,
            lx_ipc_send,
            show_item_in_folder,
            get_init_state,
            trim_backend_memory,
            audio_register_source,
            audio_prefetch_source,
            audio_load,
            audio_preload_next,
            audio::audio_update_next_vocal_spans,
            audio_clear_next,
            audio_set_gapless,
            audio_set_automix,
            audio_set_replay_gain,
            audio_play,
            audio_pause,
            audio_stop,
            audio_seek,
            audio_set_volume,
            audio_set_mute,
            audio_set_playback_rate,
            audio_set_preserves_pitch,
            audio_set_pitch_shifter,
            audio_set_eq,
            audio_set_panner,
            audio_set_convolution,
            audio_list_devices,
            audio_set_device,
            audio_set_exclusive_mode,
            audio_set_max_channels,
            audio_set_spectrum_mode,
            audio_get_snapshot,
            player_sync_queue,
            player_get_full_state,
            http_request,
            http_request_bin,
            http_cancel,
            deflate_raw,
            decode_krc,
            fs_check_path,
            fs_check_and_create_dir,
            fs_get_file_stats,
            fs_create_dir,
            fs_remove_file,
            fs_read_file,
            fs_write_file,
            fs_copy_file,
            fs_move_file,
            fs_gzip,
            fs_gunzip,
            fs_save_lx_config,
            fs_read_lx_config,
            window_set_dwm_dark,
            window_set_memory_target_low,
            window_renderer_heartbeat,
            window_set_frontend_visibility,
            lyric_offset_get,
            lyric_offset_set,
            detect_legacy_lx_data,
            import_legacy_lx_data,
            download_start,
            download_pause,
            download_remove,
            download_update_url,
            download_write_meta,
            local_read_meta,
            local_scan_dir,
            local_read_pic,
            local_read_lyric,
            local_watch_list_dirs,
            local_watch_reconcile_all,
            local_watch_add_dir,
            local_watch_remove_dir,
            local_watch_rescan_dir,
        ])
        .setup(move |app| {
            local_watcher.start(app.handle().clone());
            user_api_setup.attach_app(app.handle().clone());
            queue_setup.attach_app(app.handle().clone());
            if let (Some(a_rx), Some(s_rx)) = (audio_evt_rx_setup.take(), smtc_evt_rx_setup.take())
            {
                tauri::async_runtime::spawn(Arc::clone(&queue_setup).run_event_loops(a_rx, s_rx));
            }

            if let Some(existing) = app.get_webview_window("main") {
                apply_initial_window_geometry(&existing, &storage_setup, &win_state_setup);
                apply_win11_dwm_style(&existing);
                taskbar_setup.attach_window(app.handle(), &existing);
            } else {
                let _win = ensure_main_window(app.handle()).map_err(std::io::Error::other)?;
            };
            platform::theme_watcher::spawn_system_theme_watcher(app.handle().clone());

            if let Ok(tray) = build_tray_icon(app.handle()) {
                *win_state_setup.tray_icon.lock() = Some(tray);
            }

            let api_source = storage_setup.get_setting_str("common.apiSource");
            if api_source.starts_with("user_api_") {
                let ua = Arc::clone(&user_api_setup);
                tauri::async_runtime::spawn(async move {
                    let _ = ua.set_user_api(&api_source).await;
                });
            }

            Ok(())
        })
        .on_window_event(move |window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Resized(size) => {
                    let fullscreen = window.is_fullscreen().unwrap_or(false);
                    let prev_full = win_state_events
                        .last_fullscreen
                        .swap(fullscreen, Ordering::Relaxed);
                    if fullscreen != prev_full {
                        let _ = window.emit("winMain_window_fullscreen_change", fullscreen);
                    }
                    let maximized = !fullscreen && window.is_maximized().unwrap_or(false);
                    let prev_max = win_state_events
                        .last_maximized
                        .swap(maximized, Ordering::Relaxed);
                    if maximized != prev_max {
                        let _ = window.emit("winMain_window_maximized_change", maximized);
                    }

                    let minimized = window.is_minimized().unwrap_or(false);
                    let prev_min = win_state_events
                        .last_minimized
                        .swap(minimized, Ordering::Relaxed);
                    // When restored from minimize (or hidden-to-tray) the OS may deliver a
                    // Resized with a real non-zero size while the visibility flags are still
                    // stale; run the same restore path so the renderer never strands in a
                    // hibernated/blank state.
                    let restored_with_size = !minimized
                        && size.width > 0
                        && size.height > 0
                        && window.is_visible().unwrap_or(false)
                        && (win_state_events.window_hidden.load(Ordering::Relaxed)
                            || !win_state_events.frontend_visible.load(Ordering::Relaxed));
                    if minimized != prev_min || restored_with_size {
                        let visible = window.is_visible().unwrap_or(!minimized) && !minimized;
                        win_state_events
                            .frontend_visible
                            .store(visible, Ordering::Relaxed);
                        if visible {
                            win_state_events
                                .window_hidden
                                .store(false, Ordering::Relaxed);
                            tray_lifecycle_events.cancel_destroy();
                            win_state_events.touch_renderer_heartbeat();
                            if let Some(payload) =
                                latest_audio_progress_payload(&window.app_handle())
                            {
                                let _ = window.emit("audio_progress", payload);
                            }
                        }
                        if minimized {
                            set_main_webview_memory_target_low(window, true);
                            std::thread::spawn(storage::trim_backend_memory_sync);
                        } else if visible {
                            set_main_webview_memory_target_low(window, false);
                        }
                        let _ = window.emit(
                            "winMain_window_visibility_change",
                            json!({ "visible": visible, "minimized": minimized }),
                        );
                    }
                }
                WindowEvent::Focused(focused) => {
                    if *focused {
                        set_main_webview_memory_target_low(window, false);
                        tray_lifecycle_events.cancel_destroy();
                        let _ = window.emit("winMain_focus", Value::Null);
                        let minimized = window.is_minimized().unwrap_or(false);
                        if !minimized && window.is_visible().unwrap_or(true) {
                            win_state_events
                                .window_hidden
                                .store(false, Ordering::Relaxed);
                            win_state_events.last_minimized.store(false, Ordering::Relaxed);
                            win_state_events
                                .frontend_visible
                                .store(true, Ordering::Relaxed);
                            win_state_events.touch_renderer_heartbeat();
                            if let Some(payload) =
                                latest_audio_progress_payload(&window.app_handle())
                            {
                                let _ = window.emit("audio_progress", payload);
                            }
                            let _ = window.emit(
                                "winMain_window_visibility_change",
                                json!({ "visible": true, "minimized": false }),
                            );
                        }
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    if storage_events.get_setting_bool("tray.enable", false)
                        && win_state_events.tray_icon.lock().is_some()
                    {
                        api.prevent_close();
                        // The frontend owns gapless successor selection. Cancel it
                        // before entering tray mode, where Ended drives the queue.
                        window.app_handle().state::<Arc<AudioEngine>>().clear_next();
                        win_state_events
                            .window_hidden
                            .store(true, Ordering::Relaxed);
                        win_state_events
                            .frontend_visible
                            .store(false, Ordering::Relaxed);
                        let _ = window.emit(
                            "winMain_window_visibility_change",
                            json!({ "visible": false, "minimized": false }),
                        );
                        set_main_webview_memory_target_low(window, true);
                        let _ = window.hide();
                        tray_lifecycle_events.schedule_destroy(window.app_handle().clone(), 5000);
                    }
                }
                WindowEvent::Destroyed => {
                    // Also cancel anything staged during the delayed tray teardown
                    // (or any other path that destroys the main WebView).
                    window.app_handle().state::<Arc<AudioEngine>>().clear_next();
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building LX Music Tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    let storage = app_handle.state::<Arc<AppStorage>>();
                    let ws = app_handle.state::<Arc<WindowState>>();
                    if storage.get_setting_bool("tray.enable", false)
                        && ws.tray_icon.lock().is_some()
                    {
                        api.prevent_exit();
                    }
                }
            }
        });
}

#[tauri::command]
fn window_set_dwm_dark(app: AppHandle, dark: bool) {
    if let Some(win) = app.get_webview_window("main") {
        windows::apply_win11_dwm_dark_mode(&win, dark);
    }
}

fn set_main_webview_memory_target_low(window: &tauri::Window, low: bool) {
    if let Some(win) = window.app_handle().get_webview_window("main") {
        windows::set_webview_memory_target_low(&win, low);
    }
}

#[tauri::command]
fn window_set_memory_target_low(app: AppHandle, low: bool) {
    if let Some(win) = app.get_webview_window("main") {
        windows::set_webview_memory_target_low(&win, low);
    }
}

fn latest_audio_progress_payload(app: &AppHandle) -> Option<Value> {
    let snap = app.state::<Arc<AudioEngine>>().snapshot();
    if snap.status != PlaybackStatus::Playing && !snap.has_source {
        return None;
    }
    Some(json!({
        "progress": {
            "positionMs": snap.position_ms,
            "durationMs": snap.duration_ms,
            "playbackRate": snap.playback_rate,
            "sentUnixMs": crate::ipc_router::now_unix_ms(),
        }
    }))
}

#[tauri::command]
fn window_renderer_heartbeat(app: AppHandle) {
    app.state::<Arc<WindowState>>().touch_renderer_heartbeat();
}

#[tauri::command]
fn window_set_frontend_visibility(app: AppHandle, visible: bool) {
    let win_state = app.state::<Arc<WindowState>>();
    win_state
        .frontend_visible
        .store(visible, Ordering::Relaxed);
    if visible {
        win_state.touch_renderer_heartbeat();
        if let Some(win) = app.get_webview_window("main") {
            if let Some(payload) = latest_audio_progress_payload(&app) {
                let _ = win.emit("audio_progress", payload);
            }
        }
    }
}

fn resolve_legacy_lx_db_path(custom_path: Option<String>) -> Option<PathBuf> {
    if let Some(p) = custom_path {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            return Some(if path.is_dir() {
                path.join("lx.data.db")
            } else {
                path
            });
        }
    }
    dirs::config_dir().map(|d| {
        d.join("lx-music-desktop")
            .join("LxDatas")
            .join("lx.data.db")
    })
}

#[tauri::command]
fn lyric_offset_get(
    id: String,
    db: tauri::State<'_, Arc<SqliteDb>>,
) -> Result<i64, String> {
    db.get_lyric_offset(&id)
}

#[tauri::command]
fn lyric_offset_set(
    id: String,
    offset_ms: i64,
    db: tauri::State<'_, Arc<SqliteDb>>,
) -> Result<(), String> {
    db.set_lyric_offset(&id, offset_ms)
}

#[tauri::command]
fn detect_legacy_lx_data(
    custom_path: Option<String>,
) -> Result<LegacyLxDetectResult, String> {
    let Some(path) = resolve_legacy_lx_db_path(custom_path) else {
        return Ok(LegacyLxDetectResult {
            found: false,
            db_path: None,
            love_count: 0,
            user_list_count: 0,
            total_tracks: 0,
        });
    };
    SqliteDb::detect_legacy_lx_db(&path)
}

#[tauri::command]
fn import_legacy_lx_data(
    custom_path: Option<String>,
    db: tauri::State<'_, Arc<SqliteDb>>,
) -> Result<LegacyLxImportReport, String> {
    let Some(path) = resolve_legacy_lx_db_path(custom_path) else {
        return Err("无法确定旧版 LX Music 数据库路径（legacy lx.data.db path not found）".to_string());
    };
    if !path.is_file() {
        return Err(format!(
            "未找到旧版 LX Music 数据库文件（legacy database file not found）: {}",
            path.display()
        ));
    }
    db.import_legacy_lx_db(&path)
}

fn build_tray_icon(app: &tauri::AppHandle) -> tauri::Result<tauri::tray::TrayIcon> {
    let show_item = MenuItem::with_id(app, "tray_show", "显示主界面", true, None::<&str>)?;
    let toggle_play_item = MenuItem::with_id(app, "tray_toggle_play", "播放 / 暂停", true, None::<&str>)?;
    let prev_item = MenuItem::with_id(app, "tray_prev", "上一曲", true, None::<&str>)?;
    let next_item = MenuItem::with_id(app, "tray_next", "下一曲", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "tray_quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&show_item, &toggle_play_item, &prev_item, &next_item, &quit_item],
    )?;

    let tooltip = if cfg!(debug_assertions) {
        "LX Music [Dev Preview]"
    } else {
        "LX Music"
    };

    let mut builder = TrayIconBuilder::with_id("lx_main_tray")
        .tooltip(tooltip)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray_show" => {
                let _ = ensure_main_window(app);
            }
            "tray_toggle_play" => {
                let ws = app.state::<Arc<WindowState>>();
                let action = if ws.is_playing.load(Ordering::Relaxed) {
                    "pause"
                } else {
                    "play"
                };
                app.state::<Arc<BackgroundQueueController>>()
                    .handle_tray_action(action);
            }
            "tray_prev" => {
                app.state::<Arc<BackgroundQueueController>>()
                    .handle_tray_action("prev");
            }
            "tray_next" => {
                app.state::<Arc<BackgroundQueueController>>()
                    .handle_tray_action("next");
            }
            "tray_quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = ensure_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)
}
