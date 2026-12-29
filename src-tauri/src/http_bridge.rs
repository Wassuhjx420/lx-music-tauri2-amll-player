use dashmap::DashMap;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use parking_lot::RwLock;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, Method, Proxy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

const MAX_HTTP_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

fn append_response_chunk(raw_bytes: &mut Vec<u8>, chunk: &[u8]) -> Result<(), String> {
    if raw_bytes.len().saturating_add(chunk.len()) > MAX_HTTP_RESPONSE_BYTES {
        return Err(format!(
            "RESPONSE_TOO_LARGE:Response exceeds {MAX_HTTP_RESPONSE_BYTES} bytes"
        ));
    }
    raw_bytes.extend_from_slice(chunk);
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub host: String,
    pub port: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponsePayload {
    pub status_code: u16,
    pub status_message: String,
    pub headers: HashMap<String, Value>,
    pub raw_bytes: Vec<u8>,
}

pub struct HttpBridge {
    default_client: Client,
    proxy_client: RwLock<Option<(String, Client)>>,
    cancels: Arc<DashMap<u64, oneshot::Sender<()>>>,
}

impl HttpBridge {
    pub fn new() -> Self {
        let default_client = Self::build_client(None).expect("failed to build reqwest client");
        Self {
            default_client,
            proxy_client: RwLock::new(None),
            cancels: Arc::new(DashMap::new()),
        }
    }

    fn build_client(proxy: Option<&ProxyConfig>) -> Result<Client, String> {
        let mut builder = Client::builder()
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::limited(10))
            .gzip(true)
            .deflate(true)
            .brotli(true);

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
        } else {
            builder = builder.no_proxy();
        }

        builder.build().map_err(|e| format!("Build client failed: {e}"))
    }

    pub fn client_for_proxy(&self, proxy: Option<&ProxyConfig>) -> Result<Client, String> {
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

    pub fn cancel(&self, req_id: u64) {
        if let Some((_, tx)) = self.cancels.remove(&req_id) {
            let _ = tx.send(());
        }
    }

    pub async fn execute(
        &self,
        req_id: Option<u64>,
        url: String,
        method: String,
        headers: HashMap<String, Value>,
        body: Option<Value>,
        form: Option<Value>,
        form_data: Option<Value>,
        timeout_ms: Option<u64>,
        proxy: Option<ProxyConfig>,
    ) -> Result<HttpResponsePayload, String> {
        let client = self.client_for_proxy(proxy.as_ref())?;
        let method = Method::from_str(&method.to_uppercase())
            .map_err(|e| format!("Invalid method {method}: {e}"))?;

        let timeout = Duration::from_millis(timeout_ms.unwrap_or(15000).clamp(1000, 120_000));
        let mut req_builder = client.request(method, &url).timeout(timeout);

        let mut header_map = HeaderMap::new();
        for (k, v) in headers {
            if let Ok(name) = HeaderName::from_bytes(k.as_bytes()) {
                let val_str = match v {
                    Value::String(s) => s,
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    Value::Null => continue,
                    other => other.to_string(),
                };
                if let Ok(hv) = HeaderValue::from_str(&val_str) {
                    header_map.insert(name, hv);
                }
            }
        }
        req_builder = req_builder.headers(header_map);

        if let Some(b) = body {
            match b {
                Value::Null => {}
                Value::String(s) => {
                    req_builder = req_builder.body(s);
                }
                Value::Array(arr) if arr.iter().all(|v| v.as_u64().is_some_and(|n| n <= 255)) => {
                    let bytes: Vec<u8> = arr.into_iter().filter_map(|v| v.as_u64().map(|n| n as u8)).collect();
                    req_builder = req_builder.body(bytes);
                }
                other => {
                    req_builder = req_builder.json(&other);
                }
            }
        } else if let Some(f) = form {
            if !f.is_null() {
                if let Some(obj) = f.as_object() {
                    let pairs: Vec<(String, String)> = obj
                        .iter()
                        .map(|(k, v)| {
                            let val = match v {
                                Value::String(s) => s.clone(),
                                Value::Null => String::new(),
                                other => other.to_string(),
                            };
                            (k.clone(), val)
                        })
                        .collect();
                    req_builder = req_builder.form(&pairs);
                } else if let Some(s) = f.as_str() {
                    req_builder = req_builder
                        .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                        .body(s.to_string());
                }
            }
        } else if let Some(fd) = form_data {
            if let Some(obj) = fd.as_object() {
                let mut multipart = reqwest::multipart::Form::new();
                for (k, v) in obj {
                    let val = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    multipart = multipart.text(k.clone(), val);
                }
                req_builder = req_builder.multipart(multipart);
            }
        }

        struct CancelGuard<'a>(&'a DashMap<u64, oneshot::Sender<()>>, u64);
        impl Drop for CancelGuard<'_> {
            fn drop(&mut self) {
                self.0.remove(&self.1);
            }
        }

        let (mut cancel_rx, _cancel_guard) = if let Some(id) = req_id {
            let (tx, rx) = oneshot::channel();
            self.cancels.insert(id, tx);
            (Some((id, rx)), Some(CancelGuard(&self.cancels, id)))
        } else {
            (None, None)
        };

        let send_fut = req_builder.send();
        let resp = if let Some((_, ref mut rx)) = cancel_rx {
            let res = tokio::select! {
                _ = &mut *rx => {
                    return Err("CANCELED:Request canceled".to_string());
                }
                r = send_fut => r,
            };
            res
        } else {
            send_fut.await
        };

        let mut resp = resp.map_err(|e| {
            if e.is_timeout() {
                format!("ETIMEDOUT:{e}")
            } else if e.is_connect() {
                let msg = e.to_string();
                if msg.contains("dns") || msg.contains("lookup") || msg.contains("resolve") {
                    format!("ENOTFOUND:{msg}")
                } else {
                    format!("UNACHIEVABLE:{msg}")
                }
            } else {
                format!("HTTP_ERR:{e}")
            }
        })?;

        let status = resp.status();
        let status_code = status.as_u16();
        let status_message = status.canonical_reason().unwrap_or("").to_string();

        let mut resp_headers: HashMap<String, Value> = HashMap::new();
        for (name, val) in resp.headers() {
            let key = name.as_str().to_lowercase();
            let val_str = val.to_str().unwrap_or("").to_string();
            if key == "set-cookie" {
                resp_headers
                    .entry(key)
                    .and_modify(|existing| {
                        if let Value::Array(arr) = existing {
                            arr.push(Value::String(val_str.clone()));
                        }
                    })
                    .or_insert_with(|| Value::Array(vec![Value::String(val_str)]));
            } else {
                resp_headers.insert(key, Value::String(val_str));
            }
        }

        let content_length = resp.content_length();
        if content_length.is_some_and(|len| len > MAX_HTTP_RESPONSE_BYTES as u64) {
            return Err(format!(
                "RESPONSE_TOO_LARGE:Response exceeds {MAX_HTTP_RESPONSE_BYTES} bytes"
            ));
        }
        let mut raw_bytes =
            Vec::with_capacity(content_length.unwrap_or(0).min(1024 * 1024) as usize);
        while let Some(chunk) = {
            let chunk_fut = resp.chunk();
            if let Some((_, ref mut rx)) = cancel_rx {
                tokio::select! {
                    _ = &mut *rx => {
                        return Err("CANCELED:Request canceled".to_string());
                    }
                    r = chunk_fut => r,
                }
            } else {
                chunk_fut.await
            }
        }
        .map_err(|e| {
            if e.is_timeout() {
                format!("ETIMEDOUT:{e}")
            } else {
                format!("UNACHIEVABLE:{e}")
            }
        })? {
            append_response_chunk(&mut raw_bytes, &chunk)?;
        }

        Ok(HttpResponsePayload {
            status_code,
            status_message,
            headers: resp_headers,
            raw_bytes,
        })
    }
}

impl HttpBridge {
    async fn execute_logged(
        &self,
        req_id: u64,
        url: String,
        method: Option<String>,
        headers: Option<HashMap<String, Value>>,
        body: Option<Value>,
        form: Option<Value>,
        form_data: Option<Value>,
        timeout: Option<u64>,
        proxy: Option<ProxyConfig>,
        label: &str,
    ) -> Result<HttpResponsePayload, String> {
        let res = self
            .execute(
                Some(req_id),
                url.clone(),
                method.unwrap_or_else(|| "GET".to_string()),
                headers.unwrap_or_default(),
                body,
                form,
                form_data,
                timeout,
                proxy,
            )
            .await;
        #[cfg(debug_assertions)]
        match &res {
            Ok(p) => eprintln!("[{label}] {} -> {} ({} bytes)", url, p.status_code, p.raw_bytes.len()),
            Err(e) => eprintln!("[{label}] {} -> ERR: {}", url, e),
        }
        #[cfg(not(debug_assertions))]
        let _ = label;
        res
    }
}

fn pack_binary_response(payload: HttpResponsePayload) -> Result<Vec<u8>, String> {
    let meta_bytes = serde_json::to_vec(&serde_json::json!({
        "statusCode": payload.status_code,
        "statusMessage": payload.status_message,
        "headers": payload.headers,
    }))
    .map_err(|e| format!("failed to encode response meta: {e}"))?;
    let meta_len = u32::try_from(meta_bytes.len())
        .map_err(|_| "response meta too large".to_string())?;
    let mut frame = Vec::with_capacity(4 + meta_bytes.len() + payload.raw_bytes.len());
    frame.extend_from_slice(&meta_len.to_le_bytes());
    frame.extend_from_slice(&meta_bytes);
    frame.extend_from_slice(&payload.raw_bytes);
    Ok(frame)
}

#[tauri::command]
pub async fn http_request(
    state: tauri::State<'_, Arc<HttpBridge>>,
    req_id: u64,
    url: String,
    method: Option<String>,
    headers: Option<HashMap<String, Value>>,
    body: Option<Value>,
    form: Option<Value>,
    form_data: Option<Value>,
    timeout: Option<u64>,
    proxy: Option<ProxyConfig>,
    _binary: Option<bool>,
) -> Result<HttpResponsePayload, String> {
    state
        .execute_logged(
            req_id,
            url,
            method,
            headers,
            body,
            form,
            form_data,
            timeout,
            proxy,
            "http_request",
        )
        .await
}

#[tauri::command]
pub async fn http_request_bin(
    state: tauri::State<'_, Arc<HttpBridge>>,
    req_id: u64,
    url: String,
    method: Option<String>,
    headers: Option<HashMap<String, Value>>,
    body: Option<Value>,
    form: Option<Value>,
    form_data: Option<Value>,
    timeout: Option<u64>,
    proxy: Option<ProxyConfig>,
    _binary: Option<bool>,
) -> Result<tauri::ipc::Response, String> {
    let payload = state
        .execute_logged(
            req_id,
            url,
            method,
            headers,
            body,
            form,
            form_data,
            timeout,
            proxy,
            "http_request_bin",
        )
        .await?;
    Ok(tauri::ipc::Response::new(pack_binary_response(payload)?))
}

#[tauri::command]
pub async fn http_cancel(state: tauri::State<'_, Arc<HttpBridge>>, req_id: u64) -> Result<(), String> {
    state.cancel(req_id);
    Ok(())
}

#[tauri::command]
pub fn deflate_raw(data: Vec<u8>) -> Result<Vec<u8>, String> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&data).map_err(|e| e.to_string())?;
    encoder.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::DeflateDecoder;
    use std::io::Read;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn response_accumulator_preserves_under_limit_chunks() {
        let mut raw_bytes = Vec::new();
        for chunk in [b"hello".as_slice(), b" ", b"world", b""] {
            append_response_chunk(&mut raw_bytes, chunk).unwrap();
        }
        assert_eq!(raw_bytes, b"hello world");
    }

    #[test]
    fn response_accumulator_accepts_exact_limit_and_rejects_one_byte_over() {
        let mut raw_bytes = vec![b'x'; MAX_HTTP_RESPONSE_BYTES - 1];
        append_response_chunk(&mut raw_bytes, b"y").unwrap();
        append_response_chunk(&mut raw_bytes, b"").unwrap();
        assert_eq!(raw_bytes.len(), MAX_HTTP_RESPONSE_BYTES);

        let err = append_response_chunk(&mut raw_bytes, b"z").unwrap_err();
        assert_eq!(
            err,
            format!("RESPONSE_TOO_LARGE:Response exceeds {MAX_HTTP_RESPONSE_BYTES} bytes")
        );
        assert_eq!(raw_bytes.len(), MAX_HTTP_RESPONSE_BYTES);
        assert_eq!(raw_bytes.last(), Some(&b'y'));
    }

    #[tokio::test]
    async fn execute_rejects_oversized_content_length_without_reading_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (done_tx, done_rx) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let headers = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                MAX_HTTP_RESPONSE_BYTES + 1
            );
            stream.write_all(headers.as_bytes()).await.unwrap();
            // Keep the body open: rejection must not wait for any body bytes.
            let _ = done_rx.await;
        });

        let bridge = HttpBridge::new();
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            bridge.execute(
                None,
                format!("http://{addr}/oversized"),
                "GET".to_string(),
                HashMap::new(),
                None,
                None,
                None,
                Some(10_000),
                None,
            ),
        )
        .await
        .expect("oversized response must be rejected before reading the body");
        assert_eq!(
            result.unwrap_err(),
            format!("RESPONSE_TOO_LARGE:Response exceeds {MAX_HTTP_RESPONSE_BYTES} bytes")
        );
        let _ = done_tx.send(());
        server.await.unwrap();
    }

    #[test]
    fn http_bridge_client_selection_works() {
        let bridge = HttpBridge::new();
        assert!(bridge.client_for_proxy(None).is_ok());
        let empty = ProxyConfig {
            host: String::new(),
            port: String::new(),
        };
        assert!(bridge.client_for_proxy(Some(&empty)).is_ok());
        let valid = ProxyConfig {
            host: "127.0.0.1".to_string(),
            port: "7890".to_string(),
        };
        assert!(bridge.client_for_proxy(Some(&valid)).is_ok());
    }

    #[test]
    fn pack_binary_response_roundtrips_meta_and_body() {
        let mut headers = HashMap::new();
        headers.insert("content-type".to_string(), Value::String("text/html".to_string()));
        let payload = HttpResponsePayload {
            status_code: 200,
            status_message: "OK".to_string(),
            headers,
            raw_bytes: b"<html>ok</html>".to_vec(),
        };
        let frame = pack_binary_response(payload).expect("pack succeeds");
        let meta_len = u32::from_le_bytes(frame[0..4].try_into().unwrap()) as usize;
        let meta: Value = serde_json::from_slice(&frame[4..4 + meta_len]).unwrap();
        assert_eq!(meta["statusCode"], 200);
        assert_eq!(meta["statusMessage"], "OK");
        assert_eq!(meta["headers"]["content-type"], "text/html");
        assert_eq!(&frame[4 + meta_len..], b"<html>ok</html>");
    }

    #[test]
    fn deflate_raw_roundtrips_and_handles_empty() {
        for input in [
            Vec::new(),
            b"hello".to_vec(),
            b"abc123".repeat(512),
        ] {
            let compressed = deflate_raw(input.clone()).expect("deflate succeeds");
            let mut decoder = DeflateDecoder::new(&compressed[..]);
            let mut out = Vec::new();
            decoder.read_to_end(&mut out).expect("inflate succeeds");
            assert_eq!(out, input);
        }
    }

    #[tokio::test]
    async fn execute_gets_status_headers_and_aggregates_set_cookie() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (req_tx, req_rx) = oneshot::channel::<String>();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buf = Vec::new();
            let mut tmp = [0u8; 256];
            loop {
                let n = stream.read(&mut tmp).await.expect("read req");
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let _ = req_tx.send(String::from_utf8_lossy(&buf).into_owned());
            let resp = "HTTP/1.1 201 Created\r\nSet-Cookie: a=1; Path=/\r\nSet-Cookie: b=2; Path=/\r\nX-Mixed-Case: Value\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        });

        let bridge = HttpBridge::new();
        let mut headers = HashMap::new();
        headers.insert("x-test".to_string(), Value::String("1".to_string()));
        let url = format!("http://{addr}/path?q=1");
        let payload = bridge
            .execute(
                None,
                url,
                "get".to_string(),
                headers,
                None,
                None,
                None,
                Some(5000),
                None,
            )
            .await
            .expect("request succeeds");
        assert_eq!(payload.status_code, 201);
        assert_eq!(payload.status_message, "Created");
        assert_eq!(payload.raw_bytes, b"ok");
        assert_eq!(
            payload.headers.get("x-mixed-case").and_then(|v| v.as_str()),
            Some("Value")
        );
        match payload.headers.get("set-cookie") {
            Some(Value::Array(arr)) => {
                assert_eq!(arr.len(), 2);
                assert_eq!(arr[0], "a=1; Path=/");
                assert_eq!(arr[1], "b=2; Path=/");
            }
            other => panic!("unexpected set-cookie header: {other:?}"),
        }

        let req_head = req_rx.await.expect("request captured");
        let lower = req_head.to_ascii_lowercase();
        assert!(lower.starts_with("get /path?q=1 http/"), "req: {req_head}");
        assert!(lower.contains("x-test: 1"), "req: {req_head}");
    }

    #[tokio::test]
    async fn execute_cancel_aborts_during_stalled_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (head_tx, head_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let partial =
                "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nx";
            let _ = stream.write_all(partial.as_bytes()).await;
            let _ = stream.flush().await;
            let _ = head_tx.send(());
            tokio::time::sleep(Duration::from_secs(5)).await;
        });

        let bridge = Arc::new(HttpBridge::new());
        let bridge_cl = Arc::clone(&bridge);
        let url = format!("http://{addr}/stall");
        let handle = tokio::spawn(async move {
            bridge_cl
                .execute(
                    Some(42),
                    url,
                    "GET".to_string(),
                    HashMap::new(),
                    None,
                    None,
                    None,
                    Some(10_000),
                    None,
                )
                .await
        });
        head_rx.await.expect("server sent partial body");
        tokio::time::sleep(Duration::from_millis(50)).await;
        bridge.cancel(42);
        let res = tokio::time::timeout(Duration::from_secs(3), handle)
            .await
            .expect("cancel must not hang")
            .expect("task join");
        let err = res.expect_err("stalled body must be canceled");
        assert!(err.contains("CANCELED"), "got: {err}");
    }

    #[tokio::test]
    async fn execute_rejects_invalid_method_and_unreachable_url() {
        let bridge = HttpBridge::new();
        let err = bridge
            .execute(
                None,
                "http://127.0.0.1:1/".to_string(),
                "BAD METHOD".to_string(),
                HashMap::new(),
                None,
                None,
                None,
                Some(2000),
                None,
            )
            .await
            .unwrap_err();
        assert!(err.contains("Invalid method"), "got: {err}");

        let err = bridge
            .execute(
                None,
                "http://127.0.0.1:1/".to_string(),
                "GET".to_string(),
                HashMap::new(),
                None,
                None,
                None,
                Some(1200),
                None,
            )
            .await
            .unwrap_err();
        assert!(
            err.starts_with("UNACHIEVABLE:")
                || err.starts_with("ETIMEDOUT:")
                || err.starts_with("ENOTFOUND:")
                || err.starts_with("HTTP_ERR:"),
            "got: {err}"
        );
    }
}
