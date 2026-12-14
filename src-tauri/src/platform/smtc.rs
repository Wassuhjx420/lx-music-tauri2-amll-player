use std::sync::mpsc;
use std::time::Duration;

use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use tokio::sync::mpsc as tokio_mpsc;

#[derive(Debug, Clone)]
pub enum SmtcAction {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekForward,
    SeekBackward,
    SetPositionSec(f64),
}

enum SmtcCmd {
    Metadata {
        title: String,
        artist: String,
        album: String,
        cover_url: Option<String>,
        duration_ms: u64,
    },
    Playback {
        state: SmtcPlayState,
        position_ms: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtcPlayState {
    Stopped,
    Paused,
    Playing,
}

pub struct SmtcController {
    tx: mpsc::Sender<SmtcCmd>,
}

impl SmtcController {
    pub fn new(action_tx: tokio_mpsc::UnboundedSender<SmtcAction>) -> Self {
        let (tx, rx) = mpsc::channel::<SmtcCmd>();
        std::thread::Builder::new()
            .name("lx-smtc".to_string())
            .spawn(move || smtc_worker_loop(rx, action_tx))
            .expect("failed to spawn lx-smtc thread");
        Self { tx }
    }

    pub fn update_metadata(
        &self,
        title: String,
        artist: String,
        album: String,
        cover_url: Option<String>,
        duration_ms: u64,
    ) {
        let _ = self.tx.send(SmtcCmd::Metadata {
            title,
            artist,
            album,
            cover_url,
            duration_ms,
        });
    }

    pub fn update_playback(&self, state: SmtcPlayState, position_ms: u64) {
        let _ = self.tx.send(SmtcCmd::Playback { state, position_ms });
    }
}

fn normalize_cover_url(raw: Option<String>) -> Option<String> {
    let s = raw?.trim().to_string();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        // Skip internal protocol URLs that Windows Storage/Uri cannot fetch directly
        if s.starts_with("http://lxaudio.localhost") || s.starts_with("http://asset.localhost") {
            return None;
        }
        return Some(s);
    }
    // souvlaki strips `file://` verbatim before passing to StorageFile::GetFileFromPathAsync
    let local_path = if let Some(rest) = s.strip_prefix("file://") {
        rest.trim_start_matches('/').replace('/', "\\")
    } else {
        s.replace('/', "\\")
    };
    if local_path.is_empty() {
        None
    } else {
        Some(format!("file://{local_path}"))
    }
}

#[cfg(target_os = "windows")]
mod win_dummy {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassExW, TranslateMessage, MSG, PM_REMOVE, WNDCLASSEXW,
    };

    pub struct DummyWindow {
        pub hwnd: HWND,
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    impl DummyWindow {
        pub fn new() -> Result<Self, String> {
            let class_name: Vec<u16> = "LxMusicSmtcHost\0".encode_utf16().collect();
            let title: Vec<u16> = "\0".encode_utf16().collect();
            unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: Some(wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: instance,
                    hIcon: std::ptr::null_mut(),
                    hCursor: std::ptr::null_mut(),
                    hbrBackground: std::ptr::null_mut(),
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                let _ = RegisterClassExW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    return Err(format!(
                        "CreateWindowExW failed: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                Ok(Self { hwnd })
            }
        }

        pub fn hwnd_c_void(&self) -> *mut c_void {
            self.hwnd as *mut c_void
        }

        pub fn pump_messages(&self) {
            unsafe {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    impl Drop for DummyWindow {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
        }
    }
}

fn smtc_worker_loop(rx: mpsc::Receiver<SmtcCmd>, action_tx: tokio_mpsc::UnboundedSender<SmtcAction>) {
    #[cfg(target_os = "windows")]
    let dummy = match win_dummy::DummyWindow::new() {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("[smtc] dummy window failed: {e}");
            None
        }
    };

    #[cfg(target_os = "windows")]
    let hwnd = dummy.as_ref().map(|d| d.hwnd_c_void());
    #[cfg(not(target_os = "windows"))]
    let hwnd = None;

    let mut controls = match MediaControls::new(PlatformConfig {
        display_name: "LX Music",
        dbus_name: "cn.toside.music.desktop",
        hwnd,
    }) {
        Ok(mut c) => {
            let tx_cb = action_tx.clone();
            if let Err(e) = c.attach(move |evt| {
                let mapped = match evt {
                    MediaControlEvent::Play => Some(SmtcAction::Play),
                    MediaControlEvent::Pause => Some(SmtcAction::Pause),
                    MediaControlEvent::Toggle => Some(SmtcAction::Toggle),
                    MediaControlEvent::Next => Some(SmtcAction::Next),
                    MediaControlEvent::Previous => Some(SmtcAction::Previous),
                    MediaControlEvent::Stop => Some(SmtcAction::Stop),
                    MediaControlEvent::Seek(SeekDirection::Forward)
                    | MediaControlEvent::SeekBy(SeekDirection::Forward, _) => {
                        Some(SmtcAction::SeekForward)
                    }
                    MediaControlEvent::Seek(SeekDirection::Backward)
                    | MediaControlEvent::SeekBy(SeekDirection::Backward, _) => {
                        Some(SmtcAction::SeekBackward)
                    }
                    MediaControlEvent::SetPosition(pos) => {
                        Some(SmtcAction::SetPositionSec(pos.0.as_secs_f64()))
                    }
                    _ => None,
                };
                if let Some(act) = mapped {
                    let _ = tx_cb.send(act);
                }
            }) {
                eprintln!("[smtc] attach failed: {e}");
                None
            } else {
                Some(c)
            }
        }
        Err(e) => {
            eprintln!("[smtc] init failed: {e}");
            None
        }
    };

    loop {
        #[cfg(target_os = "windows")]
        if let Some(ref d) = dummy {
            d.pump_messages();
        }
        match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(cmd) => {
                apply_smtc_cmd(&mut controls, cmd);
                while let Ok(more) = rx.try_recv() {
                    apply_smtc_cmd(&mut controls, more);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn apply_smtc_cmd(controls: &mut Option<MediaControls>, cmd: SmtcCmd) {
    let Some(ref mut c) = controls else {
        return;
    };
    match cmd {
        SmtcCmd::Metadata {
            title,
            artist,
            album,
            cover_url,
            duration_ms,
        } => {
            let norm_cover = normalize_cover_url(cover_url);
            let meta = MediaMetadata {
                title: if title.is_empty() { None } else { Some(&title) },
                artist: if artist.is_empty() { None } else { Some(&artist) },
                album: if album.is_empty() { None } else { Some(&album) },
                cover_url: norm_cover.as_deref(),
                duration: if duration_ms > 0 {
                    Some(Duration::from_millis(duration_ms))
                } else {
                    None
                },
            };
            if c.set_metadata(meta).is_err() && norm_cover.is_some() {
                // Retry without cover URL if thumbnail URI fetch fails in WinRT
                let _ = c.set_metadata(MediaMetadata {
                    title: if title.is_empty() { None } else { Some(&title) },
                    artist: if artist.is_empty() { None } else { Some(&artist) },
                    album: if album.is_empty() { None } else { Some(&album) },
                    cover_url: None,
                    duration: if duration_ms > 0 {
                        Some(Duration::from_millis(duration_ms))
                    } else {
                        None
                    },
                });
            }
        }
        SmtcCmd::Playback { state, position_ms } => {
            let progress = Some(MediaPosition(Duration::from_millis(position_ms)));
            let pb = match state {
                SmtcPlayState::Stopped => MediaPlayback::Stopped,
                SmtcPlayState::Paused => MediaPlayback::Paused { progress },
                SmtcPlayState::Playing => MediaPlayback::Playing { progress },
            };
            let _ = c.set_playback(pb);
        }
    }
}
