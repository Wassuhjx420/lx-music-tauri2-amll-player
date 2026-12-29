use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, RANGE, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, watch, Notify};

use crate::http_bridge::{HttpBridge, ProxyConfig};
use crate::local_meta;

const DOWNLOAD_EVENT_NAME: &str = "download_task_event";
const USER_AGENT_VALUE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);
const REFRESH_URL_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REFRESH_TIMES: u32 = 2;
const MAX_COVER_BYTES: usize = 10 * 1024 * 1024;
const COVER_TIMEOUT: Duration = Duration::from_secs(15);
const CANCEL_WAIT_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStartRequest {
    pub id: String,
    pub url: String,
    pub save_path: String,
    pub file_path: String,
    #[serde(default)]
    pub skip_exist_file: bool,
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadWriteMetaRequest {
    pub file_path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub lyric: Option<String>,
    pub apic_url: Option<String>,
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
}

/// 通过 `app.emit_to("main", "download_task_event", ...)` 推送给前端
/// （仅在 `app.get_webview_window("main").is_some()` 时推送，避免托盘毁窗后报错）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTaskEvent {
    pub id: String,
    pub action: String, // "start" | "progress" | "complete" | "refreshUrl" | "error"
    pub data: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadOutcome {
    /// 完整下载并原子落盘。
    Completed,
    /// `skip_exist_file` 命中已存在且非空的目标文件。
    SkippedExisting,
    /// 被暂停 / 移除信号中断，`.part` 保留用于续传（是否删除由调用方决定）。
    Cancelled,
}

struct ActiveTask {
    cancel_tx: watch::Sender<bool>,
    url_tx: mpsc::UnboundedSender<String>,
    part_path: PathBuf,
    token: u64,
    done: Arc<Notify>,
}

pub struct DownloadManager {
    tasks: DashMap<String, ActiveTask>,
    /// 记录 id -> `.part` 路径，使得任务已暂停（不再在 tasks 中）时仍能删除残留分片。
    part_paths: DashMap<String, PathBuf>,
    next_token: AtomicU64,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            tasks: DashMap::new(),
            part_paths: DashMap::new(),
            next_token: AtomicU64::new(1),
        }
    }

    pub async fn start(self: Arc<Self>, req: DownloadStartRequest, client: Client, app: AppHandle) {
        let DownloadStartRequest {
            id,
            url,
            save_path,
            file_path,
            skip_exist_file,
            proxy: _,
        } = req;

        if !save_path.trim().is_empty() {
            let _ = tokio::fs::create_dir_all(&save_path).await;
        }

        let target = PathBuf::from(&file_path);
        let part_path = part_path_for(&target);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let token = self.next_token.fetch_add(1, Ordering::Relaxed);
        let done = Arc::new(Notify::new());

        let previous = self.tasks.insert(
            id.clone(),
            ActiveTask {
                cancel_tx,
                url_tx,
                part_path: part_path.clone(),
                token,
                done: Arc::clone(&done),
            },
        );
        self.part_paths.insert(id.clone(), part_path);

        // 同 id 旧任务：先发取消信号，等待其释放 `.part` 句柄后再启动新任务。
        if let Some(old) = previous {
            let _ = old.cancel_tx.send(true);
            let _ = tokio::time::timeout(CANCEL_WAIT_TIMEOUT, old.done.notified()).await;
        }

        let manager = Arc::clone(&self);
        tauri::async_runtime::spawn(async move {
            let app_for_emit = app;
            let emit_cb = move |evt: DownloadTaskEvent| {
                if app_for_emit.get_webview_window("main").is_some() {
                    let _ = app_for_emit.emit_to("main", DOWNLOAD_EVENT_NAME, evt);
                }
            };
            let outcome = download_file_stream(
                &client,
                &id,
                &url,
                &target,
                skip_exist_file,
                cancel_rx,
                url_rx,
                emit_cb,
            )
            .await;
            if matches!(
                outcome,
                Ok(DownloadOutcome::Completed) | Ok(DownloadOutcome::SkippedExisting)
            ) {
                manager.part_paths.remove(&id);
            }
            manager.tasks.remove_if(&id, |_, task| task.token == token);
            done.notify_one();
        });
    }

    pub fn pause(&self, id: &str) {
        if let Some(task) = self.tasks.get(id) {
            let _ = task.cancel_tx.send(true);
        }
    }

    pub async fn remove_task(&self, id: &str, remove_part: bool) {
        let active = self.tasks.get(id).map(|task| {
            (
                task.cancel_tx.clone(),
                task.part_path.clone(),
                Arc::clone(&task.done),
            )
        });
        if let Some((cancel_tx, part_path, done)) = active {
            let _ = cancel_tx.send(true);
            let _ = tokio::time::timeout(CANCEL_WAIT_TIMEOUT, done.notified()).await;
            if remove_part {
                let _ = remove_part_and_owner(&part_path).await;
                self.part_paths.remove(id);
            }
        } else if remove_part {
            if let Some((_, part_path)) = self.part_paths.remove(id) {
                let _ = remove_part_and_owner(&part_path).await;
            }
        }
    }

    pub fn update_url(&self, id: &str, url: String) -> Result<(), String> {
        let Some(task) = self.tasks.get(id) else {
            return Err(format!("未找到下载任务: {id}"));
        };
        task.url_tx
            .send(url)
            .map_err(|_| format!("下载任务已结束: {id}"))
    }
}

fn part_path_for(file_path: &Path) -> PathBuf {
    let mut os = file_path.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

fn part_owner_path_for(file_path: &Path) -> PathBuf {
    part_path_for(file_path).with_extension("part.owner")
}

async fn remove_part_and_owner(part_path: &Path) -> std::io::Result<()> {
    for path in [part_path.to_path_buf(), part_path.with_extension("part.owner")] {
        match tokio::fs::remove_file(path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

async fn prepare_part_resume(file_path: &Path, id: &str) -> std::io::Result<u64> {
    let part_path = part_path_for(file_path);
    let owner_path = part_owner_path_for(file_path);
    let offset = match tokio::fs::metadata(&part_path).await {
        Ok(meta) => match tokio::fs::read(&owner_path).await {
            Ok(owner) if owner != id.as_bytes() => {
                // Different qualities can share a target path, but never a partial body.
                remove_part_and_owner(&part_path).await?;
                0
            }
            Ok(_) => meta.len(),
            // Adopt legacy partials that predate owner markers.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => meta.len(),
            Err(e) => return Err(e),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e),
    };
    // Claim ownership before the request, including cancellation / URL-refresh waits.
    tokio::fs::write(&owner_path, id.as_bytes()).await?;
    Ok(offset)
}

fn parse_content_range_total(value: &str) -> Option<u64> {
    let (_, total_part) = value.split_once('/')?;
    let total = total_part.trim();
    if total == "*" {
        return None;
    }
    total.parse::<u64>().ok()
}

fn calc_progress(downloaded: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    let pct = (downloaded as f64 / total as f64) * 100.0;
    let clamped = pct.clamp(0.0, 99.9);
    (clamped * 100.0).round() / 100.0
}

fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec <= 0.0 {
        return "0 B/s".to_string();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes_per_sec >= MB {
        format!("{:.2} MB/s", bytes_per_sec / MB)
    } else if bytes_per_sec >= KB {
        format!("{:.0} KB/s", bytes_per_sec / KB)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

/// 等待取消信号（已取消时立即返回；发送端被丢弃也视为取消）。
async fn wait_cancelled(cancel_rx: &mut watch::Receiver<bool>) {
    let _ = cancel_rx.wait_for(|v| *v).await;
}

fn emit_error<F: Fn(DownloadTaskEvent)>(emit_cb: &F, id: &str, message: &str) {
    emit_cb(DownloadTaskEvent {
        id: id.to_string(),
        action: "error".to_string(),
        data: json!({ "message": message }),
    });
}

fn emit_progress<F: Fn(DownloadTaskEvent)>(
    emit_cb: &F,
    id: &str,
    downloaded: u64,
    total: u64,
    speed_bps: f64,
) {
    emit_cb(DownloadTaskEvent {
        id: id.to_string(),
        action: "progress".to_string(),
        data: json!({
            "total": total,
            "downloaded": downloaded,
            "progress": calc_progress(downloaded, total),
            "speed": format_speed(speed_bps),
            "writeQueue": 0,
        }),
    });
}

fn emit_null_action<F: Fn(DownloadTaskEvent)>(emit_cb: &F, id: &str, action: &str) {
    emit_cb(DownloadTaskEvent {
        id: id.to_string(),
        action: action.to_string(),
        data: Value::Null,
    });
}

/// 核心流式下载函数：不依赖 `AppHandle`，通过 `emit_cb` 上报事件，便于单元测试。
#[allow(clippy::too_many_arguments)]
pub async fn download_file_stream<F>(
    client: &Client,
    id: &str,
    url: &str,
    file_path: &Path,
    skip_exist_file: bool,
    mut cancel_rx: watch::Receiver<bool>,
    mut url_rx: mpsc::UnboundedReceiver<String>,
    emit_cb: F,
) -> Result<DownloadOutcome, String>
where
    F: Fn(DownloadTaskEvent) + Send + Sync + 'static,
{
    emit_null_action(&emit_cb, id, "start");

    let target = file_path.to_path_buf();
    let part_path = part_path_for(&target);

    if skip_exist_file {
        if let Ok(meta) = tokio::fs::metadata(&target).await {
            if meta.is_file() && meta.len() > 0 {
                emit_null_action(&emit_cb, id, "complete");
                return Ok(DownloadOutcome::SkippedExisting);
            }
        }
    }

    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(e) = tokio::fs::create_dir_all(parent).await {
                let msg = format!("创建下载目录失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        }
    }

    let mut current_url = url.to_string();
    let mut refresh_count: u32 = 0;
    let mut range_retry_used = false;

    'outer: loop {
        if *cancel_rx.borrow() {
            return Ok(DownloadOutcome::Cancelled);
        }

        let resume_offset = match prepare_part_resume(&target, id).await {
            Ok(offset) => offset,
            Err(e) => {
                let msg = format!("准备临时下载文件失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        };

        let mut request = client
            .get(&current_url)
            .header(USER_AGENT, USER_AGENT_VALUE)
            .header(ACCEPT_ENCODING, "identity");
        if resume_offset > 0 {
            request = request.header(RANGE, format!("bytes={resume_offset}-"));
        }

        let send_res = tokio::select! {
            _ = wait_cancelled(&mut cancel_rx) => return Ok(DownloadOutcome::Cancelled),
            res = request.send() => res,
        };
        let mut resp = match send_res {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("下载请求失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        };

        let status = resp.status().as_u16();
        let (append, mut downloaded, total): (bool, u64, u64) = match status {
            200 => {
                let len = resp.content_length().unwrap_or(0);
                (false, 0, len)
            }
            206 => {
                let total = resp
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .and_then(parse_content_range_total)
                    .or_else(|| resp.content_length().map(|l| resume_offset.saturating_add(l)))
                    .unwrap_or(0);
                (true, resume_offset, total)
            }
            416 => {
                if !range_retry_used {
                    range_retry_used = true;
                    if let Err(e) = remove_part_and_owner(&part_path).await {
                        let msg = format!("重置临时下载文件失败: {e}");
                        emit_error(&emit_cb, id, &msg);
                        return Err(msg);
                    }
                    continue 'outer;
                }
                let msg = "下载失败：服务器拒绝范围请求 (HTTP 416)".to_string();
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
            403 | 404 | 410 => {
                if refresh_count >= MAX_REFRESH_TIMES {
                    let msg = format!("下载链接已失效 (HTTP {status})，刷新次数已达上限");
                    emit_error(&emit_cb, id, &msg);
                    return Err(msg);
                }
                refresh_count += 1;
                emit_null_action(&emit_cb, id, "refreshUrl");
                let wait = tokio::select! {
                    _ = wait_cancelled(&mut cancel_rx) => return Ok(DownloadOutcome::Cancelled),
                    res = tokio::time::timeout(REFRESH_URL_TIMEOUT, url_rx.recv()) => res,
                };
                match wait {
                    Ok(Some(new_url)) => {
                        let trimmed = new_url.trim();
                        if trimmed.is_empty() {
                            let msg = "下载失败：未获取到新的下载链接".to_string();
                            emit_error(&emit_cb, id, &msg);
                            return Err(msg);
                        }
                        current_url = trimmed.to_string();
                        continue 'outer;
                    }
                    Ok(None) => {
                        let msg = "下载失败：新链接通道已关闭".to_string();
                        emit_error(&emit_cb, id, &msg);
                        return Err(msg);
                    }
                    Err(_) => {
                        let msg = "下载失败：等待新下载链接超时".to_string();
                        emit_error(&emit_cb, id, &msg);
                        return Err(msg);
                    }
                }
            }
            other => {
                let msg = format!("下载失败：服务器返回 HTTP {other}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        };

        let opened = if append {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
                .await
        } else {
            OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)
                .await
        };
        let mut file = match opened {
            Ok(f) => f,
            Err(e) => {
                let msg = format!("打开临时下载文件失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        };

        let mut last_sample = Instant::now();
        let mut last_bytes = downloaded;
        let mut last_emit: Option<Instant> = None;
        let mut speed_bps: f64 = 0.0;

        loop {
            let next_chunk = tokio::select! {
                _ = wait_cancelled(&mut cancel_rx) => {
                    let _ = file.flush().await;
                    drop(file);
                    return Ok(DownloadOutcome::Cancelled);
                }
                chunk = resp.chunk() => chunk,
            };
            let chunk = match next_chunk {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => {
                    let _ = file.flush().await;
                    let msg = format!("读取下载数据失败: {e}");
                    emit_error(&emit_cb, id, &msg);
                    return Err(msg);
                }
            };
            if chunk.is_empty() {
                continue;
            }
            if let Err(e) = file.write_all(&chunk).await {
                let _ = file.flush().await;
                let msg = format!("写入下载文件失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
            downloaded += chunk.len() as u64;

            let now = Instant::now();
            let should_emit = match last_emit {
                None => true,
                Some(t) => now.duration_since(t) >= PROGRESS_INTERVAL,
            };
            if should_emit {
                let elapsed = now.duration_since(last_sample).as_secs_f64().max(0.001);
                let delta = downloaded.saturating_sub(last_bytes) as f64;
                let instant_bps = delta / elapsed;
                speed_bps = if speed_bps <= 0.0 {
                    instant_bps
                } else {
                    speed_bps * 0.6 + instant_bps * 0.4
                };
                last_sample = now;
                last_bytes = downloaded;
                last_emit = Some(now);
                emit_progress(&emit_cb, id, downloaded, total, speed_bps);
            }
        }

        if let Err(e) = file.flush().await {
            let msg = format!("写入下载文件失败: {e}");
            emit_error(&emit_cb, id, &msg);
            return Err(msg);
        }
        drop(file);

        if tokio::fs::try_exists(&target).await.unwrap_or(false) {
            if let Err(e) = tokio::fs::remove_file(&target).await {
                let msg = format!("覆盖目标文件失败: {e}");
                emit_error(&emit_cb, id, &msg);
                return Err(msg);
            }
        }
        if let Err(e) = tokio::fs::rename(&part_path, &target).await {
            let msg = format!("保存下载文件失败: {e}");
            emit_error(&emit_cb, id, &msg);
            return Err(msg);
        }
        let _ = tokio::fs::remove_file(part_owner_path_for(&target)).await;
        emit_null_action(&emit_cb, id, "complete");
        return Ok(DownloadOutcome::Completed);
    }
}

async fn fetch_cover_bytes(
    client: &Client,
    url: &str,
) -> Result<(Vec<u8>, Option<String>), String> {
    let resp = client
        .get(url)
        .timeout(COVER_TIMEOUT)
        .header(USER_AGENT, USER_AGENT_VALUE)
        .send()
        .await
        .map_err(|e| format!("获取封面失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("获取封面失败: HTTP {}", resp.status().as_u16()));
    }
    if let Some(len) = resp.content_length() {
        if len > MAX_COVER_BYTES as u64 {
            return Err("封面图片超过 10MB 限制".to_string());
        }
    }
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_string())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("application/octet-stream"));

    let mut resp = resp;
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("读取封面失败: {e}"))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_COVER_BYTES {
            return Err("封面图片超过 10MB 限制".to_string());
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        return Err("封面图片为空".to_string());
    }
    Ok((bytes, mime))
}

#[tauri::command]
pub async fn download_start(
    req: DownloadStartRequest,
    app: AppHandle,
    http: State<'_, Arc<HttpBridge>>,
    manager: State<'_, Arc<DownloadManager>>,
) -> Result<(), String> {
    let client = http.client_for_proxy(req.proxy.as_ref())?;
    let manager = Arc::clone(manager.inner());
    manager.start(req, client, app).await;
    Ok(())
}

#[tauri::command]
pub fn download_pause(id: String, manager: State<'_, Arc<DownloadManager>>) -> Result<(), String> {
    manager.pause(&id);
    Ok(())
}

#[tauri::command]
pub async fn download_remove(
    id: String,
    remove_part: Option<bool>,
    manager: State<'_, Arc<DownloadManager>>,
) -> Result<(), String> {
    manager
        .remove_task(&id, remove_part.unwrap_or(false))
        .await;
    Ok(())
}

#[tauri::command]
pub fn download_update_url(
    id: String,
    url: String,
    manager: State<'_, Arc<DownloadManager>>,
) -> Result<(), String> {
    manager.update_url(&id, url)
}

#[tauri::command]
pub async fn download_write_meta(
    req: DownloadWriteMetaRequest,
    http: State<'_, Arc<HttpBridge>>,
) -> Result<(), String> {
    let mut cover_bytes: Option<Vec<u8>> = None;
    let mut cover_mime: Option<String> = None;
    if let Some(apic_url) = req
        .apic_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        if apic_url.starts_with("http://") || apic_url.starts_with("https://") {
            if let Ok(client) = http.client_for_proxy(req.proxy.as_ref()) {
                // 封面下载失败仅忽略封面，不影响标题 / 歌手 / 专辑 / 歌词写入。
                if let Ok((bytes, mime)) = fetch_cover_bytes(&client, apic_url).await {
                    cover_bytes = Some(bytes);
                    cover_mime = mime;
                }
            }
        }
    }

    let input = local_meta::WriteAudioTagsInput {
        file_path: req.file_path,
        title: req.title,
        artist: req.artist,
        album: req.album,
        lyric: req.lyric,
        cover_bytes,
        cover_mime,
    };
    tokio::task::spawn_blocking(move || local_meta::write_audio_tags(&input))
        .await
        .map_err(|e| format!("写入音频标签任务失败: {e}"))?
}

#[tauri::command]
pub async fn local_read_meta(path: String) -> Result<local_meta::LocalAudioMeta, String> {
    tokio::task::spawn_blocking(move || local_meta::read_local_meta(Path::new(&path)))
        .await
        .map_err(|e| format!("读取本地音频元数据任务失败: {e}"))?
}

#[tauri::command]
pub async fn local_scan_dir(
    dir: String,
    recursive: Option<bool>,
    max_files: Option<usize>,
) -> Result<Vec<local_meta::LocalAudioMeta>, String> {
    let recursive = recursive.unwrap_or(false);
    let max_files = max_files.unwrap_or(2000);
    tokio::task::spawn_blocking(move || {
        local_meta::scan_local_dir(Path::new(&dir), recursive, max_files)
    })
    .await
    .map_err(|e| format!("扫描本地目录任务失败: {e}"))?
}

#[tauri::command]
pub async fn local_read_pic(path: String) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || local_meta::read_embedded_pic_data_url(Path::new(&path)))
        .await
        .map_err(|e| format!("读取内嵌封面任务失败: {e}"))?
}

#[tauri::command]
pub async fn local_read_lyric(path: String) -> Result<Option<String>, String> {
    tokio::task::spawn_blocking(move || local_meta::read_embedded_lyric(Path::new(&path)))
        .await
        .map_err(|e| format!("读取内嵌歌词任务失败: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    struct TestRequest {
        path: String,
        headers: HashMap<String, String>,
    }

    struct TestResponse {
        status: u16,
        reason: &'static str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl TestResponse {
        fn ok(body: Vec<u8>) -> Self {
            Self {
                status: 200,
                reason: "OK",
                headers: Vec::new(),
                body,
            }
        }
    }

    async fn spawn_test_server<F>(handler: F) -> String
    where
        F: Fn(TestRequest, usize) -> TestResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test listener");
        let addr = listener.local_addr().expect("local addr");
        let handler = Arc::new(handler);
        let counter = Arc::new(AtomicUsize::new(0));
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let mut buf: Vec<u8> = Vec::new();
                    let mut tmp = [0u8; 1024];
                    loop {
                        match stream.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => {
                                buf.extend_from_slice(&tmp[..n]);
                                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                            }
                        }
                    }
                    let head = String::from_utf8_lossy(&buf);
                    let mut lines = head.split("\r\n");
                    let request_line = lines.next().unwrap_or("");
                    let path = request_line.split(' ').nth(1).unwrap_or("").to_string();
                    let mut headers = HashMap::new();
                    for line in lines {
                        if line.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            headers
                                .insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                        }
                    }
                    let index = counter.fetch_add(1, Ordering::SeqCst);
                    let resp = handler(TestRequest { path, headers }, index);
                    let mut out = format!("HTTP/1.1 {} {}\r\n", resp.status, resp.reason).into_bytes();
                    for (k, v) in &resp.headers {
                        out.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
                    }
                    out.extend_from_slice(
                        format!(
                            "Content-Length: {}\r\nConnection: close\r\n\r\n",
                            resp.body.len()
                        )
                        .as_bytes(),
                    );
                    out.extend_from_slice(&resp.body);
                    let _ = stream.write_all(&out).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        format!("http://{addr}")
    }

    fn test_tmp_root() -> PathBuf {
        let preferred = PathBuf::from("F:/DevCache/tmp");
        if preferred.is_dir() {
            return preferred;
        }
        std::env::temp_dir()
    }

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = test_tmp_root().join(format!(
            "lx_dl_test_{}_{}_{}",
            std::process::id(),
            nanos,
            tag
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn pattern_bytes(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    fn test_client() -> Client {
        Client::builder()
            .no_proxy()
            .build()
            .expect("build test client")
    }

    #[tokio::test]
    async fn stream_download_full_and_atomic_rename() {
        let body = pattern_bytes(256 * 1024);
        let body_srv = body.clone();
        let base = spawn_test_server(move |req, _| {
            if req.path == "/song.bin" {
                TestResponse::ok(body_srv.clone())
            } else {
                TestResponse {
                    status: 404,
                    reason: "Not Found",
                    headers: Vec::new(),
                    body: Vec::new(),
                }
            }
        })
        .await;

        let dir = unique_temp_dir("full");
        let file_path = dir.join("song.flac");
        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let emit = move |evt: DownloadTaskEvent| {
            events_cb.lock().unwrap().push(evt);
        };
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let client = test_client();
        let url = format!("{base}/song.bin");

        let outcome = download_file_stream(
            &client,
            "task-full",
            &url,
            &file_path,
            false,
            cancel_rx,
            url_rx,
            emit,
        )
        .await
        .expect("download should succeed");

        assert_eq!(outcome, DownloadOutcome::Completed);
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        assert!(!dir.join("song.flac.part").exists());
        assert!(!part_owner_path_for(&file_path).exists());

        let evts = events.lock().unwrap();
        assert_eq!(evts.first().map(|e| e.action.as_str()), Some("start"));
        assert!(evts.iter().any(|e| e.action == "complete"));
        assert!(!evts.iter().any(|e| e.action == "error"));
        let progress = evts
            .iter()
            .find(|e| e.action == "progress")
            .expect("expected at least one progress event");
        assert_eq!(progress.id, "task-full");
        assert_eq!(progress.data["total"].as_u64(), Some(body.len() as u64));
        assert_eq!(progress.data["writeQueue"].as_u64(), Some(0));
        let pct = progress.data["progress"].as_f64().unwrap();
        assert!((0.0..=99.9).contains(&pct), "unexpected progress {pct}");
        assert!(progress.data["speed"].as_str().is_some());

        drop(evts);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_download_resumes_with_range_header() {
        let body = pattern_bytes(200_000);
        let half = body.len() / 2;
        let body_srv = body.clone();
        let seen_range: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let seen_range_srv = Arc::clone(&seen_range);
        let base = spawn_test_server(move |req, _| {
            let Some(range) = req.headers.get("range") else {
                return TestResponse::ok(body_srv.clone());
            };
            *seen_range_srv.lock().unwrap() = Some(range.clone());
            let offset = range
                .strip_prefix("bytes=")
                .and_then(|s| s.split('-').next())
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(0);
            if offset >= body_srv.len() {
                return TestResponse {
                    status: 416,
                    reason: "Range Not Satisfiable",
                    headers: vec![(
                        "Content-Range".to_string(),
                        format!("bytes */{}", body_srv.len()),
                    )],
                    body: Vec::new(),
                };
            }
            TestResponse {
                status: 206,
                reason: "Partial Content",
                headers: vec![(
                    "Content-Range".to_string(),
                    format!(
                        "bytes {}-{}/{}",
                        offset,
                        body_srv.len() - 1,
                        body_srv.len()
                    ),
                )],
                body: body_srv[offset..].to_vec(),
            }
        })
        .await;

        let dir = unique_temp_dir("resume");
        let file_path = dir.join("song.flac");
        let part_path = dir.join("song.flac.part");
        std::fs::write(&part_path, &body[..half]).unwrap();

        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let emit = move |evt: DownloadTaskEvent| {
            events_cb.lock().unwrap().push(evt);
        };
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let client = test_client();
        let url = format!("{base}/song.bin");

        let outcome = download_file_stream(
            &client,
            "task-resume",
            &url,
            &file_path,
            false,
            cancel_rx,
            url_rx,
            emit,
        )
        .await
        .expect("resumed download should succeed");

        assert_eq!(outcome, DownloadOutcome::Completed);
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        assert!(!part_path.exists());
        let expected_range = format!("bytes={half}-");
        assert_eq!(
            seen_range.lock().unwrap().as_deref(),
            Some(expected_range.as_str())
        );
        let evts = events.lock().unwrap();
        assert!(!evts.iter().any(|e| e.action == "error"));
        let progress = evts
            .iter()
            .find(|e| e.action == "progress")
            .expect("expected progress event");
        assert_eq!(progress.data["total"].as_u64(), Some(body.len() as u64));
        let downloaded = progress.data["downloaded"].as_u64().unwrap();
        assert!(
            downloaded >= half as u64 && downloaded <= body.len() as u64,
            "unexpected downloaded {downloaded}"
        );

        drop(evts);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_download_resumes_only_for_the_same_quality_owner() {
        let low_quality = pattern_bytes(16 * 1024);
        let high_quality: Vec<u8> = low_quality.iter().map(|byte| byte ^ 0xFF).collect();
        let half = low_quality.len() / 2;
        let low_srv = low_quality.clone();
        let high_srv = high_quality.clone();
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let ranges_srv = Arc::clone(&ranges);
        let base = spawn_test_server(move |req, _| {
            let body = if req.path == "/song_128k" { &low_srv } else { &high_srv };
            let range = req.headers.get("range").cloned();
            ranges_srv.lock().unwrap().push(range.clone());
            if let Some(range) = range {
                let offset: usize = range
                    .strip_prefix("bytes=")
                    .unwrap()
                    .trim_end_matches('-')
                    .parse()
                    .unwrap();
                TestResponse {
                    status: 206,
                    reason: "Partial Content",
                    headers: vec![(
                        "Content-Range".into(),
                        format!("bytes {offset}-{}/{}", body.len() - 1, body.len()),
                    )],
                    body: body[offset..].to_vec(),
                }
            } else {
                TestResponse::ok(body.clone())
            }
        })
        .await;

        let dir = unique_temp_dir("quality-owner");
        let client = test_client();
        for (id, expected) in [("song_128k", &low_quality), ("song_320k", &high_quality)] {
            let file_path = dir.join(format!("{id}.flac"));
            let part_path = part_path_for(&file_path);
            let owner_path = part_owner_path_for(&file_path);
            std::fs::write(&part_path, &low_quality[..half]).unwrap();
            std::fs::write(&owner_path, "song_128k").unwrap();
            let (_cancel_tx, cancel_rx) = watch::channel(false);
            let (_url_tx, url_rx) = mpsc::unbounded_channel();
            let owner_for_cb = owner_path.clone();
            let outcome = download_file_stream(
                &client,
                id,
                &format!("{base}/{id}"),
                &file_path,
                false,
                cancel_rx,
                url_rx,
                move |evt| {
                    if evt.action == "progress" {
                        assert_eq!(std::fs::read_to_string(&owner_for_cb).unwrap(), id);
                    }
                },
            )
            .await
            .expect("quality-owned download should complete");
            assert_eq!(outcome, DownloadOutcome::Completed);
            assert_eq!(&std::fs::read(&file_path).unwrap(), expected);
            assert!(!part_path.exists());
            assert!(!owner_path.exists());
        }
        assert_eq!(
            *ranges.lock().unwrap(),
            vec![Some(format!("bytes={half}-")), None],
            "same owner resumes; a different quality must request the complete body"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_download_refreshes_url_on_403() {
        let body = pattern_bytes(64 * 1024);
        let body_srv = body.clone();
        let base = spawn_test_server(move |req, _| {
            if req.path == "/expired" {
                TestResponse {
                    status: 403,
                    reason: "Forbidden",
                    headers: Vec::new(),
                    body: Vec::new(),
                }
            } else {
                TestResponse::ok(body_srv.clone())
            }
        })
        .await;

        let dir = unique_temp_dir("refresh");
        let file_path = dir.join("song.flac");
        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let (url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let fresh_url = format!("{base}/fresh");
        let events_cb = Arc::clone(&events);
        let url_tx_for_cb = url_tx.clone();
        let emit = move |evt: DownloadTaskEvent| {
            if evt.action == "refreshUrl" {
                let _ = url_tx_for_cb.send(fresh_url.clone());
            }
            events_cb.lock().unwrap().push(evt);
        };
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let client = test_client();
        let expired_url = format!("{base}/expired");

        let outcome = download_file_stream(
            &client,
            "task-refresh",
            &expired_url,
            &file_path,
            false,
            cancel_rx,
            url_rx,
            emit,
        )
        .await
        .expect("download after refresh should succeed");

        assert_eq!(outcome, DownloadOutcome::Completed);
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        let evts = events.lock().unwrap();
        let actions: Vec<&str> = evts.iter().map(|e| e.action.as_str()).collect();
        let refresh_pos = actions
            .iter()
            .position(|a| *a == "refreshUrl")
            .expect("expected refreshUrl event");
        let complete_pos = actions
            .iter()
            .position(|a| *a == "complete")
            .expect("expected complete event");
        assert!(refresh_pos < complete_pos);
        assert!(!actions.contains(&"error"));
        assert!(evts[refresh_pos].data.is_null());

        drop(evts);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_helpers_parse_range_progress_and_speed() {
        assert_eq!(parse_content_range_total("bytes 0-99/200"), Some(200));
        assert_eq!(parse_content_range_total("bytes */ 200 "), Some(200));
        assert_eq!(parse_content_range_total("bytes 0-99/*"), None);
        assert_eq!(parse_content_range_total("bytes 0-99/notanumber"), None);
        assert_eq!(parse_content_range_total("no-slash"), None);
        assert_eq!(parse_content_range_total("bytes */0"), Some(0));

        assert_eq!(calc_progress(0, 0), 0.0);
        assert_eq!(calc_progress(0, 100), 0.0);
        assert_eq!(calc_progress(50, 100), 50.0);
        assert_eq!(calc_progress(100, 100), 99.9);
        assert_eq!(calc_progress(200, 100), 99.9);
        assert!((calc_progress(1, 3) - 33.33).abs() < 1e-9);

        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(-5.0), "0 B/s");
        assert_eq!(format_speed(f64::NAN), "0 B/s");
        assert_eq!(format_speed(f64::INFINITY), "0 B/s");
        assert_eq!(format_speed(512.0), "512 B/s");
        assert_eq!(format_speed(2048.0), "2 KB/s");
        assert_eq!(format_speed(2.0 * 1024.0 * 1024.0), "2.00 MB/s");

        assert_eq!(
            part_path_for(Path::new("C:\\Music\\song.flac")),
            PathBuf::from("C:\\Music\\song.flac.part")
        );
        assert_eq!(
            part_owner_path_for(Path::new("C:\\Music\\song.flac")),
            PathBuf::from("C:\\Music\\song.flac.part.owner")
        );
    }

    #[tokio::test]
    async fn stream_download_416_resets_part_and_restarts_from_zero() {
        let body = pattern_bytes(48 * 1024);
        let body_srv = body.clone();
        let saw_range = Arc::new(AtomicUsize::new(0));
        let saw_plain = Arc::new(AtomicUsize::new(0));
        let saw_range_srv = Arc::clone(&saw_range);
        let saw_plain_srv = Arc::clone(&saw_plain);
        let base = spawn_test_server(move |req, _| {
            if req.headers.contains_key("range") {
                saw_range_srv.fetch_add(1, Ordering::SeqCst);
                TestResponse {
                    status: 416,
                    reason: "Range Not Satisfiable",
                    headers: vec![(
                        "Content-Range".to_string(),
                        format!("bytes */{}", body_srv.len()),
                    )],
                    body: Vec::new(),
                }
            } else {
                saw_plain_srv.fetch_add(1, Ordering::SeqCst);
                TestResponse::ok(body_srv.clone())
            }
        })
        .await;

        let dir = unique_temp_dir("416-reset");
        let file_path = dir.join("song.flac");
        let part_path = dir.join("song.flac.part");
        // Stale `.part` larger than the actual body forces Range -> 416.
        std::fs::write(&part_path, vec![0xAAu8; body.len() + 128]).unwrap();

        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let emit = move |evt: DownloadTaskEvent| {
            events_cb.lock().unwrap().push(evt);
        };
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let client = test_client();
        let url = format!("{base}/song.bin");

        let outcome = download_file_stream(
            &client,
            "task-416",
            &url,
            &file_path,
            false,
            cancel_rx,
            url_rx,
            emit,
        )
        .await
        .expect("download should recover from 416");

        assert_eq!(outcome, DownloadOutcome::Completed);
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        assert!(!part_path.exists());
        assert!(!part_owner_path_for(&file_path).exists());
        assert_eq!(saw_range.load(Ordering::SeqCst), 1);
        assert_eq!(saw_plain.load(Ordering::SeqCst), 1);
        assert!(!events.lock().unwrap().iter().any(|e| e.action == "error"));

        drop(events);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_download_200_discards_stale_part_content() {
        let body = pattern_bytes(32 * 1024);
        let body_srv = body.clone();
        let saw_range = Arc::new(AtomicBool::new(false));
        let saw_range_srv = Arc::clone(&saw_range);
        let base = spawn_test_server(move |req, _| {
            if req.headers.contains_key("range") {
                saw_range_srv.store(true, Ordering::SeqCst);
            }
            // Server ignores Range and replies 200 with the complete body.
            TestResponse::ok(body_srv.clone())
        })
        .await;

        let dir = unique_temp_dir("200-ignore-range");
        let file_path = dir.join("song.flac");
        let part_path = dir.join("song.flac.part");
        std::fs::write(&part_path, b"stale-garbage-prefix").unwrap();

        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let client = test_client();
        let url = format!("{base}/song.bin");
        let outcome = download_file_stream(
            &client,
            "task-200",
            &url,
            &file_path,
            false,
            cancel_rx,
            url_rx,
            |_| {},
        )
        .await
        .expect("download should succeed");

        assert_eq!(outcome, DownloadOutcome::Completed);
        assert!(saw_range.load(Ordering::SeqCst), "resume Range must be sent");
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        assert!(!part_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn stream_download_skip_existing_only_when_non_empty() {
        let body = pattern_bytes(4096);
        let body_srv = body.clone();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let base = spawn_test_server(move |_, _| {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            TestResponse::ok(body_srv.clone())
        })
        .await;

        let dir = unique_temp_dir("skip-existing");
        let file_path = dir.join("song.flac");
        std::fs::write(&file_path, b"already-there").unwrap();

        let client = test_client();
        let url = format!("{base}/song.bin");
        let (_cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let outcome = download_file_stream(
            &client,
            "task-skip",
            &url,
            &file_path,
            true,
            cancel_rx,
            url_rx,
            move |evt| events_cb.lock().unwrap().push(evt),
        )
        .await
        .expect("skip existing succeeds");
        assert_eq!(outcome, DownloadOutcome::SkippedExisting);
        assert_eq!(std::fs::read(&file_path).unwrap(), b"already-there");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        let actions: Vec<String> = events.lock().unwrap().iter().map(|e| e.action.clone()).collect();
        assert_eq!(actions, vec!["start", "complete"]);
        drop(events);

        // Empty existing file must NOT be treated as complete.
        std::fs::write(&file_path, b"").unwrap();
        let (_cancel_tx2, cancel_rx2) = watch::channel(false);
        let (_url_tx2, url_rx2) = mpsc::unbounded_channel::<String>();
        let outcome2 = download_file_stream(
            &client,
            "task-empty-exists",
            &url,
            &file_path,
            true,
            cancel_rx2,
            url_rx2,
            |_| {},
        )
        .await
        .expect("empty existing file should download");
        assert_eq!(outcome2, DownloadOutcome::Completed);
        assert_eq!(std::fs::read(&file_path).unwrap(), body);
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn remove_paused_download_deletes_both_part_and_owner() {
        let dir = unique_temp_dir("remove-owner");
        let target = dir.join("song.flac");
        let part_path = part_path_for(&target);
        let owner_path = part_owner_path_for(&target);
        std::fs::write(&part_path, b"partial").unwrap();
        std::fs::write(&owner_path, "task-remove").unwrap();
        let manager = DownloadManager::new();
        manager.part_paths.insert("task-remove".into(), part_path.clone());

        manager.remove_task("task-remove", false).await;
        assert!(part_path.exists());
        assert!(owner_path.exists());
        manager.remove_task("task-remove", true).await;
        assert!(!part_path.exists());
        assert!(!owner_path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn fetch_cover_preserves_missing_or_generic_mime_for_sniffing() {
        let body = b"\x89PNG\r\n\x1a\ncover".to_vec();
        let body_srv = body.clone();
        let base = spawn_test_server(move |req, _| {
            let mut resp = TestResponse::ok(body_srv.clone());
            let content_type = match req.path.as_str() {
                "/empty" => Some(""),
                "/generic" => Some("application/octet-stream; charset=binary"),
                "/png" => Some("image/png; charset=binary"),
                _ => None,
            };
            if let Some(content_type) = content_type {
                resp.headers.push(("Content-Type".into(), content_type.into()));
            }
            resp
        })
        .await;
        let client = test_client();
        for (path, expected_mime) in [
            ("missing", None),
            ("empty", None),
            ("generic", None),
            ("png", Some("image/png")),
        ] {
            let (bytes, mime) = fetch_cover_bytes(&client, &format!("{base}/{path}"))
                .await
                .expect("cover fetch");
            assert_eq!(bytes, body);
            assert_eq!(mime.as_deref(), expected_mime);
        }
    }

    #[tokio::test]
    async fn stream_download_cancel_during_body_preserves_part() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind slow listener");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 512];
                    loop {
                        match stream.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => {
                                buf.extend_from_slice(&tmp[..n]);
                                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                            }
                        }
                    }
                    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(head).await;
                    let _ = stream.write_all(&vec![7u8; 4096]).await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                });
            }
        });

        let dir = unique_temp_dir("cancel");
        let file_path = dir.join("song.flac");
        let part_path = dir.join("song.flac.part");
        let events: Arc<Mutex<Vec<DownloadTaskEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let events_cb = Arc::clone(&events);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (_url_tx, url_rx) = mpsc::unbounded_channel::<String>();
        let client = test_client();
        let url = format!("http://{addr}/slow.bin");
        let file_path_cl = file_path.clone();
        let handle = tokio::spawn(async move {
            download_file_stream(
                &client,
                "task-cancel",
                &url,
                &file_path_cl,
                false,
                cancel_rx,
                url_rx,
                move |evt| events_cb.lock().unwrap().push(evt),
            )
            .await
        });

        let mut saw_progress = false;
        for _ in 0..150 {
            if events
                .lock()
                .unwrap()
                .iter()
                .any(|e| e.action == "progress")
            {
                saw_progress = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(saw_progress, "expected initial progress before cancel");

        let _ = cancel_tx.send(true);
        let outcome = tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .expect("cancel must complete promptly")
            .expect("download task join")
            .expect("cancel is Ok(Cancelled)");
        assert_eq!(outcome, DownloadOutcome::Cancelled);
        assert!(part_path.exists(), "partial file must be preserved for resume");
        assert_eq!(
            std::fs::read_to_string(part_owner_path_for(&file_path)).unwrap(),
            "task-cancel"
        );
        assert!(!file_path.exists());
        assert!(!events.lock().unwrap().iter().any(|e| e.action == "complete"));

        drop(events);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
