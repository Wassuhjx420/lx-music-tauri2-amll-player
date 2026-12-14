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

        let (cancel_rx, _cancel_guard) = if let Some(id) = req_id {
            let (tx, rx) = oneshot::channel();
            self.cancels.insert(id, tx);
            (Some((id, rx)), Some(CancelGuard(&self.cancels, id)))
        } else {
            (None, None)
        };

        let send_fut = req_builder.send();
        let resp = if let Some((id, rx)) = cancel_rx {
            let res = tokio::select! {
                _ = rx => {
                    self.cancels.remove(&id);
                    return Err("CANCELED:Request canceled".to_string());
                }
                r = send_fut => r,
            };
            self.cancels.remove(&id);
            res
        } else {
            send_fut.await
        };

        let resp = resp.map_err(|e| {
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

        let raw_bytes = resp
            .bytes()
            .await
            .map_err(|e| {
                if e.is_timeout() {
                    format!("ETIMEDOUT:{e}")
                } else {
                    format!("UNACHIEVABLE:{e}")
                }
            })?
            .to_vec();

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
}
