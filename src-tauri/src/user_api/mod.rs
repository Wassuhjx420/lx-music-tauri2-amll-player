use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use aes::{Aes128, Aes192, Aes256};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use cipher::block_padding::Pkcs7;
use cipher::{BlockEncryptMut, KeyInit, KeyIvInit};
use dashmap::DashMap;
use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use md5::{Digest, Md5};
use num_bigint::BigUint;
use parking_lot::RwLock;
use rand::RngCore;
use rquickjs::context::EvalOptions;
use rquickjs::{CatchResultExt, Context, Ctx, Exception, Function, Object, Runtime, TypedArray};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

use crate::http_bridge::{HttpBridge, ProxyConfig};
use crate::storage::{AppStorage, UserApiInfoDto, UserApiRecord};

const BOOTSTRAP_JS: &str = include_str!("bootstrap.js");
const SCRIPT_TIMEOUT_MS: u64 = 25_000;
const SANDBOX_MEMORY_LIMIT: usize = 16 * 1024 * 1024;
const SANDBOX_STACK_LIMIT: usize = 1024 * 1024;

static NEXT_TX_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_BRIDGE_REQ_ID: AtomicU64 = AtomicU64::new(1_000_000_000);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedScriptInfo {
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserApiStatusDto {
    pub status: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_info: Option<Value>,
}

enum SandboxMsg {
    LoadScript {
        record: UserApiRecord,
        raw_script: String,
        reply: oneshot::Sender<Result<UserApiStatusDto, String>>,
    },
    Unload,
    InvokeRequest {
        request_key: String,
        data_json: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    CancelRequest {
        request_key: String,
    },
    HttpResponse {
        req_id: String,
        err: Option<String>,
        status_code: u16,
        status_message: String,
        headers_json: String,
        body_bytes: Vec<u8>,
        body_text: Option<String>,
    },
    TimerFired {
        timer_id: u64,
    },
    RunGc,
}

struct SharedState {
    storage: Arc<AppStorage>,
    http_bridge: Arc<HttpBridge>,
    app_handle: parking_lot::Mutex<Option<AppHandle>>,
    current_api: RwLock<Option<UserApiRecord>>,
    current_sources: RwLock<Option<Value>>,
    active_http: DashMap<String, u64>,
    active_timers: DashMap<u64, tauri::async_runtime::JoinHandle<()>>,
}

struct ThreadLocalSandbox {
    pending_requests: HashMap<u64, (String, oneshot::Sender<Result<Value, String>>)>,
    pending_load_reply: Option<oneshot::Sender<Result<UserApiStatusDto, String>>>,
    current_record: Option<UserApiRecord>,
}

pub struct UserApiManager {
    tx: mpsc::Sender<SandboxMsg>,
    shared: Arc<SharedState>,
}

impl UserApiManager {
    pub fn new(storage: Arc<AppStorage>, http_bridge: Arc<HttpBridge>) -> Self {
        let (tx, rx) = mpsc::channel::<SandboxMsg>();
        let shared = Arc::new(SharedState {
            storage,
            http_bridge,
            app_handle: parking_lot::Mutex::new(None),
            current_api: RwLock::new(None),
            current_sources: RwLock::new(None),
            active_http: DashMap::new(),
            active_timers: DashMap::new(),
        });

        let thread_tx = tx.clone();
        let thread_shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("lx-user-api-qjs".to_string())
            .spawn(move || sandbox_worker_loop(rx, thread_tx, thread_shared))
            .expect("failed to spawn user_api QuickJS thread");

        Self { tx, shared }
    }

    pub fn attach_app(&self, handle: AppHandle) {
        *self.shared.app_handle.lock() = Some(handle);
    }

    pub fn get_status(&self) -> UserApiStatusDto {
        let api = self.shared.current_api.read().clone();
        let sources = self.shared.current_sources.read().clone();
        match (api, sources) {
            (Some(rec), Some(srcs)) => UserApiStatusDto {
                status: true,
                message: None,
                api_info: Some(build_api_info_with_sources(&rec, &srcs)),
            },
            _ => UserApiStatusDto {
                status: false,
                message: Some("User API not initialized".to_string()),
                api_info: None,
            },
        }
    }

    pub fn emit_status(&self, status: &UserApiStatusDto) {
        if let Some(app) = self.shared.app_handle.lock().as_ref() {
            let _ = app.emit("winMain_user_api_status", status);
        }
    }

    pub async fn set_user_api(&self, id: &str) -> Result<UserApiStatusDto, String> {
        let list = self.shared.storage.get_user_apis();
        let Some(rec) = list.into_iter().find(|r| r.id == id) else {
            let _ = self.tx.send(SandboxMsg::Unload);
            *self.shared.current_api.write() = None;
            *self.shared.current_sources.write() = None;
            let status = UserApiStatusDto {
                status: false,
                message: if id.starts_with("user_api_") {
                    Some("User API not found".to_string())
                } else {
                    None
                },
                api_info: None,
            };
            self.emit_status(&status);
            return Ok(status);
        };

        let raw_script = decompress_script(&rec.script)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(SandboxMsg::LoadScript {
                record: rec.clone(),
                raw_script,
                reply: reply_tx,
            })
            .map_err(|_| "user_api worker unavailable".to_string())?;

        match tokio::time::timeout(Duration::from_secs(12), reply_rx).await {
            Ok(Ok(Ok(status))) => {
                self.emit_status(&status);
                Ok(status)
            }
            Ok(Ok(Err(err))) => {
                let status = UserApiStatusDto {
                    status: false,
                    message: Some(err),
                    api_info: Some(serde_json::to_value(UserApiInfoDto::from(&rec)).unwrap_or(Value::Null)),
                };
                self.emit_status(&status);
                Ok(status)
            }
            Ok(Err(_)) | Err(_) => {
                let status = UserApiStatusDto {
                    status: false,
                    message: Some("User API initialization timed out".to_string()),
                    api_info: Some(serde_json::to_value(UserApiInfoDto::from(&rec)).unwrap_or(Value::Null)),
                };
                self.emit_status(&status);
                Ok(status)
            }
        }
    }

    pub fn import_user_api(&self, file_text: &str) -> Result<Value, String> {
        let parsed = parse_script_info(file_text);
        if parsed.name.is_empty() {
            return Err("Invalid user API script: missing @name".to_string());
        }
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let suffix: u16 = rand::random::<u16>() % 900 + 100;
        let id = format!("user_api_{suffix}_{now_ms}");
        let compressed = compress_script(file_text)?;

        let rec = UserApiRecord {
            id,
            name: parsed.name,
            description: parsed.description,
            version: parsed.version,
            author: parsed.author,
            homepage: parsed.homepage,
            allow_show_update_alert: true,
            script: compressed,
        };

        let mut list = self.shared.storage.get_user_apis();
        list.insert(0, rec.clone());
        self.shared.storage.save_user_apis(list)?;

        let api_info = UserApiInfoDto::from(&rec);
        let api_list = self.shared.storage.get_user_api_info_list();
        Ok(json!({
            "apiInfo": api_info,
            "apiList": api_list,
        }))
    }

    pub fn remove_user_api(&self, ids: &[String]) -> Result<Vec<UserApiInfoDto>, String> {
        let mut list = self.shared.storage.get_user_apis();
        list.retain(|r| !ids.contains(&r.id));
        self.shared.storage.save_user_apis(list)?;

        let active_removed = self
            .shared
            .current_api
            .read()
            .as_ref()
            .is_some_and(|cur| ids.contains(&cur.id));
        if active_removed {
            let _ = self.tx.send(SandboxMsg::Unload);
            *self.shared.current_api.write() = None;
            *self.shared.current_sources.write() = None;
            self.emit_status(&UserApiStatusDto {
                status: false,
                message: None,
                api_info: None,
            });
        }

        Ok(self.shared.storage.get_user_api_info_list())
    }

    pub fn set_allow_show_update_alert(&self, id: &str, enable: bool) -> Result<(), String> {
        let mut list = self.shared.storage.get_user_apis();
        for item in &mut list {
            if item.id == id {
                item.allow_show_update_alert = enable;
            }
        }
        self.shared.storage.save_user_apis(list)?;
        if let Some(cur) = self.shared.current_api.write().as_mut() {
            if cur.id == id {
                cur.allow_show_update_alert = enable;
            }
        }
        Ok(())
    }

    pub async fn request_user_api(&self, request_key: String, data: Value) -> Result<Value, String> {
        let action = data
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let quality = data
            .get("info")
            .and_then(|v| v.get("type"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let data_json = serde_json::to_string(&data).map_err(|e| e.to_string())?;
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(SandboxMsg::InvokeRequest {
                request_key: request_key.clone(),
                data_json,
                reply: reply_tx,
            })
            .map_err(|_| "user_api worker unavailable".to_string())?;

        let result = match tokio::time::timeout(Duration::from_millis(SCRIPT_TIMEOUT_MS), reply_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err("User API request canceled".to_string()),
            Err(_) => {
                let _ = self.tx.send(SandboxMsg::CancelRequest { request_key });
                Err("Request timed out".to_string())
            }
        }?;

        match action.as_str() {
            "musicUrl" => {
                let url_str = if let Some(s) = result.as_str() {
                    s.trim().to_string()
                } else if let Some(s) = result.get("url").and_then(|v| v.as_str()) {
                    s.trim().to_string()
                } else {
                    String::new()
                };
                if url_str.is_empty()
                    || (!url_str.starts_with("http://") && !url_str.starts_with("https://"))
                {
                    return Err(format!("Invalid musicUrl response: {result}"));
                }
                let res_type = result
                    .get("type")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&quality)
                    .to_string();
                Ok(json!({
                    "data": {
                        "type": res_type,
                        "url": url_str,
                    }
                }))
            }
            "lyric" => {
                verify_lyric_info(&result)?;
                Ok(json!({ "data": result }))
            }
            _ => Ok(json!({ "data": result })),
        }
    }

    pub fn run_gc(&self) {
        let _ = self.tx.send(SandboxMsg::RunGc);
    }

    pub fn get_supported_qualities(&self, source: &str) -> Vec<String> {
        let guard = self.shared.current_sources.read();
        let Some(ref sources) = *guard else {
            return Vec::new();
        };
        sources
            .get(source)
            .and_then(|v| v.get("qualitys"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn cancel_request(&self, request_key: String) {
        let _ = self.tx.send(SandboxMsg::CancelRequest { request_key });
    }
}

fn sandbox_worker_loop(
    rx: mpsc::Receiver<SandboxMsg>,
    tx: mpsc::Sender<SandboxMsg>,
    shared: Arc<SharedState>,
) {
    let rt = Runtime::new().expect("failed to create QuickJS runtime");
    rt.set_memory_limit(SANDBOX_MEMORY_LIMIT);
    rt.set_max_stack_size(SANDBOX_STACK_LIMIT);
    rt.set_gc_threshold(4 * 1024 * 1024);

    let local = Rc::new(RefCell::new(ThreadLocalSandbox {
        pending_requests: HashMap::new(),
        pending_load_reply: None,
        current_record: None,
    }));

    let mut active_ctx: Option<Context> = None;

    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(first_msg) => {
                handle_sandbox_msg(first_msg, &rt, &mut active_ctx, &tx, &shared, &local);
                while let Ok(more) = rx.try_recv() {
                    handle_sandbox_msg(more, &rt, &mut active_ctx, &tx, &shared, &local);
                }
                pump_pending_jobs(&rt, &local, &shared);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if active_ctx.is_some() {
                    rt.run_gc();
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn cleanup_sandbox_state(local: &Rc<RefCell<ThreadLocalSandbox>>, shared: &SharedState) {
    {
        let mut st = local.borrow_mut();
        for (_, (_, sender)) in st.pending_requests.drain() {
            let _ = sender.send(Err("User API reloaded".to_string()));
        }
        if let Some(reply) = st.pending_load_reply.take() {
            let _ = reply.send(Err("User API unloaded".to_string()));
        }
        st.current_record = None;
    }

    let http_ids: Vec<u64> = shared.active_http.iter().map(|e| *e.value()).collect();
    shared.active_http.clear();
    for id in http_ids {
        shared.http_bridge.cancel(id);
    }

    let timer_keys: Vec<u64> = shared.active_timers.iter().map(|e| *e.key()).collect();
    for k in timer_keys {
        if let Some((_, handle)) = shared.active_timers.remove(&k) {
            handle.abort();
        }
    }
}

fn handle_sandbox_msg(
    msg: SandboxMsg,
    rt: &Runtime,
    active_ctx: &mut Option<Context>,
    tx: &mpsc::Sender<SandboxMsg>,
    shared: &Arc<SharedState>,
    local: &Rc<RefCell<ThreadLocalSandbox>>,
) {
    match msg {
        SandboxMsg::RunGc => {
            if active_ctx.is_some() {
                rt.run_gc();
            }
        }
        SandboxMsg::Unload => {
            cleanup_sandbox_state(local, shared);
            *active_ctx = None;
            *shared.current_api.write() = None;
            *shared.current_sources.write() = None;
            rt.run_gc();
        }
        SandboxMsg::LoadScript {
            record,
            raw_script,
            reply,
        } => {
            cleanup_sandbox_state(local, shared);
            *active_ctx = None;
            *shared.current_api.write() = None;
            *shared.current_sources.write() = None;
            rt.run_gc();

            let ctx = match Context::full(rt) {
                Ok(c) => c,
                Err(e) => {
                    let _ = reply.send(Err(format!("QuickJS Context::full failed: {e}")));
                    return;
                }
            };

            {
                let mut st = local.borrow_mut();
                st.pending_load_reply = Some(reply);
                st.current_record = Some(record.clone());
            }
            *shared.current_api.write() = Some(record.clone());

            let init_res = ctx.with(|ctx| {
                register_host_bridge(&ctx, tx, shared, local)?;
                let script_info_json = serde_json::to_string(&json!({
                    "name": record.name,
                    "description": record.description,
                    "version": record.version,
                    "author": record.author,
                    "homepage": record.homepage,
                    "rawScript": raw_script,
                }))
                .unwrap_or_else(|_| "{}".to_string());
                let info_val = ctx.json_parse(script_info_json.as_str()).catch(&ctx).map_err(|e| format!("{e:?}"))?;
                ctx.globals()
                    .set("__lx_script_info", info_val)
                    .catch(&ctx)
                    .map_err(|e| format!("{e:?}"))?;

                let mut boot_opts = EvalOptions::default();
                boot_opts.strict = false;
                boot_opts.filename = Some("bootstrap.js".to_string());
                ctx.eval_with_options::<(), _>(BOOTSTRAP_JS, boot_opts)
                    .catch(&ctx)
                    .map_err(|e| format!("bootstrap eval error: {e:?}"))?;

                let mut script_opts = EvalOptions::default();
                script_opts.strict = false;
                script_opts.filename = Some(format!("{}.js", record.id));
                ctx.eval_with_options::<(), _>(raw_script.as_str(), script_opts)
                    .catch(&ctx)
                    .map_err(|e| format!("user script error: {e:?}"))?;
                Ok::<(), String>(())
            });

            if let Err(err_msg) = init_res {
                if let Some(pending) = local.borrow_mut().pending_load_reply.take() {
                    let _ = pending.send(Err(err_msg));
                }
                *shared.current_api.write() = None;
                *shared.current_sources.write() = None;
                return;
            }

            *active_ctx = Some(ctx);
        }
        SandboxMsg::InvokeRequest {
            request_key,
            data_json,
            reply,
        } => {
            let Some(ctx) = active_ctx.as_ref() else {
                let _ = reply.send(Err("User API not initialized".to_string()));
                return;
            };
            let tx_id = NEXT_TX_ID.fetch_add(1, Ordering::Relaxed);
            local
                .borrow_mut()
                .pending_requests
                .insert(tx_id, (request_key, reply));

            let res = ctx.with(|ctx| {
                let func: Function<'_> = ctx
                    .globals()
                    .get("__lx_dispatch_request")
                    .catch(&ctx)
                    .map_err(|e| format!("{e:?}"))?;
                func.call::<_, ()>((tx_id, data_json))
                    .catch(&ctx)
                    .map_err(|e| format!("{e:?}"))?;
                Ok::<(), String>(())
            });

            if let Err(err) = res {
                if let Some((_, sender)) = local.borrow_mut().pending_requests.remove(&tx_id) {
                    let _ = sender.send(Err(err));
                }
            }
        }
        SandboxMsg::CancelRequest { request_key } => {
            let mut st = local.borrow_mut();
            let matching: Vec<u64> = st
                .pending_requests
                .iter()
                .filter(|(_, (k, _))| k == &request_key)
                .map(|(id, _)| *id)
                .collect();
            for tx_id in matching {
                if let Some((_, sender)) = st.pending_requests.remove(&tx_id) {
                    let _ = sender.send(Err("Request canceled".to_string()));
                }
            }
        }
        SandboxMsg::HttpResponse {
            req_id,
            err,
            status_code,
            status_message,
            headers_json,
            body_bytes,
            body_text,
        } => {
            shared.active_http.remove(&req_id);
            let Some(ctx) = active_ctx.as_ref() else {
                return;
            };
            let headers_val: Value =
                serde_json::from_str(&headers_json).unwrap_or_else(|_| json!({}));
            let meta_json = json!({
                "err": err,
                "statusCode": status_code,
                "statusMessage": status_message,
                "headers": headers_val,
                "bodyText": body_text,
            })
            .to_string();

            let _ = ctx.with(|ctx| {
                let func: Function<'_> = ctx.globals().get("__lx_on_http_response")?;
                let bytes_ta = if body_bytes.is_empty() {
                    None
                } else {
                    Some(TypedArray::<u8>::new(ctx.clone(), body_bytes)?)
                };
                func.call::<_, ()>((req_id, meta_json, bytes_ta))?;
                Ok::<(), rquickjs::Error>(())
            });
        }
        SandboxMsg::TimerFired { timer_id } => {
            shared.active_timers.remove(&timer_id);
            let Some(ctx) = active_ctx.as_ref() else {
                return;
            };
            let _ = ctx.with(|ctx| {
                let func: Function<'_> = ctx.globals().get("__lx_fire_timer")?;
                func.call::<_, ()>((timer_id,))?;
                Ok::<(), rquickjs::Error>(())
            });
        }
    }
}

fn pump_pending_jobs(
    rt: &Runtime,
    local: &Rc<RefCell<ThreadLocalSandbox>>,
    shared: &SharedState,
) {
    for _ in 0..2048 {
        if !rt.is_job_pending() {
            break;
        }
        match rt.execute_pending_job() {
            Ok(true) => continue,
            Ok(false) => break,
            Err(job_err) => {
                let err_msg = format!("QuickJS promise job error: {job_err:?}");
                if let Some(reply) = local.borrow_mut().pending_load_reply.take() {
                    let _ = reply.send(Err(err_msg.clone()));
                }
                if shared.current_sources.read().is_none() {
                    if let Some(app) = shared.app_handle.lock().as_ref() {
                        let _ = app.emit(
                            "winMain_user_api_status",
                            UserApiStatusDto {
                                status: false,
                                message: Some(err_msg),
                                api_info: None,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn register_host_bridge<'js>(
    ctx: &Ctx<'js>,
    tx: &mpsc::Sender<SandboxMsg>,
    shared: &Arc<SharedState>,
    local: &Rc<RefCell<ThreadLocalSandbox>>,
) -> Result<(), String> {
    let host = Object::new(ctx.clone()).map_err(|e| format!("Object::new failed: {e}"))?;

    host.set(
        "encodeUtf8",
        Function::new(ctx.clone(), host_encode_utf8).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "decodeUtf8",
        Function::new(ctx.clone(), host_decode_utf8).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "encodeHex",
        Function::new(ctx.clone(), host_encode_hex).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "decodeHex",
        Function::new(ctx.clone(), host_decode_hex).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "encodeBase64",
        Function::new(ctx.clone(), host_encode_base64).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "decodeBase64",
        Function::new(ctx.clone(), host_decode_base64).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "log",
        Function::new(ctx.clone(), |_level: String, _msg: String| {
            #[cfg(debug_assertions)]
            eprintln!("[userApi][{}] {}", _level, _msg);
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "md5Bytes",
        Function::new(ctx.clone(), host_md5_bytes).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "randomBytes",
        Function::new(ctx.clone(), host_random_bytes).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "aesEncrypt",
        Function::new(ctx.clone(), host_aes_encrypt).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "rsaEncrypt",
        Function::new(ctx.clone(), host_rsa_encrypt).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "zlibInflate",
        Function::new(ctx.clone(), host_zlib_inflate).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    host.set(
        "zlibDeflate",
        Function::new(ctx.clone(), host_zlib_deflate).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let tx_timer = tx.clone();
    let shared_timer = Arc::clone(shared);
    host.set(
        "setTimeout",
        Function::new(ctx.clone(), move |timer_id: u64, delay_ms: u64| {
            let tx_inner = tx_timer.clone();
            let shared_inner = Arc::clone(&shared_timer);
            let handle = tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                let _ = tx_inner.send(SandboxMsg::TimerFired { timer_id });
            });
            shared_inner.active_timers.insert(timer_id, handle);
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let shared_clear = Arc::clone(shared);
    host.set(
        "clearTimeout",
        Function::new(ctx.clone(), move |timer_id: u64| {
            if let Some((_, handle)) = shared_clear.active_timers.remove(&timer_id) {
                handle.abort();
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let tx_http = tx.clone();
    let shared_http = Arc::clone(shared);
    host.set(
        "httpRequest",
        Function::new(
            ctx.clone(),
            move |req_id: String, url: String, opts_json: String| {
                let bridge_id = NEXT_BRIDGE_REQ_ID.fetch_add(1, Ordering::Relaxed);
                shared_http.active_http.insert(req_id.clone(), bridge_id);
                let opts: Value =
                    serde_json::from_str(&opts_json).unwrap_or_else(|_| json!({}));
                let method = opts
                    .get("method")
                    .and_then(|v| v.as_str())
                    .unwrap_or("GET")
                    .to_string();
                let timeout_ms = opts.get("timeout").and_then(|v| v.as_u64());
                let headers: HashMap<String, Value> = opts
                    .get("headers")
                    .and_then(|v| v.as_object())
                    .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                    .unwrap_or_default();

                let body = if let Some(b64) = opts.get("bodyBase64").and_then(|v| v.as_str()) {
                    BASE64
                        .decode(b64.as_bytes())
                        .ok()
                        .map(|bytes| Value::Array(bytes.into_iter().map(Value::from).collect()))
                } else {
                    opts.get("body").cloned()
                };
                let form = opts.get("form").cloned();
                let form_data = opts.get("formData").cloned();

                let proxy = if shared_http.storage.get_setting_bool("network.proxy.enable", false) {
                    let host = shared_http.storage.get_setting_str("network.proxy.host");
                    let port = shared_http.storage.get_setting_str("network.proxy.port");
                    if host.trim().is_empty() {
                        None
                    } else {
                        Some(ProxyConfig { host, port })
                    }
                } else {
                    None
                };

                let http_bridge = Arc::clone(&shared_http.http_bridge);
                let tx_done = tx_http.clone();
                tauri::async_runtime::spawn(async move {
                    let res = http_bridge
                        .execute(
                            Some(bridge_id),
                            url,
                            method,
                            headers,
                            body,
                            form,
                            form_data,
                            timeout_ms,
                            proxy,
                        )
                        .await;
                    let msg = match res {
                        Ok(resp) => {
                            let body_text = String::from_utf8(resp.raw_bytes.clone()).ok();
                            let headers_json = serde_json::to_string(&resp.headers)
                                .unwrap_or_else(|_| "{}".to_string());
                            SandboxMsg::HttpResponse {
                                req_id,
                                err: None,
                                status_code: resp.status_code,
                                status_message: resp.status_message,
                                headers_json,
                                body_bytes: resp.raw_bytes,
                                body_text,
                            }
                        }
                        Err(e) => SandboxMsg::HttpResponse {
                            req_id,
                            err: Some(e),
                            status_code: 0,
                            status_message: String::new(),
                            headers_json: "{}".to_string(),
                            body_bytes: Vec::new(),
                            body_text: None,
                        },
                    };
                    let _ = tx_done.send(msg);
                });
            },
        )
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let shared_cancel = Arc::clone(shared);
    host.set(
        "httpCancel",
        Function::new(ctx.clone(), move |req_id: String| {
            if let Some((_, bridge_id)) = shared_cancel.active_http.remove(&req_id) {
                shared_cancel.http_bridge.cancel(bridge_id);
            }
        })
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let local_evt = Rc::clone(local);
    let shared_evt = Arc::clone(shared);
    host.set(
        "sendEvent",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'_>, event_name: String, data_json: String| -> rquickjs::Result<()> {
                let data: Value =
                    serde_json::from_str(&data_json).unwrap_or(Value::Null);
                match event_name.as_str() {
                    "inited" => {
                        let has_sources = data.get("sources").is_some_and(|s| s.is_object());
                        let explicit_status = data.get("status").and_then(|v| v.as_bool());
                        let status = explicit_status.unwrap_or(has_sources);
                        let message = data
                            .get("message")
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let sources = data.get("sources").cloned();
                        let dto = if status {
                            let valid_sources = sources
                                .filter(|s| s.is_object())
                                .unwrap_or_else(|| json!({}));
                            *shared_evt.current_sources.write() = Some(valid_sources.clone());
                            let rec = local_evt.borrow().current_record.clone();
                            let api_info = rec.as_ref().map(|r| build_api_info_with_sources(r, &valid_sources));
                            UserApiStatusDto {
                                status: true,
                                message,
                                api_info,
                            }
                        } else {
                            *shared_evt.current_sources.write() = None;
                            UserApiStatusDto {
                                status: false,
                                message: message.or_else(|| Some("Init failed".to_string())),
                                api_info: None,
                            }
                        };

                        if let Some(reply) = local_evt.borrow_mut().pending_load_reply.take() {
                            let _ = reply.send(Ok(dto.clone()));
                        } else if let Some(app) = shared_evt.app_handle.lock().as_ref() {
                            let _ = app.emit("winMain_user_api_status", &dto);
                        }
                        Ok(())
                    }
                    "updateAlert" => {
                        let allow = local_evt
                            .borrow()
                            .current_record
                            .as_ref()
                            .is_some_and(|r| r.allow_show_update_alert);
                        if allow {
                            let name = local_evt
                                .borrow()
                                .current_record
                                .as_ref()
                                .map(|r| r.name.clone())
                                .unwrap_or_default();
                            let description = local_evt
                                .borrow()
                                .current_record
                                .as_ref()
                                .map(|r| r.description.clone())
                                .unwrap_or_default();
                            let log = data
                                .get("log")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string();
                            let update_url = data
                                .get("updateUrl")
                                .and_then(|v| v.as_str())
                                .map(str::to_string);
                            if let Some(app) = shared_evt.app_handle.lock().as_ref() {
                                let _ = app.emit(
                                    "winMain_user_api_show_update_alert",
                                    json!({
                                        "name": name,
                                        "description": description,
                                        "log": log,
                                        "updateUrl": update_url,
                                    }),
                                );
                            }
                        }
                        Ok(())
                    }
                    _ => Err(Exception::throw_message(
                        &ctx,
                        &format!("Unknown event name: {event_name}"),
                    )),
                }
            },
        )
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let local_res = Rc::clone(local);
    host.set(
        "resolveRequest",
        Function::new(
            ctx.clone(),
            move |tx_id: u64, ok: bool, payload_json: String| {
                let Some((_, sender)) = local_res.borrow_mut().pending_requests.remove(&tx_id)
                else {
                    return;
                };
                let parsed: Value = serde_json::from_str(&payload_json).unwrap_or(Value::Null);
                if ok {
                    let _ = sender.send(Ok(parsed));
                } else {
                    let msg = parsed
                        .get("message")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Request failed")
                        .to_string();
                    let _ = sender.send(Err(msg));
                }
            },
        )
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    ctx.globals()
        .set("__lx_host", host)
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn host_encode_utf8<'js>(ctx: Ctx<'js>, s: String) -> rquickjs::Result<TypedArray<'js, u8>> {
    TypedArray::<u8>::new(ctx, s.into_bytes())
}

fn host_decode_utf8<'js>(ta: TypedArray<'js, u8>) -> String {
    let bytes: &[u8] = ta.as_ref();
    String::from_utf8_lossy(bytes).into_owned()
}

fn host_encode_hex<'js>(ta: TypedArray<'js, u8>) -> String {
    let bytes: &[u8] = ta.as_ref();
    hex::encode(bytes)
}

fn host_decode_hex<'js>(ctx: Ctx<'js>, s: String) -> rquickjs::Result<TypedArray<'js, u8>> {
    let bytes = hex::decode(s.trim()).unwrap_or_default();
    TypedArray::<u8>::new(ctx, bytes)
}

fn host_encode_base64<'js>(ta: TypedArray<'js, u8>) -> String {
    let bytes: &[u8] = ta.as_ref();
    BASE64.encode(bytes)
}

fn host_decode_base64<'js>(ctx: Ctx<'js>, s: String) -> rquickjs::Result<TypedArray<'js, u8>> {
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = BASE64.decode(cleaned.as_bytes()).unwrap_or_default();
    TypedArray::<u8>::new(ctx, bytes)
}

fn host_md5_bytes<'js>(ta: TypedArray<'js, u8>) -> String {
    let bytes: &[u8] = ta.as_ref();
    let mut hasher = Md5::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn host_random_bytes<'js>(ctx: Ctx<'js>, size: usize) -> rquickjs::Result<TypedArray<'js, u8>> {
    let mut buf = vec![0u8; size.min(1024 * 1024)];
    rand::thread_rng().fill_bytes(&mut buf);
    TypedArray::<u8>::new(ctx, buf)
}

fn host_aes_encrypt<'js>(
    ctx: Ctx<'js>,
    data: TypedArray<'js, u8>,
    mode: String,
    key: TypedArray<'js, u8>,
    iv: TypedArray<'js, u8>,
) -> rquickjs::Result<TypedArray<'js, u8>> {
    let d: &[u8] = data.as_ref();
    let k: &[u8] = key.as_ref();
    let v: &[u8] = iv.as_ref();
    match aes_encrypt_bytes(d, &mode, k, v) {
        Ok(out) => TypedArray::<u8>::new(ctx, out),
        Err(msg) => Err(Exception::throw_message(&ctx, &msg)),
    }
}

fn host_rsa_encrypt<'js>(
    ctx: Ctx<'js>,
    data: TypedArray<'js, u8>,
    pem: String,
) -> rquickjs::Result<TypedArray<'js, u8>> {
    let d: &[u8] = data.as_ref();
    match rsa_encrypt_no_padding(d, &pem) {
        Ok(out) => TypedArray::<u8>::new(ctx, out),
        Err(msg) => Err(Exception::throw_message(&ctx, &msg)),
    }
}

fn host_zlib_inflate<'js>(
    ctx: Ctx<'js>,
    data: TypedArray<'js, u8>,
) -> rquickjs::Result<TypedArray<'js, u8>> {
    let d: &[u8] = data.as_ref();
    match zlib_inflate_bytes(d) {
        Ok(out) => TypedArray::<u8>::new(ctx, out),
        Err(msg) => Err(Exception::throw_message(&ctx, &msg)),
    }
}

fn host_zlib_deflate<'js>(
    ctx: Ctx<'js>,
    data: TypedArray<'js, u8>,
) -> rquickjs::Result<TypedArray<'js, u8>> {
    let d: &[u8] = data.as_ref();
    match zlib_deflate_bytes(d) {
        Ok(out) => TypedArray::<u8>::new(ctx, out),
        Err(msg) => Err(Exception::throw_message(&ctx, &msg)),
    }
}

fn build_api_info_with_sources(rec: &UserApiRecord, sources: &Value) -> Value {
    json!({
        "id": rec.id,
        "name": rec.name,
        "description": rec.description,
        "version": rec.version,
        "author": rec.author,
        "homepage": rec.homepage,
        "allowShowUpdateAlert": rec.allow_show_update_alert,
        "sources": sources,
    })
}

pub fn parse_script_info(raw: &str) -> ParsedScriptInfo {
    let mut name = String::new();
    let mut description = String::new();
    let mut version = String::new();
    let mut author = String::new();
    let mut homepage = String::new();

    if let Some(start) = raw.find("/*") {
        if let Some(rel_end) = raw[start + 2..].find("*/") {
            let block = &raw[start + 2..start + 2 + rel_end];
            for line in block.lines() {
                let cleaned = line.trim().trim_start_matches('*').trim();
                if let Some(val) = cleaned.strip_prefix("@name") {
                    if name.is_empty() {
                        name = val.trim().to_string();
                    }
                } else if let Some(val) = cleaned.strip_prefix("@description") {
                    if description.is_empty() {
                        description = val.trim().to_string();
                    }
                } else if let Some(val) = cleaned.strip_prefix("@version") {
                    if version.is_empty() {
                        version = val.trim().to_string();
                    }
                } else if let Some(val) = cleaned.strip_prefix("@author") {
                    if author.is_empty() {
                        author = val.trim().to_string();
                    }
                } else if let Some(val) = cleaned.strip_prefix("@homepage") {
                    if homepage.is_empty() {
                        homepage = val.trim().to_string();
                    }
                }
            }
        }
    }

    if name.chars().count() > 64 {
        name = name.chars().take(64).collect();
    }
    ParsedScriptInfo {
        name,
        description,
        version,
        author,
        homepage,
    }
}

pub fn compress_script(raw: &str) -> Result<String, String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(raw.as_bytes())
        .map_err(|e| format!("zlib deflate error: {e}"))?;
    let bytes = encoder
        .finish()
        .map_err(|e| format!("zlib finish error: {e}"))?;
    Ok(format!("gz_{}", BASE64.encode(bytes)))
}

pub fn decompress_script(stored: &str) -> Result<String, String> {
    if let Some(b64) = stored.strip_prefix("gz_") {
        let compressed = BASE64
            .decode(b64.trim().as_bytes())
            .map_err(|e| format!("invalid base64 script: {e}"))?;
        let raw_bytes = zlib_inflate_bytes(&compressed)?;
        String::from_utf8(raw_bytes).map_err(|e| format!("script utf8 decode failed: {e}"))
    } else {
        Ok(stored.to_string())
    }
}

fn zlib_deflate_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .map_err(|e| format!("zlib deflate write failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("zlib deflate finish failed: {e}"))
}

fn zlib_inflate_bytes(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    if ZlibDecoder::new(data).read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Ok(out);
    }
    out.clear();
    if GzDecoder::new(data).read_to_end(&mut out).is_ok() && !out.is_empty() {
        return Ok(out);
    }
    out.clear();
    DeflateDecoder::new(data)
        .read_to_end(&mut out)
        .map_err(|e| format!("zlib inflate failed: {e}"))?;
    Ok(out)
}

fn verify_lyric_info(val: &Value) -> Result<(), String> {
    if !val.is_object() {
        return Err("Lyric response must be an object".to_string());
    }
    let check_len = |key: &str, max_len: usize, inclusive: bool| -> Result<(), String> {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            let len = s.chars().count();
            let bad = if inclusive { len > max_len } else { len >= max_len };
            if bad {
                return Err(format!("Lyric field `{key}` exceeded max length ({len})"));
            }
        }
        Ok(())
    };
    check_len("lyric", 51_200, true)?;
    check_len("ttml", 524_288, true)?;
    check_len("tlyric", 5_120, false)?;
    check_len("rlyric", 5_120, false)?;
    check_len("lxlyric", 8_192, false)?;
    Ok(())
}

fn encrypt_pkcs7<E: BlockEncryptMut>(enc: E, data: &[u8]) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; data.len() + 16];
    buf[..data.len()].copy_from_slice(data);
    let len = enc
        .encrypt_padded_mut::<Pkcs7>(&mut buf, data.len())
        .map_err(|_| "PKCS7 padding failed".to_string())?
        .len();
    buf.truncate(len);
    Ok(buf)
}

fn aes_encrypt_bytes(data: &[u8], mode: &str, key: &[u8], iv: &[u8]) -> Result<Vec<u8>, String> {
    let m = mode.trim().to_ascii_lowercase();
    let is_ecb = m.contains("ecb");
    let is_cbc = m.contains("cbc") || (!is_ecb && !iv.is_empty());

    match (key.len(), is_cbc, is_ecb) {
        (16, true, _) => cbc::Encryptor::<Aes128>::new_from_slices(key, iv)
            .map_err(|e| format!("AES-128-CBC key/iv error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        (24, true, _) => cbc::Encryptor::<Aes192>::new_from_slices(key, iv)
            .map_err(|e| format!("AES-192-CBC key/iv error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        (32, true, _) => cbc::Encryptor::<Aes256>::new_from_slices(key, iv)
            .map_err(|e| format!("AES-256-CBC key/iv error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        (16, false, _) => ecb::Encryptor::<Aes128>::new_from_slice(key)
            .map_err(|e| format!("AES-128-ECB key error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        (24, false, _) => ecb::Encryptor::<Aes192>::new_from_slice(key)
            .map_err(|e| format!("AES-192-ECB key error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        (32, false, _) => ecb::Encryptor::<Aes256>::new_from_slice(key)
            .map_err(|e| format!("AES-256-ECB key error: {e}"))
            .and_then(|enc| encrypt_pkcs7(enc, data)),
        _ => Err(format!("Unsupported AES key length: {} bytes", key.len())),
    }
}

fn rsa_encrypt_no_padding(data: &[u8], pem: &str) -> Result<Vec<u8>, String> {
    let der = decode_pem_body(pem)?;
    let (n, e) = parse_rsa_public_key_der(&der)?;
    let modulus_bytes = ((n.bits() as usize) + 7) / 8;
    if modulus_bytes == 0 || data.len() > modulus_bytes {
        return Err("RSA input length exceeds modulus size".to_string());
    }

    let mut padded = vec![0u8; modulus_bytes];
    padded[modulus_bytes - data.len()..].copy_from_slice(data);

    let m = BigUint::from_bytes_be(&padded);
    if m >= n {
        return Err("RSA message integer >= modulus".to_string());
    }
    let c = m.modpow(&e, &n);
    let raw = c.to_bytes_be();
    if raw.len() >= modulus_bytes {
        Ok(raw[raw.len() - modulus_bytes..].to_vec())
    } else {
        let mut out = vec![0u8; modulus_bytes];
        out[modulus_bytes - raw.len()..].copy_from_slice(&raw);
        Ok(out)
    }
}

fn decode_pem_body(pem: &str) -> Result<Vec<u8>, String> {
    let b64: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-----"))
        .collect();
    if b64.is_empty() {
        return Err("Empty PEM key".to_string());
    }
    BASE64
        .decode(b64.as_bytes())
        .map_err(|e| format!("Invalid PEM base64: {e}"))
}

fn parse_rsa_public_key_der(der: &[u8]) -> Result<(BigUint, BigUint), String> {
    let (tag, body, _) = read_der_tlv(der)?;
    if tag != 0x30 {
        return Err("Expected DER SEQUENCE".to_string());
    }
    let (first_tag, first_body, rest) = read_der_tlv(body)?;
    if first_tag == 0x02 {
        // PKCS#1 RSAPublicKey: SEQUENCE { n INTEGER, e INTEGER }
        let n = BigUint::from_bytes_be(first_body);
        let (e_tag, e_body, _) = read_der_tlv(rest)?;
        if e_tag != 0x02 {
            return Err("Expected RSA exponent INTEGER".to_string());
        }
        let e = BigUint::from_bytes_be(e_body);
        return Ok((n, e));
    }
    if first_tag == 0x30 {
        // X.509 SPKI: SEQUENCE { AlgorithmIdentifier SEQUENCE, subjectPublicKey BIT STRING }
        let (bit_tag, bit_body, _) = read_der_tlv(rest)?;
        if bit_tag != 0x03 || bit_body.is_empty() {
            return Err("Expected SPKI BIT STRING".to_string());
        }
        // Skip leading unused-bits count byte
        return parse_rsa_public_key_der(&bit_body[1..]);
    }
    Err(format!("Unsupported DER RSA key structure (tag 0x{first_tag:02x})"))
}

fn read_der_tlv(input: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    if input.len() < 2 {
        return Err("Truncated DER element".to_string());
    }
    let tag = input[0];
    let len_byte = input[1];
    let (len, hdr_len) = if len_byte & 0x80 == 0 {
        (len_byte as usize, 2usize)
    } else {
        let count = (len_byte & 0x7f) as usize;
        if count == 0 || count > 4 || input.len() < 2 + count {
            return Err("Invalid DER length encoding".to_string());
        }
        let mut len = 0usize;
        for &b in &input[2..2 + count] {
            len = (len << 8) | (b as usize);
        }
        (len, 2 + count)
    };
    if input.len() < hdr_len + len {
        return Err("DER element exceeds input length".to_string());
    }
    let body = &input[hdr_len..hdr_len + len];
    let rest = &input[hdr_len + len..];
    Ok((tag, body, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn aes_and_meta_parser_work() {
        let enc = aes_encrypt_bytes(b"hello", "aes-128-ecb", b"0123456789abcdef", b"").unwrap();
        assert_eq!(enc.len(), 16);

        let meta = parse_script_info("/**\n * @name TestApi\n * @version v1.0.0\n * @author me\n */");
        assert_eq!(meta.name, "TestApi");
        assert_eq!(meta.version, "v1.0.0");
        assert_eq!(meta.author, "me");

        let gz = compress_script("console.log(1)").unwrap();
        assert!(gz.starts_with("gz_"));
        assert_eq!(decompress_script(&gz).unwrap(), "console.log(1)");
    }

    #[test]
    fn rsa_spki_and_dev_user_apis_load_in_quickjs() {
        // Test QuickJS + bootstrap + SPKI RSA + Buffer + URL against real dev-data/user_api.json if present
        let dev_user_api = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("dev-data")
            .join("user_api.json");
        if !dev_user_api.is_file() {
            return;
        }
        let storage = Arc::new(AppStorage::init().expect("storage init"));
        let http = Arc::new(HttpBridge::new());
        let mgr = UserApiManager::new(storage.clone(), http);
        let apis = storage.get_user_apis();
        assert!(!apis.is_empty(), "expected dev-data/user_api.json entries");

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            for api in &apis {
                let res = mgr.set_user_api(&api.id).await.expect("set_user_api");
                eprintln!(
                    "[user_api test] {} ({}) => status={}, msg={:?}, sources={:?}",
                    api.id,
                    api.name,
                    res.status,
                    res.message,
                    res.api_info
                        .as_ref()
                        .and_then(|i| i.get("sources"))
                        .and_then(|s| s.as_object())
                        .map(|m| m.keys().cloned().collect::<Vec<_>>())
                );
            }
            let active = mgr
                .set_user_api("user_api_410_1796614872272")
                .await
                .expect("active user_api");
            assert!(
                active.status,
                "active user_api failed: {:?}",
                active.message
            );
        });
    }
}
