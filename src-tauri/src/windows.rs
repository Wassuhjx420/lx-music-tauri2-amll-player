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
    win_state.window_hidden.store(true, Ordering::Relaxed);

    let _ = win.destroy();

    let user_api = app.state::<Arc<UserApiManager>>();
    user_api.run_gc();
    trim_backend_memory_sync();
}

pub fn ensure_main_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let lifecycle = app.state::<Arc<TrayLifecycleManager>>();
    let win_state = app.state::<Arc<WindowState>>();
    lifecycle.cancel_destroy();

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        win_state.window_hidden.store(false, Ordering::Relaxed);
        win_state.last_minimized.store(false, Ordering::Relaxed);
        win_state.frontend_visible.store(true, Ordering::Relaxed);
        win_state.touch_renderer_heartbeat();
        let _ = win.emit(
            "winMain_window_visibility_change",
            json!({ "visible": true, "minimized": false }),
        );
        return Ok(win);
    }

    let storage = app.state::<Arc<AppStorage>>();
    let win_state = app.state::<Arc<WindowState>>();
    win_state.inited_sent.store(false, Ordering::Release);
    win_state.window_hidden.store(false, Ordering::Relaxed);
    win_state.last_minimized.store(false, Ordering::Relaxed);
    win_state.frontend_visible.store(true, Ordering::Relaxed);
    win_state.touch_renderer_heartbeat();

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
    if cfg!(debug_assertions)
        || std::env::var_os("LX_DATA_DIR").is_some()
        || storage.is_portable_mode()
    {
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
    disable_default_context_menu(&win);
    app.state::<Arc<crate::platform::taskbar::TaskbarController>>()
        .attach_window(app, &win);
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

    let (raw_w, raw_h) = if saved_w >= 828 && saved_h >= 540 {
        (saved_w, saved_h)
    } else {
        size_for_id(size_id)
    };
    let (w, h) = clamp_to_monitor_work_area(win, raw_w, raw_h);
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

pub fn apply_win11_dwm_dark_mode(win: &WebviewWindow, dark: bool) {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
        };
        if let Ok(hwnd) = win.hwnd() {
            // BOOL = i32，1 表示深色标题栏/边框，0 表示浅色。
            let value: i32 = if dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd.0 as _,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&value as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (win, dark);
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
    let initial_dark = crate::platform::theme_watcher::read_system_dark_mode().unwrap_or(true);
    apply_win11_dwm_dark_mode(_win, initial_dark);
}

pub fn clamp_to_monitor_work_area(win: &WebviewWindow, raw_w: u32, raw_h: u32) -> (u32, u32) {
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let work = m.work_area();
        let scale = m.scale_factor().max(1.0);
        let max_w = ((work.size.width as f64 / scale) - 24.0)
            .floor()
            .max(828.0) as u32;
        let max_h = ((work.size.height as f64 / scale) - 24.0)
            .floor()
            .max(540.0) as u32;
        return (raw_w.min(max_w), raw_h.min(max_h));
    }
    (raw_w, raw_h)
}

/// Ask WebView2 to lower (or restore) its renderer memory usage target level.
/// Older WebView2 runtimes that lack `ICoreWebView2_19` are silently ignored.
pub fn set_webview_memory_target_low(_win: &WebviewWindow, low: bool) {
    #[cfg(target_os = "windows")]
    let _ = _win.with_webview(move |webview| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        if let Ok(core) = webview.controller().CoreWebView2() {
            if let Ok(core19) = windows_core::Interface::cast::<ICoreWebView2_19>(&core) {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
    #[cfg(not(target_os = "windows"))]
    let _ = low;
}

pub fn disable_default_context_menu(_win: &WebviewWindow) {
    #[cfg(target_os = "windows")]
    let _ = _win.with_webview(|webview| unsafe {
        if let Ok(core) = webview.controller().CoreWebView2() {
            if let Ok(settings) = core.Settings() {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
            }
        }
    });
}
