pub mod db;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::State;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFont, IDWriteFontCollection,
    IDWriteLocalizedStrings, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_REGULAR,
    DWRITE_INFORMATIONAL_STRING_FULL_NAME, DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME,
};
use windows_core::{BOOL, PCWSTR};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

const BUILT_IN_THEMES_JSON: &str = include_str!("../../../src/common/theme/index.json");

static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserApiRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub allow_show_update_alert: bool,
    pub script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserApiInfoDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub author: String,
    pub homepage: String,
    pub allow_show_update_alert: bool,
}

impl From<&UserApiRecord> for UserApiInfoDto {
    fn from(r: &UserApiRecord) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            description: r.description.clone(),
            version: r.version.clone(),
            author: r.author.clone(),
            homepage: r.homepage.clone(),
            allow_show_update_alert: r.allow_show_update_alert,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStats {
    pub size: u64,
    pub is_file: bool,
    pub is_dir: bool,
    pub mtime_ms: u64,
}

pub struct AppStorage {
    data_dir: PathBuf,
    portable_mode: bool,
    theme_images_dir: PathBuf,
    built_in_themes: Vec<Value>,
    setting: RwLock<Map<String, Value>>,
    data: RwLock<Map<String, Value>>,
    hot_key: RwLock<Value>,
    user_apis: RwLock<Vec<UserApiRecord>>,
    user_themes: RwLock<Vec<Value>>,
    sound_effect: RwLock<Map<String, Value>>,
}

impl AppStorage {
    pub fn init() -> Result<Self, String> {
        let (data_dir, portable_mode) = resolve_data_dir_with_mode()?;
        fs::create_dir_all(&data_dir)
            .map_err(|e| format!("failed to create data dir {:?}: {e}", data_dir))?;

        let theme_images_dir = data_dir.join("theme_images");
        let _ = fs::create_dir_all(&theme_images_dir);

        let built_in_themes: Vec<Value> = serde_json::from_str(BUILT_IN_THEMES_JSON)
            .map_err(|e| format!("failed to parse built-in themes JSON: {e}"))?;

        let setting = load_setting_map(&data_dir.join("config_v2.json"));
        let data = load_json_object(&data_dir.join("data.json"));
        let hot_key = load_hot_key_value(&data_dir.join("hot_key.json"));
        let user_apis = load_user_apis(&data_dir.join("user_api.json"));
        let user_themes = load_user_themes(&data_dir.join("theme.json"));
        let sound_effect = load_json_object(&data_dir.join("sound_effect.json"));

        Ok(Self {
            data_dir,
            portable_mode,
            theme_images_dir,
            built_in_themes,
            setting: RwLock::new(setting),
            data: RwLock::new(data),
            hot_key: RwLock::new(hot_key),
            user_apis: RwLock::new(user_apis),
            user_themes: RwLock::new(user_themes),
            sound_effect: RwLock::new(sound_effect),
        })
    }

    #[allow(dead_code)]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Returns `true` when data is stored next to the executable (portable mode).
    pub fn is_portable_mode(&self) -> bool {
        self.portable_mode
    }

    #[allow(dead_code)]
    pub fn theme_images_dir(&self) -> &Path {
        &self.theme_images_dir
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("lx.data.db")
    }

    /// Shrinks backend memory: releases OS working set (host + WebView2 children),
    /// and lets the caller-owned SQLite handle release its page cache when `db` is given.
    pub fn trim_memory(&self) {
        trim_backend_memory_sync();
    }

    /// Same as [`Self::trim_memory`] but also shrinks the SQLite in-memory cache.
    pub fn trim_memory_with_db(&self, db: &crate::storage::db::SqliteDb) {
        db.shrink_memory();
        self.trim_memory();
    }

    pub fn get_setting(&self) -> Value {
        Value::Object(self.setting.read().clone())
    }

    pub fn get_setting_str(&self, key: &str) -> String {
        self.setting
            .read()
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string()
    }

    pub fn get_setting_bool(&self, key: &str, default: bool) -> bool {
        self.setting
            .read()
            .get(key)
            .and_then(|v| v.as_bool())
            .unwrap_or(default)
    }

    pub fn get_proxy_config(&self) -> Option<crate::http_bridge::ProxyConfig> {
        let guard = self.setting.read();
        let enabled = guard
            .get("network.proxy.enable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if !enabled {
            return None;
        }
        let host = guard
            .get("network.proxy.host")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if host.is_empty() {
            return None;
        }
        let port = match guard.get("network.proxy.port") {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            _ => String::new(),
        };
        Some(crate::http_bridge::ProxyConfig { host, port })
    }

    pub fn save_setting(&self, patch: Value) -> Result<Value, String> {
        let updated = {
            let mut guard = self.setting.write();
            if let Value::Object(map) = patch {
                // If full `setting` wrapped as `{ version, setting }` was passed, unwrap it.
                if map.contains_key("version") && map.contains_key("setting") {
                    if let Some(Value::Object(inner)) = map.get("setting") {
                        for (k, v) in inner {
                            guard.insert(k.clone(), v.clone());
                        }
                    }
                } else {
                    for (k, v) in map {
                        guard.insert(k, v);
                    }
                }
            }
            ensure_default_download_path(&mut guard);
            Value::Object(guard.clone())
        };

        let disk_payload = json!({
            "version": "2.1.0",
            "setting": updated,
        });
        write_json_atomic(&self.data_dir.join("config_v2.json"), &disk_payload)?;
        Ok(updated)
    }

    pub fn get_data(&self, key: Option<&str>) -> Value {
        let guard = self.data.read();
        match key {
            Some(k) if !k.is_empty() => guard.get(k).cloned().unwrap_or(Value::Null),
            _ => Value::Object(guard.clone()),
        }
    }

    pub fn save_data(&self, key: &str, value: Value) -> Result<(), String> {
        let snapshot = {
            let mut guard = self.data.write();
            if value.is_null() {
                guard.remove(key);
            } else {
                guard.insert(key.to_string(), value);
            }
            Value::Object(guard.clone())
        };
        write_json_atomic(&self.data_dir.join("data.json"), &snapshot)
    }

    pub fn get_hot_key_config(&self) -> Value {
        self.hot_key.read().clone()
    }

    pub fn save_hot_key_config(&self, value: Value) -> Result<(), String> {
        {
            let mut guard = self.hot_key.write();
            *guard = value.clone();
        }
        write_json_atomic(&self.data_dir.join("hot_key.json"), &value)
    }

    pub fn get_themes(&self) -> Value {
        let user_themes = self.user_themes.read().clone();
        json!({
            "themes": self.built_in_themes,
            "userThemes": user_themes,
            "dataPath": path_to_clean_string(&self.theme_images_dir),
        })
    }

    pub fn save_theme(&self, theme: Value) -> Result<(), String> {
        let Some(id) = theme.get("id").and_then(|v| v.as_str()).map(str::to_string) else {
            return Err("theme missing string id".to_string());
        };
        let snapshot = {
            let mut guard = self.user_themes.write();
            if let Some(existing) = guard
                .iter_mut()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(id.as_str()))
            {
                *existing = theme;
            } else {
                guard.push(theme);
            }
            json!({ "themes": &*guard })
        };
        write_json_atomic(&self.data_dir.join("theme.json"), &snapshot)
    }

    pub fn remove_theme(&self, id: &str) -> Result<(), String> {
        let snapshot = {
            let mut guard = self.user_themes.write();
            guard.retain(|t| t.get("id").and_then(|v| v.as_str()) != Some(id));
            json!({ "themes": &*guard })
        };
        write_json_atomic(&self.data_dir.join("theme.json"), &snapshot)
    }

    pub fn get_user_apis(&self) -> Vec<UserApiRecord> {
        self.user_apis.read().clone()
    }

    pub fn get_user_api_info_list(&self) -> Vec<UserApiInfoDto> {
        self.user_apis.read().iter().map(UserApiInfoDto::from).collect()
    }

    pub fn save_user_apis(&self, list: Vec<UserApiRecord>) -> Result<(), String> {
        let snapshot = json!({ "userApis": &list });
        {
            let mut guard = self.user_apis.write();
            *guard = list;
        }
        write_json_atomic(&self.data_dir.join("user_api.json"), &snapshot)
    }

    pub fn get_sound_effect_key(&self, key: &str) -> Value {
        self.sound_effect
            .read()
            .get(key)
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()))
    }

    pub fn save_sound_effect_key(&self, key: &str, value: Value) -> Result<(), String> {
        let snapshot = {
            let mut guard = self.sound_effect.write();
            guard.insert(key.to_string(), value);
            Value::Object(guard.clone())
        };
        write_json_atomic(&self.data_dir.join("sound_effect.json"), &snapshot)
    }

    pub fn should_use_dark_colors(&self) -> bool {
        read_windows_dark_theme().unwrap_or(false)
    }

    pub fn get_init_state(&self) -> Value {
        let is_dark = self.should_use_dark_colors();
        let setting = self.setting.read();
        let theme_id = setting
            .get("theme.id")
            .and_then(|v| v.as_str())
            .unwrap_or("green");
        let light_id = setting
            .get("theme.lightId")
            .and_then(|v| v.as_str())
            .unwrap_or("green");
        let dark_id = setting
            .get("theme.darkId")
            .and_then(|v| v.as_str())
            .unwrap_or("black");

        let resolved_id = if theme_id == "auto" {
            if is_dark {
                dark_id
            } else {
                light_id
            }
        } else {
            theme_id
        };

        let user_themes = self.user_themes.read();
        let theme_val = self
            .built_in_themes
            .iter()
            .chain(user_themes.iter())
            .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(resolved_id))
            .or_else(|| {
                let fallback_id = if theme_id == "auto" && is_dark {
                    "black"
                } else {
                    "green"
                };
                self.built_in_themes
                    .iter()
                    .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(fallback_id))
            });

        let mut colors = Map::new();
        if let Some(theme) = theme_val {
            if let Some(cfg) = theme.get("config").and_then(|v| v.as_object()) {
                if let Some(tc) = cfg.get("themeColors").and_then(|v| v.as_object()) {
                    for (k, v) in tc {
                        colors.insert(k.clone(), v.clone());
                    }
                }
                if let Some(ext) = cfg.get("extInfo").and_then(|v| v.as_object()) {
                    for (k, v) in ext {
                        colors.insert(k.clone(), v.clone());
                    }
                }
            }
        }

        // Window uses `transparent: false`, so disableTransparent (`dt: true`) avoids
        // unbacked alpha/black artifacts in WebView2.
        json!({
            "os": "win32",
            "shouldUseDarkColors": is_dark,
            "dt": true,
            "theme": {
                "colors": Value::Object(colors),
            }
        })
    }

    pub fn get_system_fonts(&self) -> Vec<String> {
        read_windows_system_fonts()
    }

    pub fn get_system_font_families(&self) -> Vec<SystemFontFamilyInfo> {
        read_windows_system_font_families()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFontFaceInfo {
    pub weight: u16,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemFontFamilyInfo {
    pub family: String,
    pub label_zh: String,
    pub label_tw: String,
    pub supports_latin: bool,
    pub supports_cjk: bool,
    pub faces: Vec<SystemFontFaceInfo>,
}

/// Detects portable mode markers next to the executable.
/// Markers: a `portable` file, a `portable.txt` file, or an existing `LxDatas` directory.
fn detect_portable_data_dir(exe_dir: &Path) -> Option<PathBuf> {
    if exe_dir.join("portable").is_file()
        || exe_dir.join("portable.txt").is_file()
        || exe_dir.join("LxDatas").is_dir()
    {
        Some(exe_dir.join("LxDatas"))
    } else {
        None
    }
}

/// Resolves the data directory and reports whether portable mode is active.
/// Priority: `LX_DATA_DIR` -> `dev-data` -> portable markers -> default AppData dir.
fn resolve_data_dir_with_mode() -> Result<(PathBuf, bool), String> {
    if let Ok(env_dir) = std::env::var("LX_DATA_DIR") {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return Ok((PathBuf::from(trimmed), false));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        let direct = cwd.join("dev-data");
        if direct.is_dir() {
            return Ok((direct, false));
        }
        if let Some(parent) = cwd.parent() {
            let up = parent.join("dev-data");
            if up.is_dir() {
                return Ok((up, false));
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(mut dir) = exe.parent() {
            let exe_dir = dir.to_path_buf();
            for _ in 0..4 {
                let candidate = dir.join("dev-data");
                if candidate.is_dir() {
                    return Ok((candidate, false));
                }
                match dir.parent() {
                    Some(p) => dir = p,
                    None => break,
                }
            }
            if let Some(portable_dir) = detect_portable_data_dir(&exe_dir) {
                return Ok((portable_dir, true));
            }
        }
    }

    let base = dirs::data_dir().ok_or_else(|| "cannot locate APPDATA directory".to_string())?;
    Ok((
        base.join("cn.toside.music.desktop").join("LxDatas"),
        false,
    ))
}

fn path_to_clean_string(path: &Path) -> String {
    let s = path.to_string_lossy().to_string();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

pub fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create dir {:?}: {e}", parent))?;
    }
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("failed to serialize JSON for {:?}: {e}", path))?;
    write_bytes_atomic(path, &bytes)
}

pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create dir {:?}: {e}", parent))?;
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("data.tmp");
    let tmp_path = path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"));

    {
        let mut f = fs::File::create(&tmp_path)
            .map_err(|e| format!("failed to create temp file {:?}: {e}", tmp_path))?;
        f.write_all(bytes)
            .map_err(|e| format!("failed to write temp file {:?}: {e}", tmp_path))?;
        f.flush()
            .map_err(|e| format!("failed to flush temp file {:?}: {e}", tmp_path))?;
    }

    // Retry briefly on Windows sharing contention
    for attempt in 0..3 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(_) if attempt < 2 => {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("failed to rename {:?} -> {:?}: {e}", tmp_path, path));
            }
        }
    }
    Ok(())
}

fn read_json_file(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    let trimmed = text.trim_start_matches('\u{feff}');
    serde_json::from_str(trimmed).ok()
}

fn load_json_object(path: &Path) -> Map<String, Value> {
    match read_json_file(path) {
        Some(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

fn load_setting_map(path: &Path) -> Map<String, Value> {
    let mut map = default_setting_map();
    if let Some(Value::Object(root)) = read_json_file(path) {
        let src = match root.get("setting") {
            Some(Value::Object(inner)) => inner,
            _ => &root,
        };
        for (k, v) in src {
            map.insert(k.clone(), v.clone());
        }
        migrate_legacy_lyric_fonts(src, &mut map);
    }
    ensure_default_download_path(&mut map);
    map
}

fn migrate_legacy_lyric_fonts(src: &Map<String, Value>, map: &mut Map<String, Value>) {
    let has_explicit_latin = src.contains_key("common.fontLatin");
    let has_explicit_cjk = src.contains_key("common.fontCjk");
    let has_explicit_w_latin = src.contains_key("common.fontWeightLatin");
    let has_explicit_w_cjk = src.contains_key("common.fontWeightCjk");

    if let Some(legacy_weight) = src.get("common.fontWeight").and_then(|v| v.as_f64()) {
        let clamped = (legacy_weight.round() as i64).clamp(100, 900);
        if !has_explicit_w_latin {
            map.insert("common.fontWeightLatin".to_string(), json!(clamped));
        }
        if !has_explicit_w_cjk {
            map.insert("common.fontWeightCjk".to_string(), json!(clamped));
        }
    }

    if !has_explicit_latin && !has_explicit_cjk {
        let legacy_font = src
            .get("common.font")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !legacy_font.is_empty() {
            let families = read_windows_system_font_families();
            let mut latin = String::new();
            let mut cjk = String::new();
            for part in legacy_font.split(',') {
                let token = part.trim().trim_matches('"').trim();
                if token.is_empty() {
                    continue;
                }
                if let Some(info) = match_legacy_font_family(token, &families) {
                    if info.supports_cjk && cjk.is_empty() {
                        cjk = info.family.clone();
                    } else if info.supports_latin && !info.supports_cjk && latin.is_empty() {
                        latin = info.family.clone();
                    }
                } else {
                    let normalized = strip_font_style_suffix(token);
                    if !normalized.is_empty() {
                        if has_cjk_chars(&normalized) && cjk.is_empty() {
                            cjk = normalized;
                        } else if latin.is_empty() {
                            latin = normalized;
                        }
                    }
                }
            }
            if !latin.is_empty() {
                map.insert("common.fontLatin".to_string(), Value::String(latin));
            }
            if !cjk.is_empty() {
                map.insert("common.fontCjk".to_string(), Value::String(cjk));
            }
        }
    }
}

fn ensure_default_download_path(map: &mut Map<String, Value>) {
    let current = map
        .get("download.savePath")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if current.is_empty() {
        let fallback = dirs::desktop_dir()
            .or_else(dirs::download_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        map.insert(
            "download.savePath".to_string(),
            Value::String(path_to_clean_string(&fallback)),
        );
    }
}

fn load_hot_key_value(path: &Path) -> Value {
    if let Some(val) = read_json_file(path) {
        if val.get("local").is_some() && val.get("global").is_some() {
            return val;
        }
    }
    default_hot_key_value()
}

fn load_user_apis(path: &Path) -> Vec<UserApiRecord> {
    let Some(val) = read_json_file(path) else {
        return Vec::new();
    };
    let Some(arr) = val.get("userApis").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| serde_json::from_value::<UserApiRecord>(item.clone()).ok())
        .collect()
}

fn load_user_themes(path: &Path) -> Vec<Value> {
    let Some(val) = read_json_file(path) else {
        return Vec::new();
    };
    val.get("themes")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
}

fn default_hot_key_value() -> Value {
    json!({
        "local": {
            "enable": true,
            "keys": {
                "mod+arrowleft": { "type": "win_main", "name": "player_prev", "action": "player_prev" },
                "mod+arrowright": { "type": "win_main", "name": "player_next", "action": "player_next" },
                "f1": { "type": "win_main", "name": "common_focus_search_input", "action": "common_focus_search_input" }
            }
        },
        "global": {
            "enable": false,
            "keys": {
                "mod+alt+f5": { "type": "win_main", "name": "player_toggle_play", "action": "player_toggle_play" },
                "mod+alt+arrowleft": { "type": "win_main", "name": "player_prev", "action": "player_prev" },
                "mod+alt+arrowright": { "type": "win_main", "name": "player_next", "action": "player_next" },
                "mod+alt+arrowup": { "type": "win_main", "name": "player_volume_up", "action": "player_volume_up" },
                "mod+alt+arrowdown": { "type": "win_main", "name": "player_volume_down", "action": "player_volume_down" },
                "mod+alt+0": { "type": "win_lyric", "name": "desktop_lyric_toggle_visible", "action": "desktop_lyric_toggle_visible" },
                "mod+alt+-": { "type": "win_lyric", "name": "desktop_lyric_toggle_lock", "action": "desktop_lyric_toggle_lock" },
                "mod+alt+=": { "type": "win_lyric", "name": "desktop_lyric_toggle_always_top", "action": "desktop_lyric_toggle_always_top" }
            }
        }
    })
}

fn default_setting_map() -> Map<String, Value> {
    serde_json::from_str::<Map<String, Value>>(
        r#"{
        "version": "2.1.0",
        "common.windowSizeId": 3,
        "common.windowWidth": 0,
        "common.windowHeight": 0,
        "common.windowMaximized": false,
        "common.fontSize": 16,
        "common.startInFullscreen": false,
        "common.langId": null,
        "common.apiSource": "temp",
        "common.sourceNameType": "alias",
        "common.font": "",
        "common.fontWeight": 400,
        "common.fontLatin": "",
        "common.fontCjk": "",
        "common.fontWeightLatin": 400,
        "common.fontWeightCjk": 400,
        "common.isShowAnimation": true,
        "common.randomAnimate": false,
        "common.isAgreePact": true,
        "common.controlBtnPosition": "right",
        "common.playBarProgressStyle": "middle",
        "common.miniLyricAlwaysShow": false,
        "common.transparentWindow": false,
        "common.tryAutoUpdate": false,
        "common.showChangeLog": true,
        "common.showFpsMonitor": false,

        "player.startupAutoPlay": false,
        "player.togglePlayMethod": "listLoop",
        "player.playQuality": "128k",
        "player.isShowTaskProgess": true,
        "player.isShowStatusBarLyric": false,
        "player.volume": 1,
        "player.powerSaveBlocker": true,
        "player.isMute": false,
        "player.playbackRate": 1,
        "player.preservesPitch": true,
        "player.isMaxOutputChannelCount": false,
        "player.mediaDeviceId": "default",
        "player.wasapiExclusive": false,
        "player.isMediaDeviceRemovedStopPlay": false,
        "player.isShowLyricTranslation": false,
        "player.isShowLyricRoma": false,
        "player.isSwapLyricTranslationAndRoma": false,
        "player.isS2t": false,
        "player.isPlayLxlrc": true,
        "player.isSavePlayTime": false,
        "player.audioVisualization": false,
        "player.waitPlayEndStop": true,
        "player.waitPlayEndStopTime": "",
        "player.autoSkipOnError": true,
        "player.isAutoCleanPlayedList": false,
        "lyric.apple.authorization": "",
        "lyric.apple.mediaUserToken": "",
        "lyric.apple.storefront": "cn",
        "lyric.artistMappings": "{}",
        "lyric.autoMatchTranslation": true,
        "player.coverOverrides": "{}",
        "player.soundEffect.convolution.fileName": "",
        "player.soundEffect.convolution.mainGain": 10,
        "player.soundEffect.convolution.sendGain": 0,
        "player.soundEffect.biquadFilter.hz31": 0,
        "player.soundEffect.biquadFilter.hz62": 0,
        "player.soundEffect.biquadFilter.hz125": 0,
        "player.soundEffect.biquadFilter.hz250": 0,
        "player.soundEffect.biquadFilter.hz500": 0,
        "player.soundEffect.biquadFilter.hz1000": 0,
        "player.soundEffect.biquadFilter.hz2000": 0,
        "player.soundEffect.biquadFilter.hz4000": 0,
        "player.soundEffect.biquadFilter.hz8000": 0,
        "player.soundEffect.biquadFilter.hz16000": 0,
        "player.soundEffect.panner.enable": false,
        "player.soundEffect.panner.soundR": 5,
        "player.soundEffect.panner.speed": 25,
        "player.soundEffect.pitchShifter.playbackRate": 1,

        "playDetail.isZoomActiveLrc": false,
        "playDetail.isShowLyricProgressSetting": false,
        "playDetail.style.fontSize": 140,
        "playDetail.style.align": "left",
        "playDetail.bgMode": "dynamic",
        "playDetail.isDelayScroll": true,

        "desktopLyric.enable": false,
        "desktopLyric.isLock": false,
        "desktopLyric.isAlwaysOnTop": false,
        "desktopLyric.isAlwaysOnTopLoop": false,
        "desktopLyric.isShowTaskbar": false,
        "desktopLyric.audioVisualization": false,
        "desktopLyric.fullscreenHide": true,
        "desktopLyric.pauseHide": true,
        "desktopLyric.width": 450,
        "desktopLyric.height": 300,
        "desktopLyric.x": null,
        "desktopLyric.y": null,
        "desktopLyric.isLockScreen": true,
        "desktopLyric.isDelayScroll": true,
        "desktopLyric.scrollAlign": "center",
        "desktopLyric.isHoverHide": false,
        "desktopLyric.direction": "horizontal",
        "desktopLyric.style.align": "center",
        "desktopLyric.style.font": "",
        "desktopLyric.style.fontSize": 20,
        "desktopLyric.style.lineGap": 15,
        "desktopLyric.style.lyricUnplayColor": "rgba(255, 255, 255, 1)",
        "desktopLyric.style.lyricPlayedColor": "rgba(7, 197, 86, 1)",
        "desktopLyric.style.lyricShadowColor": "rgba(0, 0, 0, 0.18)",
        "desktopLyric.style.opacity": 95,
        "desktopLyric.style.ellipsis": false,
        "desktopLyric.style.isZoomActiveLrc": false,
        "desktopLyric.style.isFontWeightFont": true,
        "desktopLyric.style.isFontWeightLine": true,
        "desktopLyric.style.isFontWeightExtended": true,

        "list.isClickPlayList": true,
        "list.isShowSource": true,
        "list.isShowAlbumPic": true,
        "list.isSaveScrollLocation": true,
        "list.addMusicLocationType": "top",
        "list.actionButtonsVisible": false,

        "download.enable": false,
        "download.isSavePathGroupByListName": false,
        "download.savePath": "",
        "download.fileName": "歌名 - 歌手",
        "download.maxDownloadNum": 3,
        "download.skipExistFile": true,
        "download.isDownloadLrc": false,
        "download.isDownloadLxLrc": true,
        "download.isDownloadTLrc": false,
        "download.isDownloadRLrc": false,
        "download.lrcFormat": "utf8",
        "download.isEmbedPic": true,
        "download.isEmbedLyric": false,
        "download.isEmbedLyricLx": true,
        "download.isEmbedLyricT": false,
        "download.isEmbedLyricR": false,
        "download.isUseOtherSource": false,

        "search.isShowHotSearch": false,
        "search.isShowHistorySearch": false,
        "search.isFocusSearchBox": false,

        "network.proxy.enable": false,
        "network.proxy.host": "",
        "network.proxy.port": "",

        "tray.enable": false,
        "tray.destroyOnHide": true,
        "tray.themeId": 0,

        "sync.mode": "server",
        "sync.enable": false,
        "sync.server.port": "23332",
        "sync.server.maxSsnapshotNum": 5,
        "sync.client.host": "",

        "openAPI.enable": false,
        "openAPI.port": "23330",
        "openAPI.bindLan": false,

        "theme.id": "green",
        "theme.lightId": "green",
        "theme.darkId": "black",

        "odc.isAutoClearSearchInput": false,
        "odc.isAutoClearSearchList": false
    }"#,
    )
    .expect("valid default_setting_map JSON")
}

fn read_windows_dark_theme() -> Option<bool> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .ok()?;
    let val: u32 = key.get_value("AppsUseLightTheme").ok()?;
    Some(val == 0)
}

fn read_windows_system_fonts() -> Vec<String> {
    let families = read_windows_system_font_families();
    if !families.is_empty() {
        return families.into_iter().map(|item| item.family).collect();
    }
    read_registry_font_families_fallback()
}

fn read_registry_font_families_fallback() -> Vec<String> {
    let mut set = BTreeSet::new();
    let subkey = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts";
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let hkey = RegKey::predef(root);
        if let Ok(key) = hkey.open_subkey(subkey) {
            for (name, _) in key.enum_values().flatten() {
                let cleaned = clean_font_reg_name(&name);
                for part in cleaned.split('&') {
                    let font = strip_font_style_suffix(part.trim());
                    if !font.is_empty() && !font.starts_with('@') {
                        set.insert(font);
                    }
                }
            }
        }
    }
    let non_dot: HashSet<String> = set
        .iter()
        .filter(|name| !name.starts_with('.'))
        .map(|name| name.to_lowercase())
        .collect();
    set.into_iter()
        .filter(|name| !name.starts_with('.') || !non_dot.contains(&name[1..].to_lowercase()))
        .collect()
}

fn read_windows_system_font_families() -> Vec<SystemFontFamilyInfo> {
    if let Ok(list) = read_dwrite_font_families() {
        if !list.is_empty() {
            return list;
        }
    }

    read_registry_font_families_fallback()
        .into_iter()
        .map(|family| {
            let is_cjk = has_cjk_chars(&family);
            SystemFontFamilyInfo {
                label_zh: if is_cjk { family.clone() } else { String::new() },
                label_tw: String::new(),
                supports_latin: true,
                supports_cjk: is_cjk,
                faces: vec![SystemFontFaceInfo {
                    weight: 400,
                    names: vec![family.clone()],
                }],
                family,
            }
        })
        .collect()
}

fn read_dwrite_font_families() -> windows_core::Result<Vec<SystemFontFamilyInfo>> {
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut collection: Option<IDWriteFontCollection> = None;
        factory.GetSystemFontCollection(&mut collection, false)?;
        let Some(collection) = collection else {
            return Ok(Vec::new());
        };

        let count = collection.GetFontFamilyCount();
        let mut raw_list = Vec::with_capacity(count as usize);
        let mut seen_families = HashSet::new();

        for idx in 0..count {
            let Ok(family) = collection.GetFontFamily(idx) else {
                continue;
            };
            let Ok(names) = family.GetFamilyNames() else {
                continue;
            };
            let Some(family_name) = read_dwrite_localized_string(&names, "en-us")
                .or_else(|| read_dwrite_first_string(&names))
            else {
                continue;
            };
            if family_name.is_empty() || family_name.starts_with('@') {
                continue;
            }
            let dedup_key = family_name.to_lowercase();
            if !seen_families.insert(dedup_key) {
                continue;
            }

            let probe_font = family
                .GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT_REGULAR,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )
                .or_else(|_| family.GetFont(0));
            let Ok(probe_font) = probe_font else {
                continue;
            };
            if probe_font.IsSymbolFont().as_bool() {
                continue;
            }

            let supports_latin = font_has_char(&probe_font, 'A')
                && font_has_char(&probe_font, 'a')
                && font_has_char(&probe_font, '0');
            let supports_cjk = font_has_char(&probe_font, '中')
                || font_has_char(&probe_font, '的')
                || font_has_char(&probe_font, '一');
            if !supports_latin && !supports_cjk {
                continue;
            }

            let label_zh = read_dwrite_localized_string(&names, "zh-cn")
                .or_else(|| read_dwrite_localized_string(&names, "zh-hans"))
                .unwrap_or_default();
            let label_tw = read_dwrite_localized_string(&names, "zh-tw")
                .or_else(|| read_dwrite_localized_string(&names, "zh-hant"))
                .or_else(|| read_dwrite_localized_string(&names, "zh-hk"))
                .unwrap_or_default();

            let mut weight_faces: BTreeMap<u16, Vec<String>> = BTreeMap::new();
            let font_count = family.GetFontCount();
            for f_idx in 0..font_count {
                let Ok(font) = family.GetFont(f_idx) else {
                    continue;
                };
                if font.GetStyle() != DWRITE_FONT_STYLE_NORMAL
                    || font.GetStretch() != DWRITE_FONT_STRETCH_NORMAL
                {
                    continue;
                }
                let weight = font.GetWeight().0.clamp(100, 950) as u16;
                let entry = weight_faces.entry(weight).or_default();
                collect_font_lookup_names(&font, &family_name, &label_zh, weight, entry);
            }

            if weight_faces.is_empty() {
                let mut fallback_names = vec![family_name.clone()];
                if !label_zh.is_empty() && !label_zh.eq_ignore_ascii_case(&family_name) {
                    fallback_names.push(label_zh.clone());
                }
                weight_faces.insert(400, fallback_names);
            }

            let faces = weight_faces
                .into_iter()
                .map(|(weight, names)| SystemFontFaceInfo { weight, names })
                .collect();

            raw_list.push(SystemFontFamilyInfo {
                family: family_name,
                label_zh,
                label_tw,
                supports_latin,
                supports_cjk,
                faces,
            });
        }

        let non_dot: HashSet<String> = raw_list
            .iter()
            .filter(|item| !item.family.starts_with('.'))
            .map(|item| item.family.to_lowercase())
            .collect();

        let mut filtered: Vec<SystemFontFamilyInfo> = raw_list
            .into_iter()
            .filter(|item| {
                !item.family.starts_with('.') || !non_dot.contains(&item.family[1..].to_lowercase())
            })
            .collect();

        filtered.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));
        Ok(filtered)
    }
}

unsafe fn font_has_char(font: &IDWriteFont, ch: char) -> bool {
    font.HasCharacter(ch as u32)
        .map(|b| b.as_bool())
        .unwrap_or(false)
}

unsafe fn read_dwrite_localized_string(
    strings: &IDWriteLocalizedStrings,
    locale: &str,
) -> Option<String> {
    let mut wide: Vec<u16> = locale.encode_utf16().collect();
    wide.push(0);
    let mut idx = 0u32;
    let mut exists = BOOL(0);
    if strings
        .FindLocaleName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
        .is_err()
        || !exists.as_bool()
    {
        return None;
    }
    read_dwrite_string_at(strings, idx)
}

unsafe fn read_dwrite_first_string(strings: &IDWriteLocalizedStrings) -> Option<String> {
    if strings.GetCount() == 0 {
        return None;
    }
    read_dwrite_string_at(strings, 0)
}

unsafe fn read_dwrite_string_at(strings: &IDWriteLocalizedStrings, idx: u32) -> Option<String> {
    let len = strings.GetStringLength(idx).ok()?;
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    strings.GetString(idx, &mut buf).ok()?;
    let val = String::from_utf16_lossy(&buf[..len as usize])
        .trim()
        .to_string();
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

unsafe fn collect_dwrite_all_strings(strings: &IDWriteLocalizedStrings, out: &mut Vec<String>) {
    let count = strings.GetCount();
    for idx in 0..count {
        if let Some(val) = read_dwrite_string_at(strings, idx) {
            if !out.iter().any(|existing| existing == &val) {
                out.push(val);
            }
        }
    }
}

unsafe fn collect_font_lookup_names(
    font: &IDWriteFont,
    family_name: &str,
    label_zh: &str,
    weight: u16,
    out: &mut Vec<String>,
) {
    for info_id in [
        DWRITE_INFORMATIONAL_STRING_FULL_NAME,
        DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME,
    ] {
        let mut info_strings: Option<IDWriteLocalizedStrings> = None;
        let mut exists = BOOL(0);
        if font
            .GetInformationalStrings(info_id, &mut info_strings, &mut exists)
            .is_ok()
            && exists.as_bool()
        {
            if let Some(strings) = info_strings {
                collect_dwrite_all_strings(&strings, out);
            }
        }
    }
    if weight == 400 {
        if !out.iter().any(|s| s == family_name) {
            out.push(family_name.to_string());
        }
        if !label_zh.is_empty() && !out.iter().any(|s| s == label_zh) {
            out.push(label_zh.to_string());
        }
    }
}

fn has_cjk_chars(s: &str) -> bool {
    s.chars()
        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c))
}

fn strip_font_style_suffix(raw: &str) -> String {
    const SUFFIXES: &[&str] = &[
        "ultra light",
        "extra light",
        "semi light",
        "demi light",
        "semi bold",
        "demi bold",
        "extra bold",
        "ultra bold",
        "ultralight",
        "extralight",
        "semilight",
        "demilight",
        "xlight",
        "semibold",
        "demibold",
        "extrabold",
        "ultrabold",
        "hairline",
        "regular",
        "normal",
        "medium",
        "heavy",
        "black",
        "light",
        "thin",
        "bold",
        "italic",
        "oblique",
        "slanted",
        "book",
        "roman",
        "plain",
        "常规体",
        "标准体",
        "极细体",
        "纤细体",
        "特细体",
        "细体",
        "中黑体",
        "中粗体",
        "特粗体",
        "粗体",
        "斜体",
    ];
    let mut current = raw.trim().trim_matches('"').trim_start_matches('.').trim().to_string();
    loop {
        let lower = current.to_lowercase();
        let mut matched_len = 0usize;
        for suffix in SUFFIXES {
            if lower == *suffix {
                matched_len = current.len();
                break;
            }
            if lower.ends_with(suffix) && current.len() > suffix.len() {
                let prefix_len = current.len() - suffix.len();
                let before = current[..prefix_len].chars().last();
                if matches!(before, Some(' ' | '-' | '_')) {
                    matched_len = suffix.len();
                    break;
                }
            }
        }
        if matched_len == 0 || matched_len >= current.len() {
            break;
        }
        current = current[..current.len() - matched_len]
            .trim_end_matches(|c: char| c == ' ' || c == '-' || c == '_')
            .trim()
            .to_string();
    }
    current
}

fn match_legacy_font_family<'a>(
    raw: &str,
    families: &'a [SystemFontFamilyInfo],
) -> Option<&'a SystemFontFamilyInfo> {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct_candidates = [trimmed.to_string(), strip_font_style_suffix(trimmed)];
    for candidate in direct_candidates {
        if candidate.is_empty() {
            continue;
        }
        let lower = candidate.to_lowercase();
        if let Some(found) = families.iter().find(|f| {
            f.family.to_lowercase() == lower
                || (!f.label_zh.is_empty() && f.label_zh.to_lowercase() == lower)
                || (!f.label_tw.is_empty() && f.label_tw.to_lowercase() == lower)
        }) {
            return Some(found);
        }
    }
    None
}

fn clean_font_reg_name(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for suffix in [
        " (TrueType)",
        " (OpenType)",
        " (All res)",
        " (VGA res)",
        " (8514 res)",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.to_string();
            break;
        }
    }
    s
}

#[tauri::command]
pub fn fs_check_path(path: String) -> bool {
    !path.is_empty() && Path::new(&path).exists()
}

#[tauri::command]
pub fn fs_check_and_create_dir(path: String) -> Result<bool, String> {
    if path.is_empty() {
        return Ok(false);
    }
    let p = Path::new(&path);
    if p.exists() {
        return Ok(p.is_dir());
    }
    fs::create_dir_all(p)
        .map(|_| true)
        .map_err(|e| format!("failed to create directory {:?}: {e}", p))
}

#[tauri::command]
pub fn fs_get_file_stats(path: String) -> Option<FileStats> {
    if path.is_empty() {
        return None;
    }
    let meta = fs::metadata(&path).ok()?;
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Some(FileStats {
        size: meta.len(),
        is_file: meta.is_file(),
        is_dir: meta.is_dir(),
        mtime_ms,
    })
}

#[tauri::command]
pub fn fs_create_dir(path: String) -> Result<(), String> {
    if path.is_empty() {
        return Err("empty directory path".to_string());
    }
    fs::create_dir_all(&path).map_err(|e| format!("failed to create dir {:?}: {e}", path))
}

#[tauri::command]
pub fn fs_remove_file(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Ok(());
    }
    if p.is_dir() {
        fs::remove_dir_all(p).map_err(|e| format!("failed to remove dir {:?}: {e}", p))
    } else {
        fs::remove_file(p).map_err(|e| format!("failed to remove file {:?}: {e}", p))
    }
}

#[tauri::command]
pub async fn fs_read_file(path: String) -> Result<Vec<u8>, String> {
    fs::read(&path).map_err(|e| format!("failed to read file {:?}: {e}", path))
}

#[tauri::command]
pub async fn fs_write_file(path: String, data: Vec<u8>) -> Result<(), String> {
    write_bytes_atomic(Path::new(&path), &data)
}

#[tauri::command]
pub async fn fs_copy_file(source_path: String, dist_path: String) -> Result<(), String> {
    let dist = Path::new(&dist_path);
    if let Some(parent) = dist.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create parent dir {:?}: {e}", parent))?;
    }
    fs::copy(&source_path, dist)
        .map(|_| ())
        .map_err(|e| format!("failed to copy {:?} -> {:?}: {e}", source_path, dist_path))
}

#[tauri::command]
pub async fn fs_move_file(source_path: String, dist_path: String) -> Result<(), String> {
    let dist = Path::new(&dist_path);
    if let Some(parent) = dist.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create parent dir {:?}: {e}", parent))?;
    }
    match fs::rename(&source_path, dist) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(&source_path, dist).map_err(|e| {
                format!(
                    "failed to move (copy) {:?} -> {:?}: {e}",
                    source_path, dist_path
                )
            })?;
            fs::remove_file(&source_path)
                .map_err(|e| format!("failed to remove source {:?}: {e}", source_path))
        }
    }
}

fn gzip_string(data: &str) -> Result<Vec<u8>, String> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data.as_bytes())
        .map_err(|e| format!("gzip write failed: {e}"))?;
    encoder
        .finish()
        .map_err(|e| format!("gzip finish failed: {e}"))
}

fn gunzip_bytes(data: &[u8]) -> Result<String, String> {
    let mut decoder = GzDecoder::new(data);
    let mut out = String::new();
    decoder
        .read_to_string(&mut out)
        .map_err(|e| format!("gunzip failed: {e}"))?;
    Ok(out)
}

#[tauri::command]
pub async fn fs_gzip(data: String) -> Result<Vec<u8>, String> {
    gzip_string(&data)
}

#[tauri::command]
pub async fn fs_gunzip(data: Vec<u8>) -> Result<String, String> {
    gunzip_bytes(&data)
}

#[tauri::command]
pub async fn fs_save_lx_config(path: String, json_str: String) -> Result<(), String> {
    let compressed = gzip_string(&json_str)?;
    write_bytes_atomic(Path::new(&path), &compressed)
}

#[tauri::command]
pub async fn fs_read_lx_config(path: String) -> Result<String, String> {
    let raw = fs::read(&path).map_err(|e| format!("failed to read config {:?}: {e}", path))?;
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        gunzip_bytes(&raw)
    } else {
        // Fallback for uncompressed legacy config exports
        String::from_utf8(raw).map_err(|e| format!("invalid utf8 config file: {e}"))
    }
}

#[tauri::command]
pub fn get_init_state(storage: State<'_, std::sync::Arc<AppStorage>>) -> Value {
    storage.get_init_state()
}

pub fn trim_backend_memory_sync() {
    #[cfg(target_os = "windows")]
    unsafe {
        use std::collections::{HashMap, HashSet};
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentProcessId, OpenProcess, SetProcessWorkingSetSize,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
        };

        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);

        let root_pid = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == -1isize as _ {
            return;
        }
        let mut children: HashMap<u32, Vec<(u32, String)>> = HashMap::new();
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                children
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push((entry.th32ProcessID, exe));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);

        let mut stack = vec![root_pid];
        let mut seen = HashSet::from([root_pid]);
        while let Some(pid) = stack.pop() {
            if let Some(list) = children.get(&pid) {
                for (cpid, exe) in list {
                    if !seen.insert(*cpid) {
                        continue;
                    }
                    stack.push(*cpid);
                    if exe.contains("msedgewebview2") {
                        let h = OpenProcess(
                            PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                            0,
                            *cpid,
                        );
                        if !h.is_null() {
                            let _ = SetProcessWorkingSetSize(h, usize::MAX, usize::MAX);
                            let _ = CloseHandle(h);
                        }
                    }
                }
            }
        }
    }
}

#[tauri::command]
pub async fn trim_backend_memory(
    storage: State<'_, std::sync::Arc<AppStorage>>,
    db: State<'_, std::sync::Arc<crate::storage::db::SqliteDb>>,
) -> Result<(), String> {
    storage.trim_memory_with_db(&db);
    Ok(())
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "lx-portable-test-{}-{}-{}",
                tag,
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detect_portable_returns_none_without_marker() {
        let guard = TempDirGuard::new("none");
        assert_eq!(detect_portable_data_dir(&guard.0), None);
    }

    #[test]
    fn detect_portable_with_portable_file_marker() {
        let guard = TempDirGuard::new("file");
        fs::write(guard.0.join("portable"), b"").expect("write marker");
        assert_eq!(
            detect_portable_data_dir(&guard.0),
            Some(guard.0.join("LxDatas"))
        );
    }

    #[test]
    fn detect_portable_with_portable_txt_marker() {
        let guard = TempDirGuard::new("txt");
        fs::write(guard.0.join("portable.txt"), b"").expect("write marker");
        assert_eq!(
            detect_portable_data_dir(&guard.0),
            Some(guard.0.join("LxDatas"))
        );
    }

    #[test]
    fn detect_portable_with_existing_lxdatas_dir() {
        let guard = TempDirGuard::new("dir");
        fs::create_dir_all(guard.0.join("LxDatas")).expect("create data dir");
        assert_eq!(
            detect_portable_data_dir(&guard.0),
            Some(guard.0.join("LxDatas"))
        );
    }
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn test_strip_font_style_suffix_and_dwrite_families() {
        assert_eq!(strip_font_style_suffix("SF Pro Display Heavy"), "SF Pro Display");
        assert_eq!(strip_font_style_suffix("SF Pro Display Black Italic"), "SF Pro Display");
        assert_eq!(strip_font_style_suffix(".苹方-简 常规体"), "苹方-简");
        assert_eq!(strip_font_style_suffix("Microsoft YaHei Bold"), "Microsoft YaHei");

        let families = read_windows_system_font_families();
        assert!(!families.is_empty());
        assert!(!families.iter().any(|f| f.family == "SF Pro Display Heavy"));

        if let Some(sf) = families.iter().find(|f| f.family == "SF Pro Display") {
            assert!(sf.supports_latin);
            assert!(!sf.supports_cjk);
            assert!(sf.faces.iter().any(|face| face.weight == 700));
            assert!(sf.faces.iter().any(|face| face.weight == 900));
            println!("SF Pro Display faces: {:?}", sf.faces);
        }

        if let Some(pf) = families.iter().find(|f| f.family == "PingFang SC") {
            assert!(pf.supports_cjk);
            assert_eq!(pf.label_zh, "苹方-简");
            assert!(!families.iter().any(|f| f.family == ".PingFang SC"));
            println!("PingFang SC faces: {:?}", pf.faces);
        }

        let mut src = Map::new();
        src.insert("common.font".to_string(), json!("SF Pro Display Heavy, .苹方-简 常规体"));
        src.insert("common.fontWeight".to_string(), json!(800));
        let mut map = default_setting_map();
        migrate_legacy_lyric_fonts(&src, &mut map);
        assert_eq!(map.get("common.fontWeightLatin"), Some(&json!(800)));
        assert_eq!(map.get("common.fontWeightCjk"), Some(&json!(800)));
        if families.iter().any(|f| f.family == "SF Pro Display") {
            assert_eq!(map.get("common.fontLatin"), Some(&json!("SF Pro Display")));
        }
        if families.iter().any(|f| f.family == "PingFang SC") {
            assert_eq!(map.get("common.fontCjk"), Some(&json!("PingFang SC")));
        }
    }
}
