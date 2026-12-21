//! 系统深浅色监听。
//!
//! Windows 下通过 `RegNotifyChangeKeyValue` 阻塞等待
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
//! 的变动通知（零 CPU 轮询），仅在 `AppsUseLightTheme` 实际变化时向主窗口
//! 派发 `common_theme_change` 事件。

const PERSONALIZE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const VALUE_NAME: &str = "AppsUseLightTheme";

#[cfg(target_os = "windows")]
pub fn read_system_dark_mode() -> Option<bool> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(PERSONALIZE_SUBKEY)
        .ok()?;
    let light: u32 = key.get_value(VALUE_NAME).ok()?;
    Some(light == 0)
}

#[cfg(not(target_os = "windows"))]
pub fn read_system_dark_mode() -> Option<bool> {
    None
}

#[cfg(target_os = "windows")]
pub fn spawn_system_theme_watcher(app: tauri::AppHandle) {
    if let Err(err) = std::thread::Builder::new()
        .name("sys-theme-watcher".into())
        .spawn(move || win_impl::watch_loop(app))
    {
        eprintln!("[theme_watcher] 启动系统主题监听线程失败: {err}");
    }
}

#[cfg(not(target_os = "windows"))]
pub fn spawn_system_theme_watcher(_app: tauri::AppHandle) {}

#[cfg(target_os = "windows")]
mod win_impl {
    use std::ptr;
    use std::time::Duration;

    use tauri::{Emitter, Manager};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
        KEY_QUERY_VALUE, REG_NOTIFY_CHANGE_LAST_SET,
    };

    use super::{read_system_dark_mode, PERSONALIZE_SUBKEY};

    /// 退出作用域时自动关闭注册表句柄。
    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn open_personalize_key() -> Option<RegKeyGuard> {
        let subkey: Vec<u16> = PERSONALIZE_SUBKEY
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut hkey: HKEY = ptr::null_mut();
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_NOTIFY | KEY_QUERY_VALUE,
                &mut hkey,
            )
        };
        if rc != ERROR_SUCCESS || hkey.is_null() {
            None
        } else {
            Some(RegKeyGuard(hkey))
        }
    }

    pub fn watch_loop(app: tauri::AppHandle) {
        let Some(guard) = open_personalize_key() else {
            return;
        };
        let mut last_dark = read_system_dark_mode();

        loop {
            // 同步阻塞等待注册表变动，0% CPU。先挂起监听再读取当前值，避免漏掉竞态。
            let rc = unsafe {
                RegNotifyChangeKeyValue(
                    guard.0,
                    0,
                    REG_NOTIFY_CHANGE_LAST_SET,
                    ptr::null_mut(),
                    0,
                )
            };
            if rc != ERROR_SUCCESS {
                // 句柄失效等异常：退避后安全退出，避免死循环。
                std::thread::sleep(Duration::from_secs(2));
                break;
            }

            let current_dark = read_system_dark_mode();
            if let Some(is_dark) = current_dark {
                if last_dark != Some(is_dark) {
                    last_dark = Some(is_dark);
                    if let Some(win) = app.get_webview_window("main") {
                        let _ = win.emit(
                            "common_theme_change",
                            serde_json::json!({ "shouldUseDarkColors": is_dark }),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::read_system_dark_mode;

    #[test]
    fn read_system_dark_mode_does_not_panic() {
        let _ = read_system_dark_mode();
    }
}
