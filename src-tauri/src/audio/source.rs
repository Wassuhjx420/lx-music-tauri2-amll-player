use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use symphonia::core::io::MediaSource;
use tokio::sync::Notify;

use crate::audio_proxy::{AudioProxy, TrackSession};
use crate::http_bridge::ProxyConfig;

const STREAM_READ_WINDOW: usize = 256 * 1024;

pub enum OpenedSource {
    Local {
        path: PathBuf,
        ext_hint: Option<String>,
    },
    Stream {
        source: StreamedMediaSource,
        ext_hint: Option<String>,
    },
}

pub fn resolve_local_path(src: &str) -> Option<PathBuf> {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let decoded = percent_decode(rest);
        let stripped = decoded
            .strip_prefix('/')
            .filter(|s| s.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(&decoded);
        let normalized = stripped.replace('/', "\\");
        return Some(PathBuf::from(normalized));
    }
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Some(PathBuf::from(trimmed));
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn ext_from_path(p: &Path) -> Option<String> {
    p.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
}

pub fn mime_to_ext(content_type: &str, url: &str) -> Option<String> {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match ct.as_str() {
        "audio/flac" | "audio/x-flac" => return Some("flac".to_string()),
        "audio/mpeg" | "audio/mp3" => return Some("mp3".to_string()),
        "audio/aac" | "audio/aacp" | "audio/x-aac" => return Some("aac".to_string()),
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => return Some("m4a".to_string()),
        "audio/ogg" | "application/ogg" => return Some("ogg".to_string()),
        "audio/webm" => return Some("webm".to_string()),
        "audio/x-matroska" => return Some("mkv".to_string()),
        "audio/x-ms-wma" => return Some("wma".to_string()),
        "audio/aiff" | "audio/x-aiff" => return Some("aiff".to_string()),
        "audio/wav" | "audio/x-wav" | "audio/wave" => return Some("wav".to_string()),
        _ => {}
    }
    let path_part = url.split(|c| c == '?' || c == '#').next().unwrap_or(url);
    ext_from_path(Path::new(path_part))
}

pub async fn open_audio_source(
    src: &str,
    proxy_cfg: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    audio_proxy: Arc<AudioProxy>,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Result<OpenedSource, String> {
    open_audio_source_with_mode(src, proxy_cfg, headers, audio_proxy, cancel, cancel_notify, false).await
}

pub async fn open_audio_source_background(
    src: &str,
    proxy_cfg: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    audio_proxy: Arc<AudioProxy>,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
) -> Result<OpenedSource, String> {
    open_audio_source_with_mode(src, proxy_cfg, headers, audio_proxy, cancel, cancel_notify, true).await
}

async fn open_audio_source_with_mode(
    src: &str,
    proxy_cfg: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
    audio_proxy: Arc<AudioProxy>,
    cancel: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    background: bool,
) -> Result<OpenedSource, String> {
    if let Some(path) = resolve_local_path(src) {
        if !path.is_file() {
            return Err(format!("local audio file not found: {}", path.display()));
        }
        let ext_hint = ext_from_path(&path);
        return Ok(OpenedSource::Local { path, ext_hint });
    }

    let (session, meta) = if background {
        audio_proxy.open_session_background(src, proxy_cfg, headers).await?
    } else {
        audio_proxy.open_session(src, proxy_cfg, headers).await?
    };
    if meta.failed {
        return Err("audio stream initialization failed".to_string());
    }
    let ext_hint = mime_to_ext(&meta.content_type, &session.url);
    let total_len = meta.total_len;
    let accept_ranges = meta.accept_ranges;

    Ok(OpenedSource::Stream {
        source: StreamedMediaSource {
            inner: SourceBacking::Proxy {
                proxy: audio_proxy,
                session,
                total_len,
                accept_ranges,
                background,
                pos: 0,
                buf_start: 0,
                buf: Vec::new(),
                cancel,
                cancel_notify,
            },
        },
        ext_hint,
    })
}

pub struct StreamedMediaSource {
    inner: SourceBacking,
}

enum SourceBacking {
    File {
        file: File,
        len: u64,
    },
    Proxy {
        proxy: Arc<AudioProxy>,
        session: Arc<TrackSession>,
        total_len: Option<u64>,
        accept_ranges: bool,
        background: bool,
        pos: u64,
        buf_start: u64,
        buf: Vec<u8>,
        cancel: Arc<AtomicBool>,
        cancel_notify: Arc<Notify>,
    },
}

impl StreamedMediaSource {
    pub fn from_file(file: File, len: u64) -> Self {
        Self {
            inner: SourceBacking::File { file, len },
        }
    }
}

impl Read for StreamedMediaSource {
    fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> {
        if dst.is_empty() {
            return Ok(0);
        }
        match &mut self.inner {
            SourceBacking::File { file, .. } => file.read(dst),
            SourceBacking::Proxy {
                proxy,
                session,
                total_len,
                background,
                pos,
                buf_start,
                buf,
                cancel,
                cancel_notify,
                ..
            } => {
                if cancel.load(Ordering::Relaxed) || session.evicted.load(Ordering::Relaxed) {
                    // Must not return ErrorKind::Interrupted: Symphonia's MediaSourceStream::read_buf_exact
                    // retries Interrupted in an unbounded tight loop.
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionAborted,
                        "stream canceled",
                    ));
                }
                if total_len.is_none() {
                    if let Some(updated_total) = session.meta.read().as_ref().and_then(|m| m.total_len) {
                        *total_len = Some(updated_total);
                    }
                }
                if let Some(total) = *total_len {
                    if *pos >= total {
                        return Ok(0);
                    }
                }

                let cached_end = *buf_start + buf.len() as u64;
                if *pos < *buf_start || *pos >= cached_end {
                    let fetch_offset = *pos;
                    let req_len = STREAM_READ_WINDOW.max(dst.len()).min(512 * 1024);
                    let proxy_cl = Arc::clone(proxy);
                    let sess_cl = Arc::clone(session);
                    let cancel_cl = Arc::clone(cancel);
                    let notify_cl = Arc::clone(cancel_notify);
                    let background = *background;

                    let res = tauri::async_runtime::block_on(async move {
                        tokio::select! {
                            r = async {
                                if background {
                                    proxy_cl.read_session_range_background(&sess_cl, fetch_offset, req_len, &cancel_cl).await
                                } else {
                                    proxy_cl.read_session_range(&sess_cl, fetch_offset, req_len, &cancel_cl).await
                                }
                            } => r,
                            _ = notify_cl.notified() => Err("stream canceled".to_string()),
                        }
                    });
                    let chunk = res.map_err(|e| {
                        let kind = if e.contains("cancel") {
                            std::io::ErrorKind::ConnectionAborted
                        } else {
                            std::io::ErrorKind::Other
                        };
                        std::io::Error::new(kind, e)
                    })?;
                    if chunk.is_empty() {
                        return Ok(0);
                    }
                    *buf_start = fetch_offset;
                    *buf = chunk;
                }

                let local_off = (*pos - *buf_start) as usize;
                let avail = buf.len().saturating_sub(local_off);
                let to_copy = avail.min(dst.len());
                if to_copy == 0 {
                    return Ok(0);
                }
                dst[..to_copy].copy_from_slice(&buf[local_off..local_off + to_copy]);
                *pos += to_copy as u64;
                Ok(to_copy)
            }
        }
    }
}

impl Seek for StreamedMediaSource {
    fn seek(&mut self, seek_from: SeekFrom) -> std::io::Result<u64> {
        match &mut self.inner {
            SourceBacking::File { file, .. } => file.seek(seek_from),
            SourceBacking::Proxy {
                session,
                total_len,
                pos,
                ..
            } => {
                if total_len.is_none() {
                    if let Some(updated_total) = session.meta.read().as_ref().and_then(|m| m.total_len) {
                        *total_len = Some(updated_total);
                    }
                }
                let next_pos: i128 = match seek_from {
                    SeekFrom::Start(v) => v as i128,
                    SeekFrom::Current(d) => (*pos as i128) + (d as i128),
                    SeekFrom::End(d) => {
                        let Some(total) = *total_len else {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::Unsupported,
                                "cannot seek from end without content length",
                            ));
                        };
                        (total as i128) + (d as i128)
                    }
                };
                if next_pos < 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "negative seek position",
                    ));
                }
                *pos = next_pos as u64;
                Ok(*pos)
            }
        }
    }
}

impl MediaSource for StreamedMediaSource {
    fn is_seekable(&self) -> bool {
        match &self.inner {
            SourceBacking::File { .. } => true,
            SourceBacking::Proxy {
                session,
                accept_ranges,
                ..
            } => {
                *accept_ranges
                    || session.completed_stream.load(Ordering::Relaxed)
                    || session
                        .meta
                        .read()
                        .as_ref()
                        .and_then(|m| m.total_len)
                        .is_some()
            }
        }
    }

    fn byte_len(&self) -> Option<u64> {
        match &self.inner {
            SourceBacking::File { len, .. } => Some(*len),
            SourceBacking::Proxy {
                session, total_len, ..
            } => total_len.or_else(|| session.meta.read().as_ref().and_then(|m| m.total_len)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, SeekFrom};
    use symphonia::core::io::MediaSource;

    fn temp_root() -> PathBuf {
        let preferred = PathBuf::from("F:/DevCache/tmp");
        if preferred.is_dir() {
            preferred
        } else {
            std::env::temp_dir()
        }
    }

    #[test]
    fn resolve_local_path_handles_urls_and_windows_paths() {
        assert_eq!(resolve_local_path(""), None);
        assert_eq!(resolve_local_path("   "), None);
        assert_eq!(resolve_local_path("http://example.com/a.mp3"), None);
        assert_eq!(resolve_local_path("https://example.com/a.mp3?sig=1"), None);
        assert_eq!(
            resolve_local_path("C:\\Music\\song.flac"),
            Some(PathBuf::from("C:\\Music\\song.flac"))
        );
        assert_eq!(
            resolve_local_path("file:///C:/Music/My%20Song.flac"),
            Some(PathBuf::from("C:\\Music\\My Song.flac"))
        );
        assert_eq!(
            resolve_local_path("file:///C:/Music/%E4%B8%AD%E6%96%87.mp3"),
            Some(PathBuf::from("C:\\Music\\中文.mp3"))
        );
        assert_eq!(
            resolve_local_path("file:///C:/a%ZZb%2"),
            Some(PathBuf::from("C:\\a%ZZb%2"))
        );
    }

    #[test]
    fn mime_to_ext_prefers_mime_then_url_without_query_or_fragment() {
        assert_eq!(
            mime_to_ext("audio/flac; charset=utf-8", "https://x/unknown"),
            Some("flac".to_string())
        );
        assert_eq!(mime_to_ext("AUDIO/MPEG", ""), Some("mp3".to_string()));
        assert_eq!(
            mime_to_ext("application/octet-stream", "https://x/a.FLAC?token=1"),
            Some("flac".to_string())
        );
        assert_eq!(
            mime_to_ext("audio/mp4", "https://x/a"),
            Some("m4a".to_string())
        );
        assert_eq!(
            mime_to_ext("application/octet-stream", "https://x/a.MP3#t=1"),
            Some("mp3".to_string())
        );
        assert_eq!(mime_to_ext("", "https://x/noext"), None);
        assert_eq!(
            mime_to_ext("application/octet-stream", "https://x/dir.name/track?a=b.mp4"),
            None
        );
    }

    #[test]
    fn streamed_file_source_reads_seeks_and_reports_bounds() {
        let path = temp_root().join(format!(
            "lx_source_test_{}_{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let bytes: Vec<u8> = (0..64u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let file = File::open(&path).unwrap();
        let len = file.metadata().unwrap().len();
        let mut src = StreamedMediaSource::from_file(file, len);
        assert!(src.is_seekable());
        assert_eq!(src.byte_len(), Some(64));

        let mut head = [0u8; 4];
        assert_eq!(src.read(&mut head).unwrap(), 4);
        assert_eq!(head, [0, 1, 2, 3]);

        assert_eq!(src.seek(SeekFrom::Start(10)).unwrap(), 10);
        let mut mid = [0u8; 3];
        assert_eq!(src.read(&mut mid).unwrap(), 3);
        assert_eq!(mid, [10, 11, 12]);

        assert_eq!(src.seek(SeekFrom::Current(-2)).unwrap(), 11);
        let mut one = [0u8; 1];
        assert_eq!(src.read(&mut one).unwrap(), 1);
        assert_eq!(one[0], 11);

        assert_eq!(src.seek(SeekFrom::End(-3)).unwrap(), 61);
        let mut tail = [0u8; 8];
        assert_eq!(src.read(&mut tail).unwrap(), 3);
        assert_eq!(&tail[..3], &[61, 62, 63]);
        assert_eq!(src.read(&mut tail).unwrap(), 0);

        let neg = src.seek(SeekFrom::Current(-100)).unwrap_err();
        assert_eq!(neg.kind(), std::io::ErrorKind::InvalidInput);

        let _ = std::fs::remove_file(&path);
    }
}
