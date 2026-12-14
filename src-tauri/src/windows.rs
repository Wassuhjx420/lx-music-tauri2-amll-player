use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, WebviewWindow};

use crate::ipc_router::{size_for_id, WindowState};
use crate::storage::{trim_backend_memory_sync, AppStorage};
use crate::user_api::UserApiManager;

pub struct TrayLifecycleManager {
    destroy_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
}

impl TrayLifecycleManager {
    pub fn new() -> Self {
        Self {
            destroy_task: Mutex::new(None),
        }
    }

    pub fn cancel_destroy(&self) {
        if let Some(handle) = self.destroy_task.lock().take() {
            handle.abort();
        }
    }

    pub fn schedule_destroy(&self, app: AppHandle, delay_ms: u64) {
        if std::env::var_os("LX_KEEP_WINDOW_ALIVE").is_some() {
            return;
        }
        let storage = app.state::<Arc<AppStorage>>();
        if !storage.get_setting_bool("tray.destroyOnHide", true) {
            return;
        }

        self.cancel_destroy();
        let app_cl = app.clone();
        let handle = tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            destroy_main_window_if_hidden(&app_cl);
        });
        *self.destroy_task.lock() = Some(handle);
    }
}

fn destroy_main_window_if_hidden(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    #[cfg(debug_assertions)]
    if win.is_devtools_open() {
        return;
    }
    let visible = win.is_visible().unwrap_or(true);
    let minimized = win.is_minimized().unwrap_or(false);
    if visible || minimized {
        return;
    }

    // Only destroy the hidden webview when explicitly hidden to tray.
    let storage = app.state::<Arc<AppStorage>>();
    if !storage.get_setting_bool("tray.enable", false) {
        return;
    }

    let win_state = app.state::<Arc<WindowState>>();
    win_state.inited_sent.store(false, Ordering::Release);

    let _ = win.destroy();

    let user_api = app.state::<Arc<UserApiManager>>();
    user_api.run_gc();
    trim_backend_memory_sync();
}

pub fn ensure_main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let lifecycle = app.state::<Arc<TrayLifecycleManager>>();
    lifecycle.cancel_destroy();

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        let _ = win.emit(
            "winMain_window_visibility_change",
            json!({ "visible": true, "minimized": false }),
        );
        return Ok(win);
    }

    let storage = app.state::<Arc<AppStorage>>();
    let win_state = app.state::<Arc<WindowState>>();
    win_state.inited_sent.store(false, Ordering::Release);
    win_state.last_minimized.store(false, Ordering::Relaxed);

    let main_cfg = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or_else(|| "missing main window config".to_string())?;

    let mut win_builder =
        tauri::WebviewWindowBuilder::from_config(app, &main_cfg).map_err(|e| e.to_string())?;
    if cfg!(debug_assertions) || std::env::var_os("LX_DATA_DIR").is_some() {
        let webview_dir = storage.data_dir().join(".webview2");
        let _ = std::fs::create_dir_all(&webview_dir);
        win_builder = win_builder.data_directory(webview_dir);
    }
    #[cfg(debug_assertions)]
    {
        win_builder = win_builder.title("LX Music [Dev Preview]");
        if let Ok(extra_args) = std::env::var("LX_DEV_BROWSER_ARGS") {
            let base = main_cfg.additional_browser_args.as_deref().unwrap_or("");
            let merged = if base.is_empty() {
                extra_args
            } else {
                format!("{base} {extra_args}")
            };
            win_builder = win_builder.additional_browser_args(&merged);
        }
    }

    let win = win_builder.build().map_err(|e| e.to_string())?;
    apply_initial_window_geometry(&win, &storage, &win_state);
    apply_win11_dwm_style(&win);
    let _ = win.show();
    let _ = win.set_focus();
    Ok(win)
}

pub fn apply_initial_window_geometry(
    win: &WebviewWindow,
    storage: &AppStorage,
    win_state: &WindowState,
) {
    let setting = storage.get_setting();
    let size_id = setting
        .get("common.windowSizeId")
        .and_then(|v| v.as_u64())
        .unwrap_or(3) as usize;
    let saved_w = setting
        .get("common.windowWidth")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let saved_h = setting
        .get("common.windowHeight")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    let (w, h) = if saved_w >= 828 && saved_h >= 540 {
        (saved_w, saved_h)
    } else {
        size_for_id(size_id)
    };
    let _ = win.set_size(LogicalSize::new(w as f64, h as f64));
    let _ = win.center();

    if setting
        .get("common.windowMaximized")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        win_state.last_maximized.store(true, Ordering::Relaxed);
        let _ = win.maximize();
    }

    if setting
        .get("common.startInFullscreen")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        win_state.last_fullscreen.store(true, Ordering::Relaxed);
        let _ = win.set_fullscreen(true);
    }
}

pub fn apply_win11_dwm_style(_win: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE};
        if let Ok(hwnd) = _win.hwnd() {
            // DWMWCP_ROUND = 2
            let pref: u32 = 2;
            let _ = DwmSetWindowAttribute(
                hwnd.0 as _,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&pref as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}
