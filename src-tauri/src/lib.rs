mod audio;
mod audio_proxy;
mod http_bridge;
mod ipc_router;
mod lyric_decode;
mod platform;
mod queue;
mod storage;
mod user_api;
mod windows;

use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde_json::{json, Value};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};

use audio::{
    audio_get_snapshot, audio_list_devices, audio_load, audio_pause, audio_play, audio_seek,
    audio_set_convolution, audio_set_device, audio_set_eq, audio_set_max_channels, audio_set_mute,
    audio_set_panner, audio_set_pitch_shifter, audio_set_playback_rate, audio_set_preserves_pitch,
    audio_set_spectrum_mode, audio_set_volume, audio_stop,
};
use audio::engine::AudioEngine;
use audio_proxy::{audio_prefetch_source, audio_register_source, AudioProxy};
use http_bridge::{deflate_raw, http_cancel, http_request, http_request_bin, HttpBridge};
use ipc_router::{lx_ipc_invoke, lx_ipc_send, show_item_in_folder, HotkeyManager, WindowState};
use lyric_decode::decode_krc;
use platform::smtc::SmtcController;
use queue::{player_get_full_state, player_sync_queue, BackgroundQueueController};
use storage::db::SqliteDb;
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
    let audio_engine = AudioEngine::new(Arc::clone(&audio_proxy), audio_evt_tx);
    let smtc = Arc::new(SmtcController::new(smtc_evt_tx));
    let queue_ctrl =
        BackgroundQueueController::new(Arc::clone(&audio_engine), Arc::clone(&smtc));
    let tray_lifecycle = Arc::new(TrayLifecycleManager::new());

    let storage_setup = Arc::clone(&storage);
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
        .manage(http_bridge)
        .manage(Arc::clone(&audio_proxy))
        .manage(user_api)
        .manage(win_state)
        .manage(hotkeys)
        .manage(audio_engine)
        .manage(smtc)
        .manage(queue_ctrl)
        .manage(tray_lifecycle)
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
        ])
        .setup(move |app| {
            user_api_setup.attach_app(app.handle().clone());
            queue_setup.attach_app(app.handle().clone());
            if let (Some(a_rx), Some(s_rx)) = (audio_evt_rx_setup.take(), smtc_evt_rx_setup.take())
            {
                tauri::async_runtime::spawn(Arc::clone(&queue_setup).run_event_loops(a_rx, s_rx));
            }

            if let Some(existing) = app.get_webview_window("main") {
                apply_initial_window_geometry(&existing, &storage_setup, &win_state_setup);
                apply_win11_dwm_style(&existing);
            } else {
                let _win = ensure_main_window(app.handle()).map_err(std::io::Error::other)?;
            };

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
                WindowEvent::Resized(_) => {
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
                    if minimized != prev_min {
                        let visible = window.is_visible().unwrap_or(!minimized) && !minimized;
                        if visible {
                            tray_lifecycle_events.cancel_destroy();
                        }
                        let _ = window.emit(
                            "winMain_window_visibility_change",
                            json!({ "visible": visible, "minimized": minimized }),
                        );
                    }
                }
                WindowEvent::Focused(focused) => {
                    if *focused {
                        tray_lifecycle_events.cancel_destroy();
                        let _ = window.emit("winMain_focus", Value::Null);
                        let minimized = window.is_minimized().unwrap_or(false);
                        if !minimized && window.is_visible().unwrap_or(true) {
                            win_state_events.last_minimized.store(false, Ordering::Relaxed);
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
                        let _ = window.emit(
                            "winMain_window_visibility_change",
                            json!({ "visible": false, "minimized": false }),
                        );
                        let _ = window.hide();
                        tray_lifecycle_events.schedule_destroy(window.app_handle().clone(), 5000);
                    }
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
