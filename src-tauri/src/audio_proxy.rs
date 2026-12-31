use parking_lot::{Mutex, RwLock};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_ENCODING, CONTENT_RANGE, CONTENT_TYPE, RANGE, REFERER, USER_AGENT};
use reqwest::{Client, Proxy, StatusCode};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::http::{header, Request, Response};
use tokio::sync::Notify;

use crate::http_bridge::ProxyConfig;

const CHUNK_SIZE: u64 = 256 * 1024; // 256 KiB chunks keep transient buffers tiny
const MAX_SERVE_RANGE_LEN: u64 = 512 * 1024; // Max 512 KiB per WebResourceResponse
const FIRST_OPEN_RANGE_LEN: u64 = 256 * 1024; // Fast 256 KiB first packet for instant canplay
const PREFETCH_WORKERS: usize = 3;
const MAX_CACHE_SESSIONS: usize = 6;
const MAX_CACHE_BYTES: u64 = 96 * 1024 * 1024;
const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChunkState {
    Empty,
    Downloading,
    Ready,
}

#[derive(Clone)]
pub(crate) struct TrackMeta {
    pub total_len: Option<u64>,
    pub content_type: String,
    pub accept_ranges: bool,
    pub failed: bool,
}

pub(crate) struct TrackSession {
    pub token: String,
    pub url: String,
    proxy: Option<ProxyConfig>,
    working_headers: RwLock<HeaderMap>,
    file_path: PathBuf,
    file: Mutex<Option<File>>,
    file_created: AtomicBool,
    pub meta: RwLock<Option<TrackMeta>>,
    init_lock: tokio::sync::Mutex<()>,
    chunks: Mutex<Vec<ChunkState>>,
    pub completed_stream: AtomicBool,
    notify: Arc<Notify>,
    priority_chunk: AtomicUsize,
    seek_epoch: AtomicU64,
    active_workers: AtomicUsize,
    last_used: AtomicU64,
    pub evicted: AtomicBool,
}

impl Drop for TrackSession {
    fn drop(&mut self) {
        if *self.evicted.get_mut() {
            let _ = self.file.get_mut().take();
            let _ = std::fs::remove_file(&self.file_path);
        }
    }
}

pub struct AudioProxy {
    cache_dir: PathBuf,
    default_client: Client,
    proxy_client: RwLock<Option<(String, Client)>>,
    sessions: RwLock<HashMap<String, Arc<TrackSession>>>,
    active_token: RwLock<Option<String>>,
    lru_seq: AtomicU64,
}

impl Drop for AudioProxy {
    fn drop(&mut self) {
        let mut sessions = self.sessions.write();
        for (_, sess) in sessions.drain() {
            sess.evicted.store(true, Ordering::Relaxed);
        }
        if let Ok(entries) = std::fs::read_dir(&self.cache_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("bin") {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
    }
}

impl AudioProxy {
    pub fn new(cache_dir: PathBuf) -> Self {
        if let Err(e) = std::fs::create_dir_all(&cache_dir) {
            eprintln!("[audio_proxy] create_dir_all failed: {e}");
        } else if let Ok(entries) = std::fs::read_dir(&cache_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|s| s.to_str()) == Some("bin") {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        let default_client = Self::build_client(None).expect("failed to build audio reqwest client");
        Self {
            cache_dir,
            default_client,
            proxy_client: RwLock::new(None),
            sessions: RwLock::new(HashMap::new()),
            active_token: RwLock::new(None),
            lru_seq: AtomicU64::new(1),
        }
    }

    fn build_client(proxy: Option<&ProxyConfig>) -> Result<Client, String> {
        let mut builder = Client::builder()
            .pool_max_idle_per_host(8)
            .tcp_nodelay(true)
            .tcp_keepalive(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(6))
            .read_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .no_gzip()
            .no_deflate()
            .no_brotli()
            .redirect(reqwest::redirect::Policy::limited(10));

        if let Some(p) = proxy {
            let host = p.host.trim();
            if !host.is_empty() {
                let port = p.port.trim();
                let proxy_url = if port.is_empty() {
                    format!("http://{host}")
                } else {
                    format!("http://{host}:{port}")
                };
                let rp = Proxy::all(&proxy_url).map_err(|e| format!("Invalid proxy: {e}"))?;
                builder = builder.proxy(rp);
            }
        }

        builder.build().map_err(|e| format!("Build audio client failed: {e}"))
    }

    fn client_for_proxy(&self, proxy: Option<&ProxyConfig>) -> Result<Client, String> {
        let Some(p) = proxy else {
            return Ok(self.default_client.clone());
        };
        let host = p.host.trim();
        if host.is_empty() {
            return Ok(self.default_client.clone());
        }
        let key = format!("{}:{}", host, p.port.trim());
        {
            let guard = self.proxy_client.read();
            if let Some((cached_key, client)) = guard.as_ref() {
                if cached_key == &key {
                    return Ok(client.clone());
                }
            }
        }
        let client = Self::build_client(Some(p))?;
        let mut guard = self.proxy_client.write();
        *guard = Some((key, client.clone()));
        Ok(client)
    }

    pub fn register_source(
        self: &Arc<Self>,
        url: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        make_active: bool,
    ) -> String {
        let token = hash_url_token(&url);
        if make_active {
            *self.active_token.write() = Some(token.clone());
        }

        let seq = self.lru_seq.fetch_add(1, Ordering::Relaxed);
        let existing = {
            let guard = self.sessions.read();
            guard.get(&token).cloned()
        };

        if let Some(session) = existing {
            let is_failed = session.meta.read().as_ref().is_some_and(|m| m.failed);
            if !is_failed {
                session.last_used.store(seq, Ordering::Relaxed);
                if make_active {
                    let s = Arc::clone(&session);
                    let me = Arc::clone(self);
                    tauri::async_runtime::spawn(async move {
                        let _ = me.ensure_initialized(&s, true).await;
                    });
                }
                return format!("http://lxaudio.localhost/track/{token}");
            }
            session.evicted.store(true, Ordering::Relaxed);
            self.sessions.write().remove(&token);
        }

        let header_map = build_upstream_headers(&url, headers.as_ref());
        let session = Arc::new(TrackSession {
            token: token.clone(),
            url,
            proxy,
            working_headers: RwLock::new(header_map),
            file_path: self.cache_dir.join(format!("{token}.bin")),
            file: Mutex::new(None),
            file_created: AtomicBool::new(false),
            meta: RwLock::new(None),
            init_lock: tokio::sync::Mutex::new(()),
            chunks: Mutex::new(Vec::new()),
            completed_stream: AtomicBool::new(false),
            notify: Arc::new(Notify::new()),
            priority_chunk: AtomicUsize::new(0),
            seek_epoch: AtomicU64::new(0),
            active_workers: AtomicUsize::new(0),
            last_used: AtomicU64::new(seq),
            evicted: AtomicBool::new(false),
        });

        {
            let mut guard = self.sessions.write();
            guard.insert(token.clone(), Arc::clone(&session));
        }
        self.evict_lru_if_needed(&token);

        let me = Arc::clone(self);
        let s = Arc::clone(&session);
        tauri::async_runtime::spawn(async move {
            let _ = me.ensure_initialized(&s, make_active).await;
        });

        format!("http://lxaudio.localhost/track/{token}")
    }

    pub async fn prefetch_source(
        self: &Arc<Self>,
        url: String,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
    ) -> bool {
        let _ = self.register_source(url.clone(), proxy, headers, false);
        let token = hash_url_token(&url);
        let session = self.sessions.read().get(&token).cloned();
        let Some(s) = session else { return false };
        match self.ensure_initialized(&s, false).await {
            Ok(meta) => !meta.failed,
            Err(_) => false,
        }
    }

    fn evict_lru_if_needed(&self, keep_token: &str) {
        // Keep activation stable until eviction finishes, not just while choosing candidates.
        let active_tok = self.active_token.read();
        let mut candidates: Vec<(String, u64, u64)> = Vec::new();
        let mut total_bytes: u64 = 0;

        {
            let guard = self.sessions.read();
            for (tok, sess) in guard.iter() {
                let len = sess
                    .meta
                    .read()
                    .as_ref()
                    .and_then(|m| m.total_len)
                    .unwrap_or(0);
                total_bytes = total_bytes.saturating_add(len);
                if tok != keep_token && active_tok.as_deref() != Some(tok.as_str()) {
                    candidates.push((tok.clone(), sess.last_used.load(Ordering::Relaxed), len));
                }
            }
            if guard.len() <= MAX_CACHE_SESSIONS && total_bytes <= MAX_CACHE_BYTES {
                return;
            }
        }

        candidates.sort_by_key(|c| c.1);
        let mut guard = self.sessions.write();
        let mut count = guard.len();
        for (tok, _, len) in candidates {
            if count <= MAX_CACHE_SESSIONS && total_bytes <= MAX_CACHE_BYTES {
                break;
            }
            if let Some(removed) = guard.remove(&tok) {
                removed.evicted.store(true, Ordering::Relaxed);
                count = count.saturating_sub(1);
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }

    async fn ensure_initialized(
        self: &Arc<Self>,
        session: &Arc<TrackSession>,
        start_bg_workers: bool,
    ) -> Result<TrackMeta, String> {
        if let Some(m) = session.meta.read().clone() {
            if m.failed {
                return Err("source unavailable".to_string());
            }
            if start_bg_workers && m.accept_ranges {
                self.maybe_spawn_workers(session);
            }
            return Ok(m);
        }

        let _guard = session.init_lock.lock().await;
        if let Some(m) = session.meta.read().clone() {
            if m.failed {
                return Err("source unavailable".to_string());
            }
            if start_bg_workers && m.accept_ranges {
                self.maybe_spawn_workers(session);
            }
            return Ok(m);
        }

        let client = self.client_for_proxy(session.proxy.as_ref())?;
        let base_headers = session.working_headers.read().clone();
        let mut req_headers = base_headers.clone();
        req_headers.insert(RANGE, HeaderValue::from_static("bytes=0-262143"));

        let mut resp = match client.get(&session.url).headers(req_headers).send().await {
            Ok(r) => r,
            Err(e) => {
                self.mark_failed(session);
                return Err(format!("connect err: {e}"));
            }
        };

        let mut status = resp.status();
        // Fallback 1: if upstream rejects Range header (400/403/405/416/501), retry plain GET
        if matches!(
            status,
            StatusCode::BAD_REQUEST
                | StatusCode::FORBIDDEN
                | StatusCode::METHOD_NOT_ALLOWED
                | StatusCode::RANGE_NOT_SATISFIABLE
                | StatusCode::NOT_IMPLEMENTED
        ) {
            if let Ok(r) = client.get(&session.url).headers(base_headers.clone()).send().await {
                resp = r;
                status = resp.status();
            }
        }

        // Fallback 2: if CDN still returns 403 and Referer was set, retry without Referer
        if status == StatusCode::FORBIDDEN && base_headers.contains_key(REFERER) {
            let mut no_ref = base_headers.clone();
            no_ref.remove(REFERER);
            if let Ok(r) = client.get(&session.url).headers(no_ref.clone()).send().await {
                if r.status().is_success() {
                    *session.working_headers.write() = no_ref;
                    resp = r;
                    status = resp.status();
                }
            }
        }

        if !status.is_success() {
            self.mark_failed(session);
            return Err(format!("upstream status {status}"));
        }

        let header_ct = resp
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        if header_ct.contains("text/html") || header_ct.contains("application/json") {
            self.mark_failed(session);
            return Err(format!("unexpected content-type: {header_ct}"));
        }

        if status == StatusCode::PARTIAL_CONTENT {
            let content_range = resp
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            // On 206 Partial Content, Content-Length is the slice length, NEVER total file size!
            let total_len = parse_content_range_total(&content_range);
            let first_bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(e) => {
                    self.mark_failed(session);
                    return Err(format!("chunk0 read err: {e}"));
                }
            };
            if let Some(total) = total_len.filter(|&t| t > 0) {
                let mime = resolve_audio_mime(&header_ct, &session.url, &first_bytes);
                let num_chunks = total.max(1).div_ceil(CHUNK_SIZE) as usize;
                {
                    let mut chunks = session.chunks.lock();
                    chunks.resize(num_chunks, ChunkState::Empty);
                    if !first_bytes.is_empty() {
                        chunks[0] = ChunkState::Ready;
                    }
                }
                if !first_bytes.is_empty() {
                    if let Err(e) = write_file_chunk(session, 0, first_bytes.to_vec(), Some(total)).await {
                        self.mark_failed(session);
                        return Err(e);
                    }
                }
                let meta = TrackMeta {
                    total_len: Some(total),
                    content_type: mime,
                    accept_ranges: true,
                    failed: false,
                };
                *session.meta.write() = Some(meta.clone());
                session.notify.notify_waiters();
                if start_bg_workers && total > CHUNK_SIZE {
                    self.maybe_spawn_workers(session);
                }
                return Ok(meta);
            }

            // 206 had unknown total size (e.g. "bytes 0-262143/*"): fall back to full 200 OK GET
            let plain_headers = session.working_headers.read().clone();
            resp = match client.get(&session.url).headers(plain_headers).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    self.mark_failed(session);
                    return Err(format!("fallback GET status {}", r.status()));
                }
                Err(e) => {
                    self.mark_failed(session);
                    return Err(format!("fallback GET err: {e}"));
                }
            };
        }

        // Fallback: upstream returned 200 OK instead of 206 Partial Content.
        // Read first chunk to confirm mime/headers, expose meta immediately, and stream remainder in background.
        let total_len = resp.content_length();
        let mut first_buf = Vec::with_capacity(CHUNK_SIZE as usize);
        while first_buf.len() < CHUNK_SIZE as usize {
            match resp.chunk().await {
                Ok(Some(piece)) => first_buf.extend_from_slice(&piece),
                Ok(None) => {
                    session.completed_stream.store(true, Ordering::Relaxed);
                    break;
                }
                Err(e) => {
                    self.mark_failed(session);
                    return Err(format!("stream read err: {e}"));
                }
            }
        }

        let mime = resolve_audio_mime(&header_ct, &session.url, &first_buf);
        let finished = session.completed_stream.load(Ordering::Relaxed);
        let known_total = if finished {
            Some(first_buf.len() as u64)
        } else {
            total_len
        };
        let chunk_cnt = first_buf.len().max(1).div_ceil(CHUNK_SIZE as usize);
        let init_chunk_count = known_total
            .map(|t| t.max(1).div_ceil(CHUNK_SIZE) as usize)
            .unwrap_or(chunk_cnt);

        {
            let mut chunks = session.chunks.lock();
            chunks.resize(init_chunk_count.max(chunk_cnt), ChunkState::Empty);
            for (i, ch) in first_buf.chunks(CHUNK_SIZE as usize).enumerate() {
                if !ch.is_empty() {
                    chunks[i] = ChunkState::Ready;
                }
            }
        }

        if !first_buf.is_empty() {
            if let Err(e) = write_file_chunk(session, 0, first_buf.clone(), known_total).await {
                self.mark_failed(session);
                return Err(e);
            }
        }

        let meta = TrackMeta {
            total_len: known_total,
            content_type: mime.clone(),
            accept_ranges: false,
            failed: false,
        };
        *session.meta.write() = Some(meta.clone());
        session.notify.notify_waiters();

        if !finished {
            let me = Arc::clone(self);
            let s_bg = Arc::clone(session);
            let mut offset = first_buf.len() as u64;
            tauri::async_runtime::spawn(async move {
                let mut acc = Vec::with_capacity(CHUNK_SIZE as usize);
                let mut stream_ok = true;
                loop {
                    match resp.chunk().await {
                        Ok(Some(piece)) => {
                            if s_bg.evicted.load(Ordering::Relaxed) {
                                return;
                            }
                            acc.extend_from_slice(&piece);
                            while acc.len() >= CHUNK_SIZE as usize {
                                let chunk_data: Vec<u8> = acc.drain(..CHUNK_SIZE as usize).collect();
                                let chunk_idx = (offset / CHUNK_SIZE) as usize;
                                if write_file_chunk(&s_bg, offset, chunk_data, None).await.is_ok() {
                                    let mut cs = s_bg.chunks.lock();
                                    if cs.len() <= chunk_idx {
                                        cs.resize(chunk_idx + 1, ChunkState::Empty);
                                    }
                                    cs[chunk_idx] = ChunkState::Ready;
                                    s_bg.notify.notify_waiters();
                                }
                                offset += CHUNK_SIZE;
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            eprintln!("[audio_proxy] 200 OK stream error at {offset}: {e}");
                            stream_ok = false;
                            break;
                        }
                    }
                }
                if s_bg.evicted.load(Ordering::Relaxed) {
                    return;
                }
                if !stream_ok {
                    me.mark_failed(&s_bg);
                    return;
                }
                if !acc.is_empty() {
                    let chunk_idx = (offset / CHUNK_SIZE) as usize;
                    let len = acc.len() as u64;
                    if write_file_chunk(&s_bg, offset, acc, None).await.is_ok() {
                        let mut cs = s_bg.chunks.lock();
                        if cs.len() <= chunk_idx {
                            cs.resize(chunk_idx + 1, ChunkState::Empty);
                        }
                        cs[chunk_idx] = ChunkState::Ready;
                    }
                    offset += len;
                }
                if let Some(m) = s_bg.meta.write().as_mut() {
                    if m.total_len.is_none() {
                        m.total_len = Some(offset);
                    }
                }
                *s_bg.file.lock() = None;
                s_bg.completed_stream.store(true, Ordering::Relaxed);
                s_bg.notify.notify_waiters();
            });
        } else {
            *session.file.lock() = None;
        }

        Ok(meta)
    }

    fn mark_failed(&self, session: &Arc<TrackSession>) {
        *session.meta.write() = Some(TrackMeta {
            total_len: None,
            content_type: "audio/mpeg".to_string(),
            accept_ranges: false,
            failed: true,
        });
        session.notify.notify_waiters();
    }

    fn maybe_spawn_workers(self: &Arc<Self>, session: &Arc<TrackSession>) {
        let Some(total) = session.meta.read().as_ref().and_then(|m| m.total_len) else {
            return;
        };
        let total_chunks = total.max(1).div_ceil(CHUNK_SIZE) as usize;
        if total_chunks <= 1 {
            return;
        }
        while session.active_workers.load(Ordering::Acquire) < PREFETCH_WORKERS {
            let cur = session.active_workers.load(Ordering::Acquire);
            if session
                .active_workers
                .compare_exchange(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            let me = Arc::clone(self);
            let s = Arc::clone(session);
            tauri::async_runtime::spawn(async move {
                me.prefetch_worker_loop(s, total, total_chunks).await;
            });
        }
    }

    async fn prefetch_worker_loop(
        self: Arc<Self>,
        session: Arc<TrackSession>,
        total: u64,
        total_chunks: usize,
    ) {
        struct Guard<'a>(&'a AtomicUsize);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let _guard = Guard(&session.active_workers);

        loop {
            if session.evicted.load(Ordering::Relaxed) {
                break;
            }
            if self.active_token.read().as_deref() != Some(session.token.as_str()) {
                break;
            }
            let next_chunk = {
                let start = session.priority_chunk.load(Ordering::Relaxed).min(total_chunks);
                let mut chunks = session.chunks.lock();
                let mut chosen = None;
                for idx in start..total_chunks {
                    if chunks.get(idx).copied() == Some(ChunkState::Empty) {
                        chunks[idx] = ChunkState::Downloading;
                        chosen = Some(idx);
                        break;
                    }
                }
                if chosen.is_none() {
                    for idx in 0..start {
                        if chunks.get(idx).copied() == Some(ChunkState::Empty) {
                            chunks[idx] = ChunkState::Downloading;
                            chosen = Some(idx);
                            break;
                        }
                    }
                }
                chosen
            };

            let Some(idx) = next_chunk else {
                break;
            };

            if self.download_chunk(&session, idx, total).await.is_err() {
                let mut chunks = session.chunks.lock();
                if chunks.get(idx).copied() == Some(ChunkState::Downloading) {
                    chunks[idx] = ChunkState::Empty;
                }
                session.notify.notify_waiters();
                break;
            }
        }
    }

    async fn download_chunk(
        &self,
        session: &Arc<TrackSession>,
        chunk_idx: usize,
        total: u64,
    ) -> Result<(), String> {
        let start = (chunk_idx as u64) * CHUNK_SIZE;
        if start >= total {
            return Ok(());
        }
        let end = (start + CHUNK_SIZE - 1).min(total - 1);
        let expected = (end - start + 1) as usize;
        let client = self.client_for_proxy(session.proxy.as_ref())?;
        let base_headers = session.working_headers.read().clone();

        let mut last_err = String::new();
        for attempt in 0..3 {
            if session.evicted.load(Ordering::Relaxed) {
                return Err("session evicted".to_string());
            }
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(120 * attempt as u64)).await;
            }
            let mut headers = base_headers.clone();
            headers.insert(
                RANGE,
                HeaderValue::from_str(&format!("bytes={start}-{end}")).map_err(|e| e.to_string())?,
            );
            let mut resp = match client.get(&session.url).headers(headers).send().await {
                Ok(r) => r,
                Err(e) => {
                    last_err = format!("chunk {chunk_idx} err: {e}");
                    continue;
                }
            };
            let status = resp.status();
            if status != StatusCode::PARTIAL_CONTENT && !(start == 0 && status == StatusCode::OK) {
                last_err = format!("chunk {chunk_idx} status {status}");
                continue;
            }

            let mut buf = Vec::with_capacity(expected);
            let mut chunk_err = None;
            while buf.len() < expected {
                match resp.chunk().await {
                    Ok(Some(piece)) => {
                        let need = expected - buf.len();
                        buf.extend_from_slice(&piece[..piece.len().min(need)]);
                    }
                    Ok(None) => break,
                    Err(e) => {
                        chunk_err = Some(format!("chunk {chunk_idx} body err: {e}"));
                        break;
                    }
                }
            }
            if let Some(err) = chunk_err {
                last_err = err;
                continue;
            }
            if buf.len() < expected {
                last_err = format!("short chunk {chunk_idx}: {} < {expected}", buf.len());
                continue;
            }

            write_file_chunk(session, start, buf, Some(total)).await?;
            {
                let mut chunks = session.chunks.lock();
                if chunk_idx < chunks.len() {
                    chunks[chunk_idx] = ChunkState::Ready;
                }
            }
            session.notify.notify_waiters();
            return Ok(());
        }
        Err(last_err)
    }

    async fn ensure_chunk_range_ready(
        self: &Arc<Self>,
        session: &Arc<TrackSession>,
        start: u64,
        end: u64,
        total: u64,
        update_priority: bool,
    ) -> Result<(), String> {
        let first_chunk = (start / CHUNK_SIZE) as usize;
        let last_chunk = (end / CHUNK_SIZE) as usize;

        // Analysis may seek within the playing track without redirecting its prefetch.
        if update_priority {
            let prev_pri = session.priority_chunk.load(Ordering::Relaxed);
            if first_chunk < prev_pri || first_chunk > prev_pri + 2 {
                session.priority_chunk.store(first_chunk, Ordering::Relaxed);
                session.seek_epoch.fetch_add(1, Ordering::Relaxed);
            } else if last_chunk + 1 > prev_pri {
                session.priority_chunk.store(last_chunk + 1, Ordering::Relaxed);
            }
        }

        let supports_ranges = session.meta.read().as_ref().is_some_and(|m| m.accept_ranges);

        if supports_ranges {
            // Kick urgent fetches for missing chunks in the requested window right away
            for idx in first_chunk..=last_chunk {
                let need_urgent = {
                    let mut chunks = session.chunks.lock();
                    if chunks.get(idx).copied() == Some(ChunkState::Empty) {
                        chunks[idx] = ChunkState::Downloading;
                        true
                    } else {
                        false
                    }
                };
                if need_urgent {
                    let me = Arc::clone(self);
                    let s = Arc::clone(session);
                    tauri::async_runtime::spawn(async move {
                        if me.download_chunk(&s, idx, total).await.is_err() {
                            let mut chunks = s.chunks.lock();
                            if chunks.get(idx).copied() == Some(ChunkState::Downloading) {
                                chunks[idx] = ChunkState::Empty;
                            }
                            s.notify.notify_waiters();
                        }
                    });
                }
            }

            if update_priority {
                self.maybe_spawn_workers(session);
            }
        }

        // Progress-resetting 15s inactivity timeout (capped at 90s total wait)
        let hard_deadline = tokio::time::Instant::now() + Duration::from_secs(90);
        let mut last_ready_count = 0usize;
        let mut idle_deadline = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            if session.evicted.load(Ordering::Relaxed) {
                return Err("stream canceled".to_string());
            }
            let notified = session.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let (all_ready, ready_count) = {
                if session.meta.read().as_ref().is_some_and(|m| m.failed) {
                    return Err("stream failed".to_string());
                }
                let chunks = session.chunks.lock();
                let ready = chunks.iter().filter(|&&c| c == ChunkState::Ready).count();
                let ok = (first_chunk..=last_chunk)
                    .all(|idx| chunks.get(idx).copied() == Some(ChunkState::Ready));
                (ok, ready)
            };
            if all_ready {
                return Ok(());
            }
            if ready_count > last_ready_count {
                last_ready_count = ready_count;
                idle_deadline = (tokio::time::Instant::now() + Duration::from_secs(15)).min(hard_deadline);
            }

            if tokio::time::timeout_at(idle_deadline.min(hard_deadline), notified).await.is_err() {
                return Err("chunk wait timeout".to_string());
            }
        }
    }

    pub async fn open_session(
        self: &Arc<Self>,
        src: &str,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
    ) -> Result<(Arc<TrackSession>, TrackMeta), String> {
        self.open_session_with_mode(src, proxy, headers, true).await
    }

    /// Open or reuse a cache session without taking ownership of playback prefetch.
    pub async fn open_session_background(
        self: &Arc<Self>,
        src: &str,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
    ) -> Result<(Arc<TrackSession>, TrackMeta), String> {
        self.open_session_with_mode(src, proxy, headers, false).await
    }

    async fn open_session_with_mode(
        self: &Arc<Self>,
        src: &str,
        proxy: Option<ProxyConfig>,
        headers: Option<HashMap<String, String>>,
        is_foreground: bool,
    ) -> Result<(Arc<TrackSession>, TrackMeta), String> {
        let token = if let Some(rest) = src.strip_prefix("http://lxaudio.localhost/track/") {
            rest.trim_end_matches('/').to_string()
        } else {
            let registered = self.register_source(src.to_string(), proxy, headers, is_foreground);
            registered
                .strip_prefix("http://lxaudio.localhost/track/")
                .unwrap_or("")
                .trim_end_matches('/')
                .to_string()
        };
        let session = self
            .sessions
            .read()
            .get(&token)
            .cloned()
            .ok_or_else(|| "audio proxy session not found".to_string())?;
        session
            .last_used
            .store(self.lru_seq.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
        if is_foreground {
            *self.active_token.write() = Some(session.token.clone());
        }
        let meta = self.ensure_initialized(&session, is_foreground).await?;
        Ok((session, meta))
    }

    pub async fn read_session_range(
        self: &Arc<Self>,
        session: &Arc<TrackSession>,
        offset: u64,
        len: usize,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        self.read_session_range_with_priority(session, offset, len, cancel, true)
            .await
    }

    /// Fetch only the requested range, preserving playback's priority and workers.
    pub async fn read_session_range_background(
        self: &Arc<Self>,
        session: &Arc<TrackSession>,
        offset: u64,
        len: usize,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        self.read_session_range_with_priority(session, offset, len, cancel, false)
            .await
    }

    async fn read_session_range_with_priority(
        self: &Arc<Self>,
        session: &Arc<TrackSession>,
        offset: u64,
        len: usize,
        cancel: &AtomicBool,
        update_priority: bool,
    ) -> Result<Vec<u8>, String> {
        if len == 0 {
            return Ok(Vec::new());
        }
        if cancel.load(Ordering::Relaxed) || session.evicted.load(Ordering::Relaxed) {
            return Err("stream canceled".to_string());
        }
        let known_total = session.meta.read().as_ref().and_then(|m| m.total_len);
        if let Some(total) = known_total {
            if offset >= total {
                return Ok(Vec::new());
            }
            let end = offset.saturating_add(len as u64 - 1).min(total - 1);
            self.ensure_chunk_range_ready(session, offset, end, total, update_priority)
                .await?;
            if cancel.load(Ordering::Relaxed) {
                return Err("stream canceled".to_string());
            }
            return read_file_slice(session, offset, end).await;
        }

        // Streaming 200 OK without known total_len: wait with progress-resetting inactivity timeout
        let end = offset.saturating_add((len.min(CHUNK_SIZE as usize)) as u64 - 1);
        let needed_chunk = (end / CHUNK_SIZE) as usize;
        let hard_deadline = tokio::time::Instant::now() + Duration::from_secs(90);
        let mut last_ready_count = 0usize;
        let mut idle_deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        loop {
            if cancel.load(Ordering::Relaxed) || session.evicted.load(Ordering::Relaxed) {
                return Err("stream canceled".to_string());
            }
            let notified = session.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            let (ready, total_opt, failed, completed, ready_count) = {
                let meta_g = session.meta.read();
                let total_opt = meta_g.as_ref().and_then(|m| m.total_len);
                let failed = meta_g.as_ref().is_some_and(|m| m.failed);
                let chunks = session.chunks.lock();
                let rc = chunks.iter().filter(|&&c| c == ChunkState::Ready).count();
                let ready = chunks.get(needed_chunk).copied() == Some(ChunkState::Ready);
                let completed = session.completed_stream.load(Ordering::Relaxed);
                (ready, total_opt, failed, completed, rc)
            };
            if failed {
                return Err("stream failed".to_string());
            }
            if let Some(total) = total_opt {
                if offset >= total {
                    return Ok(Vec::new());
                }
                let actual_end = end.min(total - 1);
                if ready || completed {
                    return read_file_slice(session, offset, actual_end).await;
                }
            } else if ready || completed {
                return read_file_slice(session, offset, end).await;
            }
            if ready_count > last_ready_count {
                last_ready_count = ready_count;
                idle_deadline = (tokio::time::Instant::now() + Duration::from_secs(20)).min(hard_deadline);
            }
            if tokio::time::timeout_at(idle_deadline.min(hard_deadline), notified).await.is_err() {
                return Err("stream wait timeout".to_string());
            }
        }
    }

    pub async fn handle_protocol_request(
        self: &Arc<Self>,
        req: Request<Vec<u8>>,
    ) -> Response<Cow<'static, [u8]>> {
        if req.method() == tauri::http::Method::OPTIONS {
            return cors_builder(StatusCode::NO_CONTENT)
                .header("Access-Control-Max-Age", "86400")
                .body(Cow::Borrowed(&[][..]))
                .unwrap();
        }

        let path = req.uri().path();
        let token = path
            .trim_start_matches('/')
            .strip_prefix("track/")
            .unwrap_or("")
            .trim_end_matches('/');

        let session = {
            let guard = self.sessions.read();
            guard.get(token).cloned()
        };
        let Some(session) = session else {
            return cors_builder(StatusCode::NOT_FOUND)
                .body(Cow::Borrowed(&b"track not found"[..]))
                .unwrap();
        };
        session
            .last_used
            .store(self.lru_seq.fetch_add(1, Ordering::Relaxed), Ordering::Relaxed);
        *self.active_token.write() = Some(session.token.clone());

        let meta = match self.ensure_initialized(&session, true).await {
            Ok(m) => m,
            Err(e) => {
                return cors_builder(StatusCode::BAD_GATEWAY)
                    .body(Cow::Owned(e.into_bytes()))
                    .unwrap();
            }
        };

        let Some(total) = meta.total_len else {
            return cors_builder(StatusCode::BAD_GATEWAY)
                .body(Cow::Borrowed(&b"missing content length"[..]))
                .unwrap();
        };

        if req.method() == tauri::http::Method::HEAD {
            return cors_builder(StatusCode::OK)
                .header(header::CONTENT_TYPE, &meta.content_type)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_LENGTH, total.to_string())
                .body(Cow::Borrowed(&[][..]))
                .unwrap();
        }

        let range_hdr = req
            .headers()
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok());

        if let Some(range_str) = range_hdr {
            let Some((start, req_end)) = parse_http_range(range_str, total) else {
                return cors_builder(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                    .body(Cow::Borrowed(&[][..]))
                    .unwrap();
            };

            let cap = if start == 0 && !range_has_explicit_end(range_str) {
                FIRST_OPEN_RANGE_LEN
            } else {
                MAX_SERVE_RANGE_LEN
            };
            let end = start + (req_end - start).min(total - 1 - start).min(cap - 1);

            if let Err(e) = self
                .ensure_chunk_range_ready(&session, start, end, total, true)
                .await
            {
                return cors_builder(StatusCode::BAD_GATEWAY)
                    .body(Cow::Owned(e.into_bytes()))
                    .unwrap();
            }

            match read_file_slice(&session, start, end).await {
                Ok(buf) => {
                    let actual_end = start + (buf.len() as u64).saturating_sub(1);
                    return cors_builder(StatusCode::PARTIAL_CONTENT)
                        .header(header::CONTENT_TYPE, &meta.content_type)
                        .header(header::ACCEPT_RANGES, "bytes")
                        .header(
                            header::CONTENT_RANGE,
                            format!("bytes {start}-{actual_end}/{total}"),
                        )
                        .header(header::CONTENT_LENGTH, buf.len().to_string())
                        .header(header::CACHE_CONTROL, "no-store")
                        .body(Cow::Owned(buf))
                        .unwrap();
                }
                Err(e) => {
                    return cors_builder(StatusCode::INTERNAL_SERVER_ERROR)
                        .body(Cow::Owned(e.into_bytes()))
                        .unwrap();
                }
            }
        }

        // Non-Range GET fallback: serve initial window (<= 512 KiB) or full tiny file
        let end = (total - 1).min(MAX_SERVE_RANGE_LEN - 1);
        if total <= MAX_SERVE_RANGE_LEN {
            if let Err(e) = self.ensure_chunk_range_ready(&session, 0, end, total, true).await {
                return cors_builder(StatusCode::BAD_GATEWAY)
                    .body(Cow::Owned(e.into_bytes()))
                    .unwrap();
            }
            match read_file_slice(&session, 0, end).await {
                Ok(buf) => {
                    return cors_builder(StatusCode::OK)
                        .header(header::CONTENT_TYPE, &meta.content_type)
                        .header(header::ACCEPT_RANGES, "bytes")
                        .header(header::CONTENT_LENGTH, buf.len().to_string())
                        .header(header::CACHE_CONTROL, "no-store")
                        .body(Cow::Owned(buf))
                        .unwrap();
                }
                Err(e) => {
                    return cors_builder(StatusCode::INTERNAL_SERVER_ERROR)
                        .body(Cow::Owned(e.into_bytes()))
                        .unwrap();
                }
            }
        }

        // For larger files when caller omits Range: serve 200 OK only once cached (bounded <= 32 MiB) or 206 hint
        let first_end = FIRST_OPEN_RANGE_LEN.min(total) - 1;
        if let Err(e) = self
            .ensure_chunk_range_ready(&session, 0, first_end, total, true)
            .await
        {
            return cors_builder(StatusCode::BAD_GATEWAY)
                .body(Cow::Owned(e.into_bytes()))
                .unwrap();
        }
        match read_file_slice(&session, 0, first_end).await {
            Ok(buf) => {
                let actual_end = (buf.len() as u64).saturating_sub(1);
                cors_builder(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, &meta.content_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes 0-{actual_end}/{total}"),
                    )
                    .header(header::CONTENT_LENGTH, buf.len().to_string())
                    .header(header::CACHE_CONTROL, "no-store")
                    .body(Cow::Owned(buf))
                    .unwrap()
            }
            Err(e) => cors_builder(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Cow::Owned(e.into_bytes()))
                .unwrap(),
        }
    }
}

fn cors_builder(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header("Access-Control-Allow-Origin", "*")
        .header("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")
        .header("Access-Control-Allow-Headers", "Range, Origin, Accept")
        .header(
            "Access-Control-Expose-Headers",
            "Content-Range, Content-Length, Accept-Ranges, Content-Type",
        )
}

fn ensure_session_rw_file<'a>(
    guard: &'a mut Option<File>,
    session: &TrackSession,
    prealloc_len: Option<u64>,
) -> Result<&'a mut File, String> {
    if guard.is_none() {
        let should_truncate = !session.file_created.swap(true, Ordering::AcqRel);
        let f = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(should_truncate)
            .open(&session.file_path)
            .map_err(|e| format!("open cache file failed: {e}"))?;
        if let Some(total) = prealloc_len {
            let _ = f.set_len(total);
        }
        *guard = Some(f);
    }
    Ok(guard.as_mut().unwrap())
}

async fn write_file_chunk(
    session: &Arc<TrackSession>,
    offset: u64,
    data: Vec<u8>,
    prealloc_len: Option<u64>,
) -> Result<(), String> {
    let s = Arc::clone(session);
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut guard = s.file.lock();
        let file = ensure_session_rw_file(&mut guard, &s, prealloc_len)?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("seek write err: {e}"))?;
        file.write_all(&data)
            .map_err(|e| format!("write err: {e}"))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("join write err: {e}"))?
}

async fn read_file_slice(
    session: &Arc<TrackSession>,
    start: u64,
    end: u64,
) -> Result<Vec<u8>, String> {
    let s = Arc::clone(session);
    let len = (end - start + 1) as usize;
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let mut guard = s.file.lock();
        let file = ensure_session_rw_file(&mut guard, &s, None)?;
        file.seek(SeekFrom::Start(start))
            .map_err(|e| format!("seek read err: {e}"))?;
        let mut buf = vec![0u8; len];
        let mut filled = 0;
        while filled < len {
            let n = file
                .read(&mut buf[filled..])
                .map_err(|e| format!("read err: {e}"))?;
            if n == 0 {
                buf.truncate(filled);
                break;
            }
            filled += n;
        }
        Ok(buf)
    })
    .await
    .map_err(|e| format!("join read err: {e}"))?
}

fn hash_url_token(url: &str) -> String {
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h1);
    let a = h1.finish();
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    0x9E37_79B9_7F4A_7C15u64.hash(&mut h2);
    url.hash(&mut h2);
    let b = h2.finish();
    format!("{a:016x}{b:016x}")
}

fn build_upstream_headers(url: &str, custom: Option<&HashMap<String, String>>) -> HeaderMap {
    let mut map = HeaderMap::new();
    map.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_UA));
    map.insert(ACCEPT, HeaderValue::from_static("*/*"));
    map.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));

    if let Some(referer) = infer_referer(url) {
        if let Ok(hv) = HeaderValue::from_str(referer) {
            map.insert(REFERER, hv);
        }
    }

    if let Some(extra) = custom {
        for (k, v) in extra {
            if let (Ok(name), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                map.insert(name, val);
            }
        }
    }
    map
}

fn infer_referer(url: &str) -> Option<&'static str> {
    let lower = url.to_ascii_lowercase();
    if lower.contains("music.126.net") || lower.contains("music.163.com") {
        Some("https://music.163.com/")
    } else if lower.contains("qq.com") || lower.contains("gtimg.cn") {
        Some("https://y.qq.com/")
    } else if lower.contains("kugou.com") {
        Some("https://www.kugou.com/")
    } else if lower.contains("kuwo.cn") {
        Some("https://www.kuwo.cn/")
    } else {
        None
    }
}

fn parse_content_range_total(header_val: &str) -> Option<u64> {
    let (_, total_str) = header_val.rsplit_once('/')?;
    let t = total_str.trim();
    if t == "*" {
        return None;
    }
    t.parse::<u64>().ok()
}

fn range_has_explicit_end(range_hdr: &str) -> bool {
    let Some(spec) = range_hdr.trim().strip_prefix("bytes=") else {
        return false;
    };
    let first = spec.split(',').next().unwrap_or("");
    if let Some((_, end_part)) = first.split_once('-') {
        !end_part.trim().is_empty()
    } else {
        false
    }
}

fn parse_http_range(range_hdr: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = range_hdr.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    let start_s = start_s.trim();
    let end_s = end_s.trim();
    if start_s.is_empty() {
        let suffix = end_s.parse::<u64>().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        return Some((start, total - 1));
    }
    let start = start_s.parse::<u64>().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        let e = end_s.parse::<u64>().ok()?;
        if e < start {
            return None;
        }
        e.min(total - 1)
    };
    Some((start, end))
}

fn is_adts_sync(b: &[u8]) -> bool {
    // ADTS syncword: 0xFFFx with layer bits (bits 1..=2 of b[1]) == 0
    b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xF6) == 0xF0
}

fn is_mp3_sync(b: &[u8]) -> bool {
    // MPEG audio frame sync: 11 bits set, version != 01, layer != 00
    b.len() >= 2
        && b[0] == 0xFF
        && (b[1] & 0xE0) == 0xE0
        && (b[1] & 0x18) != 0x08
        && (b[1] & 0x06) != 0x00
}

fn sniff_magic_mime(head: &[u8], lower_path: &str) -> Option<&'static str> {
    if head.starts_with(b"fLaC") {
        return Some("audio/flac");
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return Some("audio/mp4");
    }
    if head.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if head.starts_with(b"RIFF") {
        return Some("audio/wav");
    }
    if head.starts_with(b"FORM") {
        return Some("audio/aiff");
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return if lower_path.ends_with(".mkv") || lower_path.ends_with(".mka") {
            Some("audio/x-matroska")
        } else {
            Some("audio/webm")
        };
    }
    if head.starts_with(&[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11]) {
        return Some("audio/x-ms-wma");
    }
    if is_adts_sync(head) {
        return Some("audio/aac");
    }
    if is_mp3_sync(head) {
        return Some("audio/mpeg");
    }
    if head.starts_with(b"ID3") && head.len() >= 10 {
        let tag_size = (((head[6] & 0x7F) as usize) << 21)
            | (((head[7] & 0x7F) as usize) << 14)
            | (((head[8] & 0x7F) as usize) << 7)
            | ((head[9] & 0x7F) as usize);
        let payload_off = 10 + tag_size;
        if payload_off + 2 <= head.len() {
            if is_adts_sync(&head[payload_off..]) {
                return Some("audio/aac");
            }
            if is_mp3_sync(&head[payload_off..]) {
                return Some("audio/mpeg");
            }
        }
        return if lower_path.ends_with(".aac") {
            Some("audio/aac")
        } else {
            Some("audio/mpeg")
        };
    }
    None
}

fn resolve_audio_mime(header_ct: &str, url: &str, head: &[u8]) -> String {
    let lower_path = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if let Some(sniffed) = sniff_magic_mime(head, &lower_path) {
        return sniffed.to_string();
    }
    if header_ct.starts_with("audio/") || header_ct == "application/ogg" {
        return header_ct.to_string();
    }
    if lower_path.ends_with(".flac") {
        "audio/flac".to_string()
    } else if lower_path.ends_with(".m4a") || lower_path.ends_with(".mp4") {
        "audio/mp4".to_string()
    } else if lower_path.ends_with(".ogg") || lower_path.ends_with(".opus") {
        "audio/ogg".to_string()
    } else if lower_path.ends_with(".wav") {
        "audio/wav".to_string()
    } else if lower_path.ends_with(".aac") {
        "audio/aac".to_string()
    } else if lower_path.ends_with(".webm") {
        "audio/webm".to_string()
    } else if lower_path.ends_with(".mkv") || lower_path.ends_with(".mka") {
        "audio/x-matroska".to_string()
    } else if lower_path.ends_with(".wma") {
        "audio/x-ms-wma".to_string()
    } else if lower_path.ends_with(".aiff") || lower_path.ends_with(".aif") {
        "audio/aiff".to_string()
    } else {
        "audio/mpeg".to_string()
    }
}

#[tauri::command]
pub async fn audio_register_source(
    state: tauri::State<'_, Arc<AudioProxy>>,
    url: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
) -> Result<String, String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Ok(url);
    }
    Ok(state.register_source(url, proxy, headers, true))
}

#[tauri::command]
pub async fn audio_prefetch_source(
    state: tauri::State<'_, Arc<AudioProxy>>,
    url: String,
    proxy: Option<ProxyConfig>,
    headers: Option<HashMap<String, String>>,
) -> Result<bool, String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Ok(true);
    }
    Ok(state.prefetch_source(url, proxy, headers).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct TestCacheDir(PathBuf);

    impl Drop for TestCacheDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_proxy() -> (TestCacheDir, Arc<AudioProxy>) {
        let preferred = PathBuf::from("F:/DevCache/tmp");
        let root = if preferred.is_dir() { preferred } else { std::env::temp_dir() };
        let dir = TestCacheDir(root.join(format!(
            "lx_audio_proxy_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )));
        let mut proxy = AudioProxy::new(dir.0.clone());
        proxy.default_client = Client::builder().no_proxy().build().unwrap();
        (dir, Arc::new(proxy))
    }

    fn cached_test_session(proxy: &AudioProxy, url: &str, total: u64) -> Arc<TrackSession> {
        let token = hash_url_token(url);
        let session = Arc::new(TrackSession {
            token: token.clone(),
            url: url.to_string(),
            proxy: None,
            working_headers: RwLock::new(build_upstream_headers(url, None)),
            file_path: proxy.cache_dir.join(format!("{token}.bin")),
            file: Mutex::new(None),
            file_created: AtomicBool::new(false),
            meta: RwLock::new(Some(TrackMeta {
                total_len: Some(total),
                content_type: "audio/mpeg".to_string(),
                accept_ranges: true,
                failed: false,
            })),
            init_lock: tokio::sync::Mutex::new(()),
            chunks: Mutex::new(vec![ChunkState::Ready; total.div_ceil(CHUNK_SIZE) as usize]),
            completed_stream: AtomicBool::new(false),
            notify: Arc::new(Notify::new()),
            priority_chunk: AtomicUsize::new(0),
            seek_epoch: AtomicU64::new(0),
            active_workers: AtomicUsize::new(0),
            last_used: AtomicU64::new(proxy.lru_seq.fetch_add(1, Ordering::Relaxed)),
            evicted: AtomicBool::new(false),
        });
        proxy.sessions.write().insert(token, Arc::clone(&session));
        session
    }

    #[tokio::test]
    async fn background_reads_of_foreground_preserve_prefetch_priority() {
        let (_dir, proxy) = test_proxy();
        let total = 8 * CHUNK_SIZE;
        let foreground = cached_test_session(&proxy, "https://example.invalid/playing.mp3", total);
        *proxy.active_token.write() = Some(foreground.token.clone());
        foreground.priority_chunk.store(3, Ordering::Relaxed);
        foreground.seek_epoch.store(7, Ordering::Relaxed);
        let outro_offset = 7 * CHUNK_SIZE + 11;
        write_file_chunk(&foreground, 0, vec![0x11; 16], Some(total)).await.unwrap();
        write_file_chunk(&foreground, outro_offset, vec![0x77; 16], Some(total)).await.unwrap();

        for src in [
            foreground.url.clone(),
            format!("http://lxaudio.localhost/track/{}", foreground.token),
        ] {
            let (reused, _) = proxy.open_session_background(&src, None, None).await.unwrap();
            assert!(Arc::ptr_eq(&reused, &foreground));
            assert_eq!(proxy.active_token.read().as_deref(), Some(foreground.token.as_str()));
        }

        let cancel = AtomicBool::new(false);
        for (offset, byte) in [(0, 0x11), (outro_offset, 0x77)] {
            assert_eq!(
                proxy.read_session_range_background(&foreground, offset, 16, &cancel).await.unwrap(),
                vec![byte; 16]
            );
            assert_eq!(foreground.priority_chunk.load(Ordering::Relaxed), 3);
            assert_eq!(foreground.seek_epoch.load(Ordering::Relaxed), 7);
            assert_eq!(foreground.active_workers.load(Ordering::Acquire), 0);
            assert_eq!(proxy.active_token.read().as_deref(), Some(foreground.token.as_str()));
        }

        // Foreground reads still redirect prefetch after a seek, in either direction.
        proxy.read_session_range(&foreground, outro_offset, 16, &cancel).await.unwrap();
        assert_eq!(foreground.priority_chunk.load(Ordering::Relaxed), 7);
        assert_eq!(foreground.seek_epoch.load(Ordering::Relaxed), 8);
        proxy.read_session_range(&foreground, 0, 16, &cancel).await.unwrap();
        assert_eq!(foreground.priority_chunk.load(Ordering::Relaxed), 0);
        assert_eq!(foreground.seek_epoch.load(Ordering::Relaxed), 9);
    }

    #[tokio::test]
    async fn background_open_and_fetch_preserve_active_session_during_lru_eviction() {
        let (_dir, proxy) = test_proxy();
        let foreground = cached_test_session(&proxy, "https://example.invalid/playing.mp3", CHUNK_SIZE);
        *proxy.active_token.write() = Some(foreground.token.clone());
        foreground.priority_chunk.store(4, Ordering::Relaxed);
        let oldest_inactive = cached_test_session(&proxy, "https://example.invalid/old.mp3", CHUNK_SIZE);
        for index in 0..MAX_CACHE_SESSIONS - 2 {
            cached_test_session(&proxy, &format!("https://example.invalid/cached-{index}.mp3"), CHUNK_SIZE);
        }

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/analysis.mp3", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&requests);
        let total = 3 * CHUNK_SIZE;
        let server = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                        let mut buf = [0; 1024];
                        let len = stream.read(&mut buf).await.unwrap();
                        assert!(len > 0 && request.len() < 16 * 1024);
                        request.extend_from_slice(&buf[..len]);
                    }
                    let request = String::from_utf8(request).unwrap();
                    let range = request.lines().filter_map(|line| line.split_once(':'))
                        .find(|(name, _)| name.eq_ignore_ascii_case("range"))
                        .and_then(|(_, value)| parse_http_range(value.trim(), total))
                        .expect("range request");
                    seen.lock().push(range);
                    let (start, end) = range;
                    let body = vec![(start / CHUNK_SIZE + 1) as u8; (end - start + 1) as usize];
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/mpeg\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(head.as_bytes()).await.unwrap();
                    stream.write_all(&body).await.unwrap();
                });
            }
        });

        let (background, meta) = proxy.open_session_background(&url, None, None).await.unwrap();
        assert_eq!(meta.total_len, Some(total));
        assert!(meta.accept_ranges);
        assert_eq!(proxy.active_token.read().as_deref(), Some(foreground.token.as_str()));
        assert!(!foreground.evicted.load(Ordering::Relaxed));
        assert!(proxy.sessions.read().contains_key(&foreground.token));
        assert_eq!(proxy.sessions.read().len(), MAX_CACHE_SESSIONS);
        assert!(oldest_inactive.evicted.load(Ordering::Relaxed));
        assert!(!proxy.sessions.read().contains_key(&oldest_inactive.token));

        for src in [url, format!("http://lxaudio.localhost/track/{}", background.token)] {
            let (reused, _) = proxy.open_session_background(&src, None, None).await.unwrap();
            assert!(Arc::ptr_eq(&reused, &background));
        }
        background.priority_chunk.store(1, Ordering::Relaxed);
        let bytes = tokio::time::timeout(
            Duration::from_secs(5),
            proxy.read_session_range_background(&background, 2 * CHUNK_SIZE + 10, 16, &AtomicBool::new(false)),
        ).await.unwrap().unwrap();
        assert_eq!(bytes, vec![3; 16]);
        assert_eq!(background.priority_chunk.load(Ordering::Relaxed), 1);
        assert_eq!(background.seek_epoch.load(Ordering::Relaxed), 0);
        assert_eq!(background.active_workers.load(Ordering::Acquire), 0);
        assert!(background.chunks.lock()[1] == ChunkState::Empty);
        assert_eq!(requests.lock().as_slice(), &[(0, CHUNK_SIZE - 1), (2 * CHUNK_SIZE, total - 1)]);
        assert_eq!(proxy.active_token.read().as_deref(), Some(foreground.token.as_str()));
        assert_eq!(foreground.priority_chunk.load(Ordering::Relaxed), 4);
        assert!(!foreground.evicted.load(Ordering::Relaxed));
        server.abort();
    }

    #[test]
    fn parse_range_variants_work() {
        assert_eq!(parse_http_range("bytes=0-", 1000), Some((0, 999)));
        assert_eq!(parse_http_range("bytes=100-199", 1000), Some((100, 199)));
        assert_eq!(parse_http_range("bytes=500-5000", 1000), Some((500, 999)));
        assert_eq!(parse_http_range("bytes=-200", 1000), Some((800, 999)));
        assert_eq!(parse_http_range("bytes=1000-", 1000), None);
        assert!(range_has_explicit_end("bytes=0-100"));
        assert!(!range_has_explicit_end("bytes=0-"));
    }

    #[test]
    fn audio_mime_detection_sniffs_magic_bytes() {
        assert_eq!(resolve_audio_mime("application/octet-stream", "https://x/y", b"fLaC\x00"), "audio/flac");
        assert_eq!(resolve_audio_mime("binary/octet-stream", "https://x/y", b"ID3\x04\x00"), "audio/mpeg");
        assert_eq!(resolve_audio_mime("", "https://x/song.m4a?k=1", b""), "audio/mp4");
        assert_eq!(resolve_audio_mime("audio/mpeg", "https://x/y", b""), "audio/mpeg");
        // Magic bytes must override inaccurate CDN Content-Type headers
        assert_eq!(resolve_audio_mime("audio/mpeg", "https://x/track.mp3", b"\x00\x00\x00\x20ftypM4A "), "audio/mp4");
        assert_eq!(resolve_audio_mime("audio/mpeg", "https://x/track.mp3", b"fLaC\x00\x00\x00\x22"), "audio/flac");
        // ADTS AAC frame sync (0xFFF1) vs MP3 frame sync (0xFFFB)
        assert_eq!(resolve_audio_mime("audio/mpeg", "https://x/s", &[0xFF, 0xF1, 0x50, 0x80]), "audio/aac");
        assert_eq!(resolve_audio_mime("", "https://x/s", &[0xFF, 0xFB, 0x90, 0x00]), "audio/mpeg");
        assert_eq!(resolve_audio_mime("", "https://x/s.webm", &[0x1A, 0x45, 0xDF, 0xA3]), "audio/webm");
        assert_eq!(parse_content_range_total("bytes 0-262143/*"), None);
        assert_eq!(parse_content_range_total("bytes 0-262143/5242880"), Some(5242880));
    }
}
