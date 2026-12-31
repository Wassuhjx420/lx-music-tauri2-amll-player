use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PROVIDER_PRIORITY: &[&str] = &[
    "local", "amll", "apple", "tx", "wy", "kg", "kw", "mg", "legacy",
];
const LYRIC_TYPES: &[&str] = &["lyric", "tlyric", "rlyric", "lxlyric", "ttml"];
const MAX_MUSIC_URL_CACHE_ROWS: i64 = 5000;
const MAX_AUDIO_ANALYSIS_CACHE_ROWS: i64 = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserListInfo {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_list_id: Option<String>,
    pub location_update_time: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryAlbumInfo {
    pub id: String,
    pub source: String,
    pub album_id: String,
    pub name: String,
    pub artist: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pic_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_time: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song_count: Option<i64>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryArtistInfo {
    pub id: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singer_id: Option<String>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistAvatarCacheEntry {
    pub cache_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub singer_id: Option<String>,
    pub avatar_url: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMigrationReport {
    pub migrated: bool,
    pub albums_migrated: usize,
    pub artists_migrated: usize,
    pub default_list_migrated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyLxDetectResult {
    pub found: bool,
    pub db_path: Option<String>,
    pub love_count: usize,
    pub user_list_count: usize,
    pub total_tracks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyLxImportReport {
    pub imported_love_tracks: usize,
    pub imported_user_lists: usize,
    pub imported_list_tracks: usize,
    pub skipped_duplicates: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricInfo {
    pub lyric: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lxlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttml: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

impl Default for LyricInfo {
    fn default() -> Self {
        Self {
            lyric: String::new(),
            tlyric: None,
            rlyric: None,
            lxlyric: None,
            ttml: None,
            provider: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerLyricInfo {
    pub lyric: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lxlyric: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttml: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub rawlrc_info: LyricInfo,
    pub is_override: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DislikeMusicInfo {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub singer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DislikeInfoDto {
    pub names: Vec<String>,
    pub music_names: Vec<String>,
    pub singer_names: Vec<String>,
    pub rules: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWatchDir {
    pub dir_path: String,
    pub list_id: String,
    pub recursive: bool,
    pub added_at: i64,
    pub track_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFileIndexEntry {
    pub file_path: String,
    pub mtime_ms: i64,
    pub file_size: u64,
    pub meta_json: String,
}

pub struct SqliteDb {
    conn: Mutex<Connection>,
    db_path: Option<PathBuf>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl SqliteDb {
    pub fn open(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create db dir {:?}: {e}", parent))?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("failed to open sqlite db {:?}: {e}", db_path))?;

        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA cache_size = -4000;
            PRAGMA temp_store = MEMORY;
            PRAGMA foreign_keys = OFF;
            ",
        )
        .map_err(|e| format!("failed to set sqlite pragmas: {e}"))?;

        init_schema(&conn)?;
        let db = Self {
            conn: Mutex::new(conn),
            db_path: Some(db_path.to_path_buf()),
        };
        db.migrate_legacy_library(false)?;
        db.cleanup_migrated_default_list()?;
        Ok(db)
    }

    pub fn get_all_user_lists(&self) -> Result<Vec<UserListInfo>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, source, sourceListId, locationUpdateTime, kind, cover_url, description, creator, created_at, updated_at FROM my_list ORDER BY position ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                let source_list_id: Option<String> = row.get(3)?;
                let raw_kind: Option<String> = row.get(5)?;
                let kind = match raw_kind {
                    Some(k) if !k.is_empty() => Some(k),
                    _ => Some(
                        if source_list_id
                            .as_deref()
                            .is_some_and(|s| !s.is_empty())
                        {
                            "collected".to_string()
                        } else {
                            "created".to_string()
                        },
                    ),
                };
                Ok(UserListInfo {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    source: row.get(2)?,
                    source_list_id,
                    location_update_time: row.get(4)?,
                    kind,
                    cover_url: row.get(6)?,
                    description: row.get(7)?,
                    creator: row.get(8)?,
                    created_at: row.get(9)?,
                    updated_at: row.get(10)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut lists = Vec::new();
        for r in rows {
            lists.push(r.map_err(|e| e.to_string())?);
        }
        Ok(lists)
    }

    pub fn add_user_lists(&self, position: i64, list_infos: &[UserListInfo]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let mut existing_ids = collect_ordered_ids(&tx, "SELECT id FROM my_list ORDER BY position ASC")?;

        let now = now_ms();
        let mut inserted_ids = Vec::with_capacity(list_infos.len());
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO my_list (id, name, source, sourceListId, position, locationUpdateTime, kind, cover_url, description, creator, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(|e| e.to_string())?;
            for info in list_infos {
                let kind = info
                    .kind
                    .clone()
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| default_list_kind(info.source_list_id.as_deref()));
                stmt.execute(params![
                    info.id,
                    info.name,
                    info.source,
                    info.source_list_id,
                    info.location_update_time,
                    kind,
                    info.cover_url,
                    info.description,
                    info.creator,
                    info.created_at.unwrap_or(now),
                    info.updated_at.unwrap_or(now)
                ])
                .map_err(|e| e.to_string())?;
                inserted_ids.push(info.id.clone());
            }
        }

        existing_ids.retain(|id| !inserted_ids.contains(id));
        let insert_idx = usize::try_from(position.max(0)).unwrap_or(0).min(existing_ids.len());
        for (offset, id) in inserted_ids.into_iter().enumerate() {
            existing_ids.insert(insert_idx + offset, id);
        }
        update_user_list_positions(&tx, &existing_ids)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn remove_user_lists(&self, ids: &[String]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for id in ids {
            tx.execute("DELETE FROM my_list WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM my_list_music_info WHERE listId = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM my_list_music_info_order WHERE listId = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_user_lists(&self, list_infos: &[UserListInfo]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_ms();
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE my_list SET name = ?1, source = ?2, sourceListId = ?3, locationUpdateTime = ?4, \
                     kind = ?5, cover_url = COALESCE(?6, cover_url), description = COALESCE(?7, description), \
                     creator = COALESCE(?8, creator), created_at = COALESCE(?9, created_at, ?11), updated_at = ?10 WHERE id = ?12",
                )
                .map_err(|e| e.to_string())?;
            for info in list_infos {
                let kind = info
                    .kind
                    .clone()
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| default_list_kind(info.source_list_id.as_deref()));
                stmt.execute(params![
                    info.name,
                    info.source,
                    info.source_list_id,
                    info.location_update_time,
                    kind,
                    info.cover_url,
                    info.description,
                    info.creator,
                    info.created_at,
                    info.updated_at.unwrap_or(now),
                    now,
                    info.id
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_user_list_position(&self, position: i64, ids: &[String]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let mut all_ids = collect_ordered_ids(&tx, "SELECT id FROM my_list ORDER BY position ASC")?;

        let move_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let moved: Vec<String> = ids
            .iter()
            .filter(|id| all_ids.iter().any(|x| x == *id))
            .cloned()
            .collect();
        all_ids.retain(|id| !move_set.contains(id.as_str()));

        let target_idx = usize::try_from(position.max(0)).unwrap_or(0).min(all_ids.len());
        for (i, id) in moved.into_iter().enumerate() {
            all_ids.insert(target_idx + i, id);
        }
        update_user_list_positions(&tx, &all_ids)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_music_list(&self, list_id: &str) -> Result<Vec<Value>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT m.id, m.name, m.singer, m.source, m.interval, m.meta, m.added_at \
                 FROM my_list_music_info m \
                 LEFT JOIN my_list_music_info_order o ON m.listId = o.listId AND m.id = o.musicInfoId \
                 WHERE m.listId = ?1 \
                 ORDER BY COALESCE(o.\"order\", 2147483647) ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![list_id], |row| {
                let id: String = row.get(0)?;
                let name: String = row.get(1)?;
                let singer: String = row.get(2)?;
                let source: String = row.get(3)?;
                let interval: Option<String> = row.get(4)?;
                let meta_str: String = row.get(5)?;
                let added_at: Option<i64> = row.get(6)?;
                let meta: Value = serde_json::from_str(&meta_str).unwrap_or_else(|_| json!({}));
                let mut obj = json!({
                    "id": id,
                    "name": name,
                    "singer": singer,
                    "source": source,
                    "interval": interval,
                    "meta": meta,
                });
                if let Some(ts) = added_at {
                    if let Some(map) = obj.as_object_mut() {
                        map.insert("addedAt".to_string(), json!(ts));
                    }
                }
                Ok(obj)
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn overwrite_list_data(&self, payload: &Value) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        tx.execute("DELETE FROM my_list", [])
            .map_err(|e| e.to_string())?;

        let keep_temp = payload.get("tempList").is_some();
        if keep_temp {
            tx.execute("DELETE FROM my_list_music_info", [])
                .map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM my_list_music_info_order", [])
                .map_err(|e| e.to_string())?;
        } else {
            tx.execute("DELETE FROM my_list_music_info WHERE listId != 'temp'", [])
                .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM my_list_music_info_order WHERE listId != 'temp'",
                [],
            )
            .map_err(|e| e.to_string())?;
        }

        if let Some(arr) = payload.get("defaultList").and_then(|v| v.as_array()) {
            insert_list_tracks(&tx, "default", arr)?;
        }
        if let Some(arr) = payload.get("loveList").and_then(|v| v.as_array()) {
            insert_list_tracks(&tx, "love", arr)?;
        }
        if let Some(arr) = payload.get("tempList").and_then(|v| v.as_array()) {
            insert_list_tracks(&tx, "temp", arr)?;
        }
        if let Some(user_lists) = payload.get("userList").and_then(|v| v.as_array()) {
            let now = now_ms();
            let mut list_stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO my_list (id, name, source, sourceListId, position, locationUpdateTime, kind, cover_url, description, creator, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )
                .map_err(|e| e.to_string())?;
            for (pos, ul) in user_lists.iter().enumerate() {
                let id = ul.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                let name = ul.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                let source = ul.get("source").and_then(|v| v.as_str());
                let source_list_id = ul.get("sourceListId").and_then(|v| v.as_str());
                let loc_time = ul.get("locationUpdateTime").and_then(|v| v.as_i64());
                let kind = ul
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .filter(|k| !k.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| default_list_kind(source_list_id));
                let cover_url = ul.get("coverUrl").and_then(|v| v.as_str());
                let description = ul.get("description").and_then(|v| v.as_str());
                let creator = ul.get("creator").and_then(|v| v.as_str());
                let created_at = ul.get("createdAt").and_then(|v| v.as_i64()).unwrap_or(now);
                let updated_at = ul.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(now);
                list_stmt
                    .execute(params![
                        id,
                        name,
                        source,
                        source_list_id,
                        pos as i64,
                        loc_time,
                        kind,
                        cover_url,
                        description,
                        creator,
                        created_at,
                        updated_at
                    ])
                    .map_err(|e| e.to_string())?;
                if let Some(tracks) = ul.get("list").and_then(|v| v.as_array()) {
                    insert_list_tracks(&tx, id, tracks)?;
                }
            }
        }

        tx.commit().map_err(|e| e.to_string())
    }

    pub fn add_music_to_list(
        &self,
        list_id: &str,
        music_infos: &[Value],
        location_type: &str,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        add_music_to_list_tx(&tx, list_id, music_infos, location_type, true)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn move_music_across_lists(
        &self,
        from_id: &str,
        to_id: &str,
        music_infos: &[Value],
        location_type: &str,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let remove_ids: Vec<String> = music_infos
            .iter()
            .filter_map(|m| m.get("id").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        remove_music_from_list_tx(&tx, from_id, &remove_ids)?;
        add_music_to_list_tx(&tx, to_id, music_infos, location_type, false)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn remove_music_from_list(&self, list_id: &str, ids: &[String]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        remove_music_from_list_tx(&tx, list_id, ids)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_music_in_lists(&self, updates: &[Value]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE my_list_music_info SET name = ?1, singer = ?2, source = ?3, interval = ?4, meta = ?5 WHERE listId = ?6 AND id = ?7",
                )
                .map_err(|e| e.to_string())?;
            for item in updates {
                let Some(list_id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(info) = item.get("musicInfo") else {
                    continue;
                };
                let Some(music_id) = info.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let name = info.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                let singer = info
                    .get("singer")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let source = info
                    .get("source")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let interval = info.get("interval").and_then(|v| v.as_str());
                let meta = info
                    .get("meta")
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "{}".to_string());
                stmt.execute(params![name, singer, source, interval, meta, list_id, music_id])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_music_position(
        &self,
        list_id: &str,
        position: i64,
        ids: &[String],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        let mut existing = query_ordered_music_ids(&tx, list_id)?;
        let move_set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let moved: Vec<String> = ids
            .iter()
            .filter(|id| existing.iter().any(|x| x == *id))
            .cloned()
            .collect();
        existing.retain(|id| !move_set.contains(id.as_str()));

        let insert_idx = usize::try_from(position.max(0)).unwrap_or(0).min(existing.len());
        for (offset, id) in moved.into_iter().enumerate() {
            existing.insert(insert_idx + offset, id);
        }
        rewrite_list_order(&tx, list_id, &existing)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn overwrite_music_list(&self, list_id: &str, music_infos: &[Value]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM my_list_music_info WHERE listId = ?1",
            params![list_id],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM my_list_music_info_order WHERE listId = ?1",
            params![list_id],
        )
        .map_err(|e| e.to_string())?;
        insert_list_tracks(&tx, list_id, music_infos)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_music_lists(&self, ids: &[String]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for id in ids {
            tx.execute(
                "DELETE FROM my_list_music_info WHERE listId = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM my_list_music_info_order WHERE listId = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn check_music_exist_list(&self, list_id: &str, music_id: &str) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM my_list_music_info WHERE listId = ?1 AND id = ?2 LIMIT 1",
                params![list_id, music_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(exists.is_some())
    }

    pub fn get_music_exist_list_ids(&self, music_id: &str) -> Result<Vec<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT listId FROM my_list_music_info WHERE id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![music_id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let mut ids = Vec::new();
        for r in rows {
            ids.push(r.map_err(|e| e.to_string())?);
        }
        Ok(ids)
    }

    pub fn get_music_url(&self, id: &str) -> Result<String, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let url: Option<String> = conn
            .query_row(
                "SELECT url FROM music_url WHERE id = ?1 LIMIT 1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(url.unwrap_or_default())
    }

    pub fn save_music_url(&self, id: &str, url: &str) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM music_url WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO music_url (id, url) VALUES (?1, ?2)",
            params![id, url],
        )
        .map_err(|e| e.to_string())?;
        prune_music_url_rows(&tx, MAX_MUSIC_URL_CACHE_ROWS)?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_music_url(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM music_url", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_music_url_count(&self) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row("SELECT COUNT(*) FROM music_url", [], |r| r.get(0))
            .map_err(|e| e.to_string())
    }

    /// Version-mismatched analyses are cache misses, not migrations. Keep reads
    /// read-only so repeated planning does not add WAL writes.
    pub fn get_audio_analysis(
        &self,
        cache_key: &str,
        segment_kind: &str,
        expected_version: i64,
    ) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT payload_json FROM audio_analysis_cache
             WHERE cache_key = ?1 AND segment_kind = ?2 AND analyzer_version = ?3",
            params![cache_key, segment_kind, expected_version],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn save_audio_analysis(
        &self,
        cache_key: &str,
        segment_kind: &str,
        analyzer_version: i64,
        payload_json: &str,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR REPLACE INTO audio_analysis_cache
             (cache_key, segment_kind, analyzer_version, payload_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                cache_key,
                segment_kind,
                analyzer_version,
                payload_json,
                now_ms()
            ],
        )
        .map_err(|e| e.to_string())?;
        // Replacement gets a new rowid. Use it to break millisecond timestamp
        // ties deterministically, preserving the most recently saved entries.
        tx.execute(
            "DELETE FROM audio_analysis_cache WHERE rowid IN (
                 SELECT rowid FROM audio_analysis_cache
                 ORDER BY updated_at DESC, rowid DESC LIMIT -1 OFFSET ?1
             )",
            params![MAX_AUDIO_ANALYSIS_CACHE_ROWS],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_audio_analysis_cache(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM audio_analysis_cache", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_lyric_by_source(&self, id: &str, source: &str) -> Result<LyricInfo, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        get_lyric_by_source_conn(&conn, id, source)
    }

    pub fn get_player_lyric(&self, id: &str) -> Result<PlayerLyricInfo, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw = get_lyric_by_source_conn(&conn, id, "raw")?;
        let edited = get_lyric_by_source_conn(&conn, id, "edited")?;
        let has_edited =
            !edited.lyric.is_empty() || edited.ttml.as_deref().is_some_and(|s| !s.is_empty());

        if has_edited {
            Ok(PlayerLyricInfo {
                lyric: edited.lyric.clone(),
                tlyric: edited.tlyric.clone(),
                rlyric: edited.rlyric.clone(),
                lxlyric: edited.lxlyric.clone(),
                ttml: edited.ttml.clone(),
                provider: edited.provider.clone(),
                rawlrc_info: raw,
                is_override: true,
            })
        } else {
            Ok(PlayerLyricInfo {
                lyric: raw.lyric.clone(),
                tlyric: raw.tlyric.clone(),
                rlyric: raw.rlyric.clone(),
                lxlyric: raw.lxlyric.clone(),
                ttml: raw.ttml.clone(),
                provider: raw.provider.clone(),
                rawlrc_info: raw,
                is_override: false,
            })
        }
    }

    pub fn save_lyric(
        &self,
        id: &str,
        source: &str,
        provider: Option<&str>,
        lyrics: &LyricInfo,
    ) -> Result<(), String> {
        let provider_str = provider
            .or(lyrics.provider.as_deref())
            .filter(|p| !p.is_empty())
            .unwrap_or("legacy");
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        // Clean legacy / prior rows for (id, source, provider) so stale fields don't persist
        tx.execute(
            "DELETE FROM lyric WHERE id = ?1 AND source = ?2 AND provider = ?3",
            params![id, source, provider_str],
        )
        .map_err(|e| e.to_string())?;

        // Raw provider lyrics are mutually exclusive per track: replacing the
        // raw lyric must remove other provider rows so an older higher-priority
        // provider cannot resurrect on the next read after a refresh fallback.
        // Edited lyrics live under source = 'edited' and stay untouched.
        if source == "raw" {
            tx.execute(
                "DELETE FROM lyric WHERE id = ?1 AND source = 'raw' AND provider <> ?2",
                params![id, provider_str],
            )
            .map_err(|e| e.to_string())?;
        }

        let entries: [(&str, Option<&str>); 5] = [
            ("lyric", Some(lyrics.lyric.as_str())),
            ("tlyric", lyrics.tlyric.as_deref()),
            ("rlyric", lyrics.rlyric.as_deref()),
            ("lxlyric", lyrics.lxlyric.as_deref()),
            ("ttml", lyrics.ttml.as_deref()),
        ];

        let mut stmt = tx
            .prepare(
                "INSERT OR REPLACE INTO lyric (id, source, provider, type, text) VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(|e| e.to_string())?;

        for (lrc_type, text_opt) in entries {
            if let Some(text) = text_opt {
                if lrc_type == "ttml" && text.is_empty() {
                    continue;
                }
                let encoded = if text.is_empty() {
                    String::new()
                } else {
                    BASE64.encode(text.as_bytes())
                };
                stmt.execute(params![id, source, provider_str, lrc_type, encoded])
                    .map_err(|e| e.to_string())?;
            }
        }
        drop(stmt);
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn remove_lyric_edited(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM lyric WHERE id = ?1 AND source = 'edited'",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_lyric_by_source(&self, source: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM lyric WHERE source = ?1", params![source])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_lyric_count_by_source(&self, source: &str) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT COUNT(DISTINCT id) FROM lyric WHERE source = ?1",
            params![source],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    pub fn get_other_source(&self, source_id: &str) -> Result<Vec<Value>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, source, name, singer, meta FROM music_info_other_source WHERE source_id = ?1 ORDER BY \"order\" ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![source_id], |row| {
                let id: String = row.get(0)?;
                let source: String = row.get(1)?;
                let name: String = row.get(2)?;
                let singer: String = row.get(3)?;
                let meta_str: String = row.get(4)?;
                let meta: Value = serde_json::from_str(&meta_str).unwrap_or_else(|_| json!({}));
                Ok(json!({
                    "id": id,
                    "source": source,
                    "name": name,
                    "singer": singer,
                    "meta": meta,
                }))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn save_other_source(&self, source_id: &str, list: &[Value]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM music_info_other_source WHERE source_id = ?1",
            params![source_id],
        )
        .map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO music_info_other_source (source_id, id, source, name, singer, meta, \"order\") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                )
                .map_err(|e| e.to_string())?;
            for (idx, item) in list.iter().enumerate() {
                let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                let source = item
                    .get("source")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let name = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let singer = item
                    .get("singer")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let meta = item
                    .get("meta")
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "{}".to_string());
                stmt.execute(params![source_id, id, source, name, singer, meta, idx as i64])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_other_source(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM music_info_other_source", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_other_source_count(&self) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT COUNT(DISTINCT source_id) FROM music_info_other_source",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    pub fn get_dislike_music_infos(&self) -> Result<DislikeInfoDto, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT type, content FROM dislike_list")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let t: String = row.get(0)?;
                let c: String = row.get(1)?;
                Ok((t, c))
            })
            .map_err(|e| e.to_string())?;

        let mut raw_lines = Vec::new();
        for row in rows {
            let (row_type, content) = row.map_err(|e| e.to_string())?;
            let line = match row_type.as_str() {
                "singer" if !content.starts_with('@') => format!("@{content}"),
                "rules" => content,
                _ => content,
            };
            if !line.is_empty() {
                raw_lines.push(line);
            }
        }
        Ok(parse_dislike_rules(&raw_lines.join("\n")))
    }

    pub fn add_dislike_music_infos(&self, infos: &[DislikeMusicInfo]) -> Result<(), String> {
        let current = self.get_dislike_music_infos()?;
        let mut lines: Vec<String> = if current.rules.is_empty() {
            Vec::new()
        } else {
            current.rules.lines().map(str::to_string).collect()
        };
        for info in infos {
            let name = info.name.as_deref().unwrap_or("");
            let singer = info.singer.as_deref().unwrap_or("");
            lines.push(format!("{name}@{singer}"));
        }
        self.overwrite_dislike_music_infos(&lines.join("\n"))
    }

    pub fn overwrite_dislike_music_infos(&self, rules: &str) -> Result<(), String> {
        let dto = parse_dislike_rules(rules);
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM dislike_list", [])
            .map_err(|e| e.to_string())?;

        {
            let mut stmt = tx
                .prepare("INSERT INTO dislike_list (type, content, meta) VALUES (?1, ?2, NULL)")
                .map_err(|e| e.to_string())?;
            for name in &dto.music_names {
                stmt.execute(params!["music", name])
                    .map_err(|e| e.to_string())?;
            }
            for singer in &dto.singer_names {
                stmt.execute(params!["singer", singer])
                    .map_err(|e| e.to_string())?;
            }
            for pair in &dto.names {
                stmt.execute(params!["all", pair])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_dislike_music_infos(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM dislike_list", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_download_list(&self) -> Result<Vec<Value>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, isComplate, status, statusText, progress_downloaded, progress_total, url, quality, ext, fileName, filePath, musicInfo \
                 FROM download_list ORDER BY position ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let id: String = row.get(0)?;
                let is_complate: i64 = row.get(1)?;
                let status: String = row.get(2)?;
                let status_text: String = row.get(3)?;
                let downloaded: i64 = row.get(4)?;
                let total: i64 = row.get(5)?;
                let url: Option<String> = row.get(6)?;
                let quality: String = row.get(7)?;
                let ext: String = row.get(8)?;
                let file_name: String = row.get(9)?;
                let file_path: String = row.get(10)?;
                let music_info_str: String = row.get(11)?;
                let music_info: Value =
                    serde_json::from_str(&music_info_str).unwrap_or_else(|_| json!({}));
                let progress = if total > 0 {
                    ((downloaded as f64 / total as f64) * 10000.0).round() / 100.0
                } else {
                    0.0
                };
                Ok(json!({
                    "id": id,
                    "isComplate": is_complate != 0,
                    "status": status,
                    "statusText": status_text,
                    "downloaded": downloaded,
                    "total": total,
                    "progress": progress,
                    "speed": "",
                    "writeQueue": 0,
                    "metadata": {
                        "musicInfo": music_info,
                        "url": url,
                        "quality": quality,
                        "ext": ext,
                        "fileName": file_name,
                        "filePath": file_path,
                    }
                }))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn add_download_list(
        &self,
        list: &[Value],
        add_location_type: &str,
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut ids = collect_ordered_ids(&tx, "SELECT id FROM download_list ORDER BY position ASC")?;
        let mut new_ids = Vec::new();
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO download_list \
                     (id, isComplate, status, statusText, progress_downloaded, progress_total, url, quality, ext, fileName, filePath, musicInfo, position) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0)",
                )
                .map_err(|e| e.to_string())?;
            for item in list {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                if ids.iter().any(|x| x == id) {
                    continue;
                }
                let is_complate = item
                    .get("isComplate")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false) as i64;
                let status = item
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("waiting");
                let status_text = item
                    .get("statusText")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let downloaded = item
                    .get("downloaded")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let total = item.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
                let meta = item.get("metadata").unwrap_or(&Value::Null);
                let url = meta.get("url").and_then(|v| v.as_str());
                let quality = meta
                    .get("quality")
                    .and_then(|v| v.as_str())
                    .unwrap_or("128k");
                let ext = meta.get("ext").and_then(|v| v.as_str()).unwrap_or("mp3");
                let file_name = meta
                    .get("fileName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let file_path = meta
                    .get("filePath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let music_info = meta
                    .get("musicInfo")
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "{}".to_string());
                stmt.execute(params![
                    id,
                    is_complate,
                    status,
                    status_text,
                    downloaded,
                    total,
                    url,
                    quality,
                    ext,
                    file_name,
                    file_path,
                    music_info
                ])
                .map_err(|e| e.to_string())?;
                new_ids.push(id.to_string());
            }
        }
        if add_location_type == "top" {
            new_ids.extend(ids);
            ids = new_ids;
        } else {
            ids.extend(new_ids);
        }
        let mut pos_stmt = tx
            .prepare("UPDATE download_list SET position = ?1 WHERE id = ?2")
            .map_err(|e| e.to_string())?;
        for (pos, id) in ids.iter().enumerate() {
            pos_stmt
                .execute(params![pos as i64, id])
                .map_err(|e| e.to_string())?;
        }
        drop(pos_stmt);
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_download_list(&self, list: &[Value]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE download_list SET isComplate = ?1, status = ?2, statusText = ?3, progress_downloaded = ?4, progress_total = ?5, url = ?6, quality = ?7, ext = ?8, fileName = ?9, filePath = ?10, musicInfo = ?11 WHERE id = ?12",
                )
                .map_err(|e| e.to_string())?;
            for item in list {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let is_complate = item
                    .get("isComplate")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false) as i64;
                let status = item
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("waiting");
                let status_text = item
                    .get("statusText")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let downloaded = item
                    .get("downloaded")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let total = item.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
                let meta = item.get("metadata").unwrap_or(&Value::Null);
                let url = meta.get("url").and_then(|v| v.as_str());
                let quality = meta
                    .get("quality")
                    .and_then(|v| v.as_str())
                    .unwrap_or("128k");
                let ext = meta.get("ext").and_then(|v| v.as_str()).unwrap_or("mp3");
                let file_name = meta
                    .get("fileName")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let file_path = meta
                    .get("filePath")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let music_info = meta
                    .get("musicInfo")
                    .map(|m| m.to_string())
                    .unwrap_or_else(|| "{}".to_string());
                stmt.execute(params![
                    is_complate,
                    status,
                    status_text,
                    downloaded,
                    total,
                    url,
                    quality,
                    ext,
                    file_name,
                    file_path,
                    music_info,
                    id
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn remove_download_list(&self, ids: &[String]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for id in ids {
            tx.execute("DELETE FROM download_list WHERE id = ?1", params![id])
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn clear_download_list(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM download_list", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ===== Local Library Folder Watching =====

    pub fn list_local_watch_dirs(&self) -> Result<Vec<LocalWatchDir>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT d.dir_path, d.list_id, d.recursive, d.added_at, \
                 (SELECT COUNT(*) FROM local_file_index f WHERE f.dir_path = d.dir_path) \
                 FROM local_watch_dirs d ORDER BY d.added_at ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(LocalWatchDir {
                    dir_path: row.get(0)?,
                    list_id: row.get(1)?,
                    recursive: row.get(2)?,
                    added_at: row.get(3)?,
                    track_count: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    pub fn get_local_watch_dir(&self, dir_path: &str) -> Result<Option<LocalWatchDir>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT d.dir_path, d.list_id, d.recursive, d.added_at, \
             (SELECT COUNT(*) FROM local_file_index f WHERE f.dir_path = d.dir_path) \
             FROM local_watch_dirs d WHERE d.dir_path = ?1",
            params![dir_path],
            |row| {
                Ok(LocalWatchDir {
                    dir_path: row.get(0)?,
                    list_id: row.get(1)?,
                    recursive: row.get(2)?,
                    added_at: row.get(3)?,
                    track_count: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(|e| e.to_string())
    }

    pub fn upsert_local_watch_dir(
        &self,
        dir_path: &str,
        list_id: &str,
        recursive: bool,
        added_at: i64,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO local_watch_dirs (dir_path, list_id, recursive, added_at) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(dir_path) DO UPDATE SET list_id = excluded.list_id, \
             recursive = excluded.recursive, added_at = excluded.added_at",
            params![dir_path, list_id, recursive, added_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn remove_local_watch_dir(&self, dir_path: &str) -> Result<Vec<String>, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let removed_paths = {
            let mut stmt = tx
                .prepare(
                    "SELECT file_path FROM local_file_index WHERE dir_path = ?1 ORDER BY file_path",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![dir_path], |row| row.get(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<String>, _>>()
                .map_err(|e| e.to_string())?
        };
        tx.execute(
            "DELETE FROM local_file_index WHERE dir_path = ?1",
            params![dir_path],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM local_watch_dirs WHERE dir_path = ?1",
            params![dir_path],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(removed_paths)
    }

    pub fn get_local_index_entries_for_dir(
        &self,
        dir_path: &str,
    ) -> Result<HashMap<String, LocalFileIndexEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT file_path, mtime_ms, file_size, meta_json \
                 FROM local_file_index WHERE dir_path = ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![dir_path], |row| {
                Ok(LocalFileIndexEntry {
                    file_path: row.get(0)?,
                    mtime_ms: row.get(1)?,
                    file_size: row.get(2)?,
                    meta_json: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut entries = HashMap::new();
        for row in rows {
            let entry = row.map_err(|e| e.to_string())?;
            entries.insert(entry.file_path.clone(), entry);
        }
        Ok(entries)
    }

    pub fn apply_local_index_diff(
        &self,
        dir_path: &str,
        upserts: &[LocalFileIndexEntry],
        removals: &[String],
        updated_at: i64,
    ) -> Result<usize, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare("DELETE FROM local_file_index WHERE dir_path = ?1 AND file_path = ?2")
                .map_err(|e| e.to_string())?;
            for file_path in removals {
                stmt.execute(params![dir_path, file_path])
                    .map_err(|e| e.to_string())?;
            }
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO local_file_index \
                     (file_path, dir_path, mtime_ms, file_size, meta_json, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT(file_path) DO UPDATE SET dir_path = excluded.dir_path, \
                     mtime_ms = excluded.mtime_ms, file_size = excluded.file_size, \
                     meta_json = excluded.meta_json, updated_at = excluded.updated_at",
                )
                .map_err(|e| e.to_string())?;
            for entry in upserts {
                stmt.execute(params![
                    entry.file_path,
                    dir_path,
                    entry.mtime_ms,
                    entry.file_size,
                    entry.meta_json,
                    updated_at
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        let track_count = tx
            .query_row(
                "SELECT COUNT(*) FROM local_file_index WHERE dir_path = ?1",
                params![dir_path],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(track_count)
    }

    // ===== Library Entities (albums / artists / avatar cache) =====

    pub fn get_all_library_albums(&self) -> Result<Vec<LibraryAlbumInfo>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, source, album_id, name, artist, artist_id, pic_url, publish_time, song_count, added_at \
                 FROM library_albums ORDER BY added_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(LibraryAlbumInfo {
                    id: row.get(0)?,
                    source: row.get(1)?,
                    album_id: row.get(2)?,
                    name: row.get(3)?,
                    artist: row.get(4)?,
                    artist_id: row.get(5)?,
                    pic_url: row.get(6)?,
                    publish_time: row.get(7)?,
                    song_count: row.get(8)?,
                    added_at: row.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn save_library_album(&self, album: &LibraryAlbumInfo) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        insert_library_album(&conn, album)
    }

    pub fn remove_library_album(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM library_albums WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn overwrite_library_albums(&self, albums: &[LibraryAlbumInfo]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM library_albums", [])
            .map_err(|e| e.to_string())?;
        for album in albums {
            insert_library_album(&tx, album)?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_all_library_artists(&self) -> Result<Vec<LibraryArtistInfo>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, source, singer_id, name, avatar_url, added_at \
                 FROM library_artists ORDER BY added_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(LibraryArtistInfo {
                    id: row.get(0)?,
                    source: row.get(1)?,
                    singer_id: row.get(2)?,
                    name: row.get(3)?,
                    avatar_url: row.get(4)?,
                    added_at: row.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn save_library_artist(&self, artist: &LibraryArtistInfo) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        insert_library_artist(&conn, artist)
    }

    pub fn remove_library_artist(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM library_artists WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn overwrite_library_artists(&self, artists: &[LibraryArtistInfo]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM library_artists", [])
            .map_err(|e| e.to_string())?;
        for artist in artists {
            insert_library_artist(&tx, artist)?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn get_all_artist_avatar_cache(&self) -> Result<Vec<ArtistAvatarCacheEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT cache_key, singer_id, avatar_url, updated_at FROM library_artist_avatar_cache")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ArtistAvatarCacheEntry {
                    cache_key: row.get(0)?,
                    singer_id: row.get(1)?,
                    avatar_url: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        Ok(out)
    }

    pub fn upsert_artist_avatar_cache(&self, entries: &[ArtistAvatarCacheEntry]) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO library_artist_avatar_cache (cache_key, singer_id, avatar_url, updated_at) VALUES (?1, ?2, ?3, ?4)",
                )
                .map_err(|e| e.to_string())?;
            for entry in entries {
                stmt.execute(params![
                    entry.cache_key,
                    entry.singer_id,
                    entry.avatar_url,
                    entry.updated_at
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    // ===== Legacy Library Migration (idempotent, v1 -> library entities) =====

    pub fn migrate_legacy_library(&self, force: bool) -> Result<LibraryMigrationReport, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;

        let already: Option<String> = conn
            .query_row(
                "SELECT field_value FROM db_info WHERE field_name = 'library_migration_v1' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if !force && already.as_deref() == Some("1") {
            return Ok(LibraryMigrationReport {
                migrated: false,
                albums_migrated: 0,
                artists_migrated: 0,
                default_list_migrated: false,
            });
        }

        self.backup_before_library_migration(&conn);

        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_ms();

        struct LegacyList {
            id: String,
            name: String,
            source: Option<String>,
            source_list_id: Option<String>,
            cover_url: Option<String>,
        }

        let legacy_lists: Vec<LegacyList> = {
            let mut stmt = tx
                .prepare("SELECT id, name, source, sourceListId, cover_url FROM my_list ORDER BY position ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok(LegacyList {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        source: row.get(2)?,
                        source_list_id: row.get(3)?,
                        cover_url: row.get(4)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
            out
        };

        let mut albums_migrated = 0usize;
        let mut artists_migrated = 0usize;

        for list in legacy_lists {
            let source_list_id = list.source_list_id.as_deref().unwrap_or("");
            if let Some((prefix, album_id)) = source_list_id.split_once("__album__") {
                let source = resolve_source(list.source.as_deref(), prefix);
                let (singer, pic_url) = first_track_singer_and_pic(&tx, &list.id)?;
                let song_count: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM my_list_music_info WHERE listId = ?1",
                        params![list.id],
                        |r| r.get(0),
                    )
                    .map_err(|e| e.to_string())?;
                let id = format!("{source}__album__{album_id}");
                tx.execute(
                    "INSERT OR IGNORE INTO library_albums (id, source, album_id, name, artist, artist_id, pic_url, publish_time, song_count, added_at) VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, NULL, ?7, ?8)",
                    params![id, source, album_id, list.name, singer, pic_url, song_count, now],
                )
                .map_err(|e| e.to_string())?;
                delete_list_rows(&tx, &list.id)?;
                albums_migrated += 1;
                continue;
            }
            if let Some((prefix, singer_id)) = source_list_id.split_once("__singer__") {
                let source = resolve_source(list.source.as_deref(), prefix);
                let (_singer, pic_url) = first_track_singer_and_pic(&tx, &list.id)?;
                let id = format!("{source}__singer__{singer_id}");
                tx.execute(
                    "INSERT OR IGNORE INTO library_artists (id, source, singer_id, name, avatar_url, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![id, source, singer_id, list.name, pic_url, now],
                )
                .map_err(|e| e.to_string())?;
                delete_list_rows(&tx, &list.id)?;
                artists_migrated += 1;
                continue;
            }

            let kind = if source_list_id.is_empty() {
                "created"
            } else {
                "collected"
            };
            let cover_url = match list.cover_url.filter(|s| !s.is_empty()) {
                Some(c) => Some(c),
                None => first_track_singer_and_pic(&tx, &list.id)?.1,
            };
            tx.execute(
                "UPDATE my_list SET kind = ?1, cover_url = ?2, created_at = COALESCE(created_at, ?3), updated_at = COALESCE(updated_at, ?4) WHERE id = ?5",
                params![kind, cover_url, now, now, list.id],
            )
            .map_err(|e| e.to_string())?;
        }

        // Legacy "default" (试听列表) is no longer migrated into a user list.
        let default_list_migrated = false;

        let ordered = collect_ordered_ids(&tx, "SELECT id FROM my_list ORDER BY position ASC")?;
        update_user_list_positions(&tx, &ordered)?;

        tx.execute(
            "DELETE FROM db_info WHERE field_name = 'library_migration_v1'",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO db_info (field_name, field_value) VALUES ('library_migration_v1', '1')",
            [],
        )
        .map_err(|e| e.to_string())?;

        tx.commit().map_err(|e| e.to_string())?;

        Ok(LibraryMigrationReport {
            migrated: true,
            albums_migrated,
            artists_migrated,
            default_list_migrated,
        })
    }

    /// Idempotent one-time cleanup for the legacy migrated "原试听列表" playlist.
    fn cleanup_migrated_default_list(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let done: Option<String> = conn
            .query_row(
                "SELECT field_value FROM db_info WHERE field_name = 'library_cleanup_migrated_default_v1' LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if done.as_deref() == Some("1") {
            return Ok(());
        }

        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM my_list WHERE id = 'userlist_migrated_default'",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM my_list_music_info WHERE listId = 'userlist_migrated_default'",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM my_list_music_info_order WHERE listId = 'userlist_migrated_default'",
            [],
        )
        .map_err(|e| e.to_string())?;

        let ordered = collect_ordered_ids(&tx, "SELECT id FROM my_list ORDER BY position ASC")?;
        update_user_list_positions(&tx, &ordered)?;

        tx.execute(
            "DELETE FROM db_info WHERE field_name = 'library_cleanup_migrated_default_v1'",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO db_info (field_name, field_value) VALUES ('library_cleanup_migrated_default_v1', '1')",
            [],
        )
        .map_err(|e| e.to_string())?;

        tx.commit().map_err(|e| e.to_string())
    }

    fn backup_before_library_migration(&self, conn: &Connection) {
        let Some(db_path) = self.db_path.as_ref() else {
            return;
        };
        let mut bak_os = db_path.as_os_str().to_os_string();
        bak_os.push(".pre_library_v1.bak");
        let bak_path = PathBuf::from(bak_os);
        if bak_path.exists() {
            return;
        }
        // Flush WAL so the plain file copy contains the latest committed state.
        let _ = conn.query_row("PRAGMA wal_checkpoint(FULL)", [], |_| Ok(()));
        if let Err(e) = std::fs::copy(db_path, &bak_path) {
            eprintln!(
                "[db] failed to backup sqlite db {:?} to {:?}: {e}",
                db_path, bak_path
            );
        }
    }

    // ===== Lyric time offset persistence =====

    pub fn get_lyric_offset(&self, id: &str) -> Result<i64, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let offset: Option<i64> = conn
            .query_row(
                "SELECT offset_ms FROM lyric_offset WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(offset.unwrap_or(0))
    }

    pub fn set_lyric_offset(&self, id: &str, offset_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if offset_ms == 0 {
            conn.execute(
                "DELETE FROM lyric_offset WHERE id = ?1",
                params![id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "INSERT OR REPLACE INTO lyric_offset (id, offset_ms, updated_at) VALUES (?1, ?2, ?3)",
                params![id, offset_ms, now_ms()],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[allow(dead_code)] // Wired into IPC in P3-A2b
    pub fn clear_lyric_offsets(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM lyric_offset", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ===== Runtime cache statistics & safe cleanup =====

    pub fn estimate_cache_bytes(&self) -> Result<u64, String> {
        let db_bytes: i64 = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            conn.query_row(
                "SELECT \
                   COALESCE((SELECT SUM(LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(url AS BLOB))) FROM music_url), 0) \
                 + COALESCE((SELECT SUM(LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(text AS BLOB))) FROM lyric WHERE source = 'raw'), 0) \
                 + COALESCE((SELECT SUM(LENGTH(CAST(source_id AS BLOB)) + LENGTH(CAST(name AS BLOB)) + LENGTH(CAST(singer AS BLOB)) + LENGTH(CAST(meta AS BLOB))) FROM music_info_other_source), 0) \
                 + COALESCE((SELECT SUM(LENGTH(CAST(avatar_url AS BLOB))) FROM library_artist_avatar_cache), 0)",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?
        };
        let mut total = db_bytes.max(0) as u64;
        if let Some(db_path) = self.db_path.as_ref() {
            let mut wal_os = db_path.as_os_str().to_os_string();
            wal_os.push("-wal");
            if let Ok(meta) = std::fs::metadata(PathBuf::from(wal_os)) {
                total = total.saturating_add(meta.len());
            }
        }
        Ok(total)
    }

    pub fn clear_runtime_cache(&self) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            // Only disposable runtime caches are cleared here. Edited lyrics,
            // lyric offsets, playlists and download records must stay intact.
            tx.execute_batch(
                "DELETE FROM music_url; \
                 DELETE FROM music_info_other_source; \
                 DELETE FROM lyric WHERE source = 'raw'; \
                 DELETE FROM library_artist_avatar_cache;",
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
        }
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(())
    }

    /// Best-effort release of SQLite page cache / WAL read memory back to the OS.
    /// Never fails the caller: errors (busy lock, in-memory DB, unsupported pragma)
    /// are deliberately ignored.
    pub fn shrink_memory(&self) {
        let Ok(conn) = self.conn.lock() else {
            return;
        };
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(PASSIVE); PRAGMA shrink_memory;");
    }

    // ===== Legacy Electron lx.data.db (read-only detection & incremental import) =====

    pub fn detect_legacy_lx_db(legacy_db_path: &Path) -> Result<LegacyLxDetectResult, String> {
        if !legacy_db_path.is_file() {
            return Ok(LegacyLxDetectResult {
                found: false,
                db_path: None,
                love_count: 0,
                user_list_count: 0,
                total_tracks: 0,
            });
        }
        let conn = open_legacy_lx_readonly(legacy_db_path)?;
        let has_my_list = legacy_table_exists(&conn, "my_list")?;
        let has_music_info = legacy_table_exists(&conn, "my_list_music_info")?;

        let love_count = if has_music_info {
            conn.query_row(
                "SELECT COUNT(*) FROM my_list_music_info WHERE listId = 'love'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?
            .max(0) as usize
        } else {
            0
        };
        let user_list_count = if has_my_list {
            conn.query_row(
                "SELECT COUNT(*) FROM my_list WHERE id NOT IN ('default', 'love', 'temp')",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(|e| e.to_string())?
            .max(0) as usize
        } else {
            0
        };
        let total_tracks = if has_music_info {
            conn.query_row("SELECT COUNT(*) FROM my_list_music_info", [], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(|e| e.to_string())?
            .max(0) as usize
        } else {
            0
        };

        Ok(LegacyLxDetectResult {
            found: true,
            db_path: Some(legacy_db_path.to_string_lossy().into_owned()),
            love_count,
            user_list_count,
            total_tracks,
        })
    }

    pub fn import_legacy_lx_db(
        &self,
        legacy_db_path: &Path,
    ) -> Result<LegacyLxImportReport, String> {
        if !legacy_db_path.is_file() {
            return Err("legacy database file not found".to_string());
        }

        // Read everything from the legacy DB through a strictly read-only connection
        // before touching the target database.
        let legacy_conn = open_legacy_lx_readonly(legacy_db_path)?;
        let has_my_list = legacy_table_exists(&legacy_conn, "my_list")?;
        let has_music_info = legacy_table_exists(&legacy_conn, "my_list_music_info")?;
        if !has_my_list || !has_music_info {
            return Ok(LegacyLxImportReport {
                imported_love_tracks: 0,
                imported_user_lists: 0,
                imported_list_tracks: 0,
                skipped_duplicates: 0,
            });
        }
        let has_order_table = legacy_table_exists(&legacy_conn, "my_list_music_info_order")?;

        let love_tracks = read_legacy_lx_tracks(&legacy_conn, "love", has_order_table)?;
        let legacy_lists = read_legacy_lx_lists(&legacy_conn)?;
        let mut legacy_list_tracks = Vec::with_capacity(legacy_lists.len());
        for list in &legacy_lists {
            legacy_list_tracks.push(read_legacy_lx_tracks(
                &legacy_conn,
                &list.id,
                has_order_table,
            )?);
        }
        drop(legacy_conn);

        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_ms();
        let mut report = LegacyLxImportReport {
            imported_love_tracks: 0,
            imported_user_lists: 0,
            imported_list_tracks: 0,
            skipped_duplicates: 0,
        };

        // 1) "love" playlist tracks
        let mut love_ordered = query_ordered_music_ids(&tx, "love")?;
        {
            let mut existing: HashSet<String> = love_ordered.iter().cloned().collect();
            let mut new_ids = Vec::new();
            let mut stmt = tx
                .prepare(
                    "INSERT OR IGNORE INTO my_list_music_info \
                     (id, listId, name, singer, source, interval, meta, added_at) \
                     VALUES (?1, 'love', ?2, ?3, ?4, ?5, ?6, NULL)",
                )
                .map_err(|e| e.to_string())?;
            for track in &love_tracks {
                if !existing.insert(track.id.clone()) {
                    report.skipped_duplicates += 1;
                    continue;
                }
                stmt.execute(params![
                    track.id,
                    track.name,
                    track.singer,
                    track.source,
                    track.interval,
                    track.meta
                ])
                .map_err(|e| e.to_string())?;
                new_ids.push(track.id.clone());
                report.imported_love_tracks += 1;
            }
            drop(stmt);
            if !new_ids.is_empty() {
                love_ordered.extend(new_ids);
                rewrite_list_order(&tx, "love", &love_ordered)?;
            }
        }

        // 2) Custom user playlists and their tracks
        let mut existing_list_ids: HashSet<String> =
            collect_ordered_ids(&tx, "SELECT id FROM my_list")?
                .into_iter()
                .collect();
        for (list, tracks) in legacy_lists.iter().zip(legacy_list_tracks.iter()) {
            if existing_list_ids.insert(list.id.clone()) {
                tx.execute(
                    "INSERT INTO my_list \
                     (id, name, source, sourceListId, position, locationUpdateTime, kind, created_at, updated_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        list.id,
                        list.name,
                        list.source,
                        list.source_list_id,
                        list.position,
                        list.location_update_time,
                        default_list_kind(list.source_list_id.as_deref()),
                        now,
                        now
                    ],
                )
                .map_err(|e| e.to_string())?;
                report.imported_user_lists += 1;
            }

            let mut ordered = query_ordered_music_ids(&tx, &list.id)?;
            {
                let mut existing: HashSet<String> = ordered.iter().cloned().collect();
                let mut new_ids = Vec::new();
                let mut stmt = tx
                    .prepare(
                        "INSERT OR IGNORE INTO my_list_music_info \
                         (id, listId, name, singer, source, interval, meta, added_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
                    )
                    .map_err(|e| e.to_string())?;
                for track in tracks {
                    if !existing.insert(track.id.clone()) {
                        report.skipped_duplicates += 1;
                        continue;
                    }
                    stmt.execute(params![
                        track.id,
                        list.id,
                        track.name,
                        track.singer,
                        track.source,
                        track.interval,
                        track.meta
                    ])
                    .map_err(|e| e.to_string())?;
                    new_ids.push(track.id.clone());
                    report.imported_list_tracks += 1;
                }
                drop(stmt);
                if !new_ids.is_empty() {
                    ordered.extend(new_ids);
                    rewrite_list_order(&tx, &list.id, &ordered)?;
                }
            }
        }

        if report.imported_user_lists > 0 {
            let ordered_list_ids = collect_ordered_ids(
                &tx,
                "SELECT id FROM my_list ORDER BY position ASC, rowid ASC",
            )?;
            update_user_list_positions(&tx, &ordered_list_ids)?;
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(report)
    }
}

fn default_list_kind(source_list_id: Option<&str>) -> String {
    if source_list_id.map(|s| !s.is_empty()).unwrap_or(false) {
        "collected".to_string()
    } else {
        "created".to_string()
    }
}

struct LegacyLxTrack {
    id: String,
    name: String,
    singer: String,
    source: String,
    interval: Option<String>,
    meta: String,
}

struct LegacyLxList {
    id: String,
    name: String,
    source: Option<String>,
    source_list_id: Option<String>,
    position: i64,
    location_update_time: Option<i64>,
}

fn open_legacy_lx_readonly(legacy_db_path: &Path) -> Result<Connection, String> {
    Connection::open_with_flags(
        legacy_db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("failed to open legacy database {:?}: {e}", legacy_db_path))
}

fn legacy_table_exists(conn: &Connection, table: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
        params![table],
        |_| Ok(()),
    )
    .optional()
    .map(|row| row.is_some())
    .map_err(|e| format!("failed to inspect legacy database schema: {e}"))
}

fn read_legacy_lx_tracks(
    conn: &Connection,
    list_id: &str,
    has_order_table: bool,
) -> Result<Vec<LegacyLxTrack>, String> {
    // Only the legacy columns (id, listId, name, singer, source, interval, meta)
    // are guaranteed to exist in the original Electron database.
    let sql = if has_order_table {
        "SELECT m.id, COALESCE(m.name, ''), COALESCE(m.singer, ''), \
                COALESCE(m.source, ''), m.interval, m.meta \
         FROM my_list_music_info m \
         LEFT JOIN my_list_music_info_order o \
           ON o.listId = m.listId AND o.musicInfoId = m.id \
         WHERE m.listId = ?1 \
         ORDER BY COALESCE(o.\"order\", 2147483647) ASC, m.rowid ASC"
    } else {
        "SELECT m.id, COALESCE(m.name, ''), COALESCE(m.singer, ''), \
                COALESCE(m.source, ''), m.interval, m.meta \
         FROM my_list_music_info m \
         WHERE m.listId = ?1 \
         ORDER BY m.rowid ASC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![list_id], |row| {
            let meta: Option<String> = row.get(5)?;
            let meta = meta
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "{}".to_string());
            Ok(LegacyLxTrack {
                id: row.get(0)?,
                name: row.get(1)?,
                singer: row.get(2)?,
                source: row.get(3)?,
                interval: row.get(4)?,
                meta,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut tracks = Vec::new();
    for row in rows {
        tracks.push(row.map_err(|e| e.to_string())?);
    }
    Ok(tracks)
}

fn read_legacy_lx_lists(conn: &Connection) -> Result<Vec<LegacyLxList>, String> {
    // Original my_list only has (id, name, source, sourceListId, position, locationUpdateTime);
    // newer columns (kind / cover_url / description / creator / created_at / updated_at)
    // must never be referenced here.
    let mut stmt = conn
        .prepare(
            "SELECT id, COALESCE(name, ''), source, sourceListId, \
                    COALESCE(position, 0), locationUpdateTime \
             FROM my_list \
             ORDER BY position ASC, rowid ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(LegacyLxList {
                id: row.get(0)?,
                name: row.get(1)?,
                source: row.get(2)?,
                source_list_id: row.get(3)?,
                position: row.get(4)?,
                location_update_time: row.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut lists = Vec::new();
    for row in rows {
        let list = row.map_err(|e| e.to_string())?;
        if matches!(list.id.as_str(), "default" | "love" | "temp") {
            continue;
        }
        lists.push(list);
    }
    Ok(lists)
}

fn resolve_source(row_source: Option<&str>, prefix: &str) -> String {
    match row_source {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => prefix.to_string(),
    }
}

fn insert_library_album(conn: &Connection, album: &LibraryAlbumInfo) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO library_albums (id, source, album_id, name, artist, artist_id, pic_url, publish_time, song_count, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            album.id,
            album.source,
            album.album_id,
            album.name,
            album.artist,
            album.artist_id,
            album.pic_url,
            album.publish_time,
            album.song_count,
            album.added_at
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn insert_library_artist(conn: &Connection, artist: &LibraryArtistInfo) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO library_artists (id, source, singer_id, name, avatar_url, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            artist.id,
            artist.source,
            artist.singer_id,
            artist.name,
            artist.avatar_url,
            artist.added_at
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn delete_list_rows(tx: &Connection, list_id: &str) -> Result<(), String> {
    tx.execute("DELETE FROM my_list WHERE id = ?1", params![list_id])
        .map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM my_list_music_info WHERE listId = ?1",
        params![list_id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM my_list_music_info_order WHERE listId = ?1",
        params![list_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn first_track_singer_and_pic(
    tx: &Connection,
    list_id: &str,
) -> Result<(String, Option<String>), String> {
    let row: Option<(String, String)> = tx
        .query_row(
            "SELECT m.singer, m.meta \
             FROM my_list_music_info m \
             LEFT JOIN my_list_music_info_order o ON m.listId = o.listId AND m.id = o.musicInfoId \
             WHERE m.listId = ?1 \
             ORDER BY COALESCE(o.\"order\", 2147483647) ASC LIMIT 1",
            params![list_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((singer, meta_str)) = row else {
        return Ok((String::new(), None));
    };
    let meta: Value = serde_json::from_str(&meta_str).unwrap_or_else(|_| json!({}));
    let pic_url = meta
        .get("picUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok((singer, pic_url))
}

fn prune_music_url_rows(tx: &rusqlite::Transaction<'_>, limit: i64) -> Result<(), String> {
    // Keep the limit-th newest row itself; a missing cutoff (NULL) deletes nothing.
    tx.execute(
        "DELETE FROM music_url WHERE rowid < (
            SELECT rowid FROM music_url ORDER BY rowid DESC LIMIT 1 OFFSET ?1
        )",
        params![limit - 1],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn init_schema(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS \"db_info\" (
            \"id\" INTEGER NOT NULL UNIQUE,
            \"field_name\" TEXT,
            \"field_value\" TEXT,
            PRIMARY KEY(\"id\" AUTOINCREMENT)
        );
        CREATE TABLE IF NOT EXISTS \"my_list\" (
            \"id\" TEXT NOT NULL,
            \"name\" TEXT NOT NULL,
            \"source\" TEXT,
            \"sourceListId\" TEXT,
            \"position\" INTEGER NOT NULL,
            \"locationUpdateTime\" INTEGER,
            PRIMARY KEY(\"id\")
        );
        CREATE TABLE IF NOT EXISTS \"my_list_music_info\" (
            \"id\" TEXT NOT NULL,
            \"listId\" TEXT NOT NULL,
            \"name\" TEXT NOT NULL,
            \"singer\" TEXT NOT NULL,
            \"source\" TEXT NOT NULL,
            \"interval\" TEXT,
            \"meta\" TEXT NOT NULL,
            UNIQUE(\"id\",\"listId\")
        );
        CREATE INDEX IF NOT EXISTS \"index_my_list_music_info\" ON \"my_list_music_info\" (\"id\", \"listId\");
        CREATE TABLE IF NOT EXISTS \"my_list_music_info_order\" (
            \"listId\" TEXT NOT NULL,
            \"musicInfoId\" TEXT NOT NULL,
            \"order\" INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS \"index_my_list_music_info_order\" ON \"my_list_music_info_order\" (\"listId\", \"musicInfoId\");
        CREATE TABLE IF NOT EXISTS \"music_info_other_source\" (
            \"source_id\" TEXT NOT NULL,
            \"id\" TEXT NOT NULL,
            \"source\" TEXT NOT NULL,
            \"name\" TEXT NOT NULL,
            \"singer\" TEXT NOT NULL,
            \"meta\" TEXT NOT NULL,
            \"order\" INTEGER NOT NULL,
            UNIQUE(\"source_id\",\"id\")
        );
        CREATE INDEX IF NOT EXISTS \"index_music_info_other_source\" ON \"music_info_other_source\" (\"source_id\", \"id\");
        CREATE TABLE IF NOT EXISTS \"lyric\" (
            \"id\" TEXT NOT NULL,
            \"source\" TEXT NOT NULL,
            \"provider\" TEXT NOT NULL DEFAULT 'legacy',
            \"type\" TEXT NOT NULL,
            \"text\" TEXT NOT NULL,
            UNIQUE(\"id\", \"source\", \"provider\", \"type\")
        );
        CREATE TABLE IF NOT EXISTS \"music_url\" (
            \"id\" TEXT NOT NULL,
            \"url\" TEXT NOT NULL
        );
        CREATE INDEX IF NOT EXISTS \"index_music_url_id\" ON \"music_url\" (\"id\");
        CREATE TABLE IF NOT EXISTS audio_analysis_cache (
            cache_key TEXT NOT NULL,
            segment_kind TEXT NOT NULL,
            analyzer_version INTEGER NOT NULL,
            payload_json TEXT NOT NULL,
            updated_at INTEGER NOT NULL,
            PRIMARY KEY (cache_key, segment_kind)
        );
        CREATE INDEX IF NOT EXISTS index_audio_analysis_updated_at ON audio_analysis_cache(updated_at DESC);
        CREATE TABLE IF NOT EXISTS \"download_list\" (
            \"id\" TEXT NOT NULL,
            \"isComplate\" INTEGER NOT NULL,
            \"status\" TEXT NOT NULL,
            \"statusText\" TEXT NOT NULL,
            \"progress_downloaded\" INTEGER NOT NULL,
            \"progress_total\" INTEGER NOT NULL,
            \"url\" TEXT,
            \"quality\" TEXT NOT NULL,
            \"ext\" TEXT NOT NULL,
            \"fileName\" TEXT NOT NULL,
            \"filePath\" TEXT NOT NULL,
            \"musicInfo\" TEXT NOT NULL,
            \"position\" INTEGER NOT NULL,
            PRIMARY KEY(\"id\")
        );
        CREATE TABLE IF NOT EXISTS \"dislike_list\" (
            \"type\" TEXT NOT NULL,
            \"content\" TEXT NOT NULL,
            \"meta\" TEXT
        );
        CREATE TABLE IF NOT EXISTS \"local_watch_dirs\" (
            \"dir_path\" TEXT NOT NULL PRIMARY KEY,
            \"list_id\" TEXT NOT NULL,
            \"recursive\" INTEGER NOT NULL DEFAULT 1,
            \"added_at\" INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS \"local_file_index\" (
            \"file_path\" TEXT NOT NULL PRIMARY KEY,
            \"dir_path\" TEXT NOT NULL,
            \"mtime_ms\" INTEGER NOT NULL,
            \"file_size\" INTEGER NOT NULL,
            \"meta_json\" TEXT NOT NULL,
            \"updated_at\" INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS \"index_local_file_dir\" ON \"local_file_index\" (\"dir_path\");
        CREATE TABLE IF NOT EXISTS \"library_albums\" (
            \"id\" TEXT PRIMARY KEY,
            \"source\" TEXT NOT NULL,
            \"album_id\" TEXT NOT NULL,
            \"name\" TEXT NOT NULL,
            \"artist\" TEXT NOT NULL,
            \"artist_id\" TEXT,
            \"pic_url\" TEXT,
            \"publish_time\" TEXT,
            \"song_count\" INTEGER,
            \"added_at\" INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS \"library_artists\" (
            \"id\" TEXT PRIMARY KEY,
            \"source\" TEXT NOT NULL,
            \"singer_id\" TEXT,
            \"name\" TEXT NOT NULL,
            \"avatar_url\" TEXT,
            \"added_at\" INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS \"library_artist_avatar_cache\" (
            \"cache_key\" TEXT PRIMARY KEY,
            \"singer_id\" TEXT,
            \"avatar_url\" TEXT NOT NULL,
            \"updated_at\" INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS \"lyric_offset\" (
            \"id\" TEXT PRIMARY KEY,
            \"offset_ms\" INTEGER NOT NULL,
            \"updated_at\" INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| format!("failed to init sqlite schema: {e}"))?;

    // Idempotent column migrations for pre-library databases
    ensure_column(conn, "my_list", "kind", "TEXT NOT NULL DEFAULT 'created'")?;
    ensure_column(conn, "my_list", "cover_url", "TEXT")?;
    ensure_column(conn, "my_list", "description", "TEXT")?;
    ensure_column(conn, "my_list", "creator", "TEXT")?;
    ensure_column(conn, "my_list", "created_at", "INTEGER")?;
    ensure_column(conn, "my_list", "updated_at", "INTEGER")?;
    ensure_column(conn, "my_list_music_info", "added_at", "INTEGER")?;

    let ver: Option<String> = conn
        .query_row(
            "SELECT field_value FROM db_info WHERE field_name = 'version' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if ver.is_none() {
        conn.execute(
            "INSERT INTO db_info (field_name, field_value) VALUES ('version', '3')",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ensure_column(conn: &Connection, table: &str, column: &str, col_def: &str) -> Result<(), String> {
    let pragma = format!("PRAGMA table_info(\"{table}\")");
    let mut stmt = conn.prepare(&pragma).map_err(|e| e.to_string())?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(stmt);
    if cols.iter().any(|c| c == column) {
        return Ok(());
    }
    let sql = format!("ALTER TABLE \"{table}\" ADD COLUMN \"{column}\" {col_def}");
    conn.execute(&sql, [])
        .map_err(|e| format!("failed to add column {table}.{column}: {e}"))?;
    Ok(())
}

fn collect_ordered_ids(tx: &Connection, sql: &str) -> Result<Vec<String>, String> {
    let mut stmt = tx.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    for r in rows {
        ids.push(r.map_err(|e| e.to_string())?);
    }
    Ok(ids)
}

fn update_user_list_positions(tx: &Connection, ordered_ids: &[String]) -> Result<(), String> {
    let mut stmt = tx
        .prepare("UPDATE my_list SET position = ?1 WHERE id = ?2")
        .map_err(|e| e.to_string())?;
    for (idx, id) in ordered_ids.iter().enumerate() {
        stmt.execute(params![idx as i64, id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn query_ordered_music_ids(tx: &Connection, list_id: &str) -> Result<Vec<String>, String> {
    let mut stmt = tx
        .prepare(
            "SELECT m.id \
             FROM my_list_music_info m \
             LEFT JOIN my_list_music_info_order o ON m.listId = o.listId AND m.id = o.musicInfoId \
             WHERE m.listId = ?1 \
             ORDER BY COALESCE(o.\"order\", 2147483647) ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![list_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    for r in rows {
        ids.push(r.map_err(|e| e.to_string())?);
    }
    Ok(ids)
}

fn rewrite_list_order(tx: &Connection, list_id: &str, ids: &[String]) -> Result<(), String> {
    tx.execute(
        "DELETE FROM my_list_music_info_order WHERE listId = ?1",
        params![list_id],
    )
    .map_err(|e| e.to_string())?;
    let mut stmt = tx
        .prepare("INSERT INTO my_list_music_info_order (listId, musicInfoId, \"order\") VALUES (?1, ?2, ?3)")
        .map_err(|e| e.to_string())?;
    for (idx, id) in ids.iter().enumerate() {
        stmt.execute(params![list_id, id, idx as i64])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn insert_list_tracks(tx: &Connection, list_id: &str, tracks: &[Value]) -> Result<(), String> {
    let mut info_stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO my_list_music_info (id, listId, name, singer, source, interval, meta, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .map_err(|e| e.to_string())?;
    let mut ordered_ids = Vec::with_capacity(tracks.len());
    let mut seen = HashSet::new();
    for track in tracks {
        let Some(music_id) = track.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if !seen.insert(music_id.to_string()) {
            continue;
        }
        let name = track.get("name").and_then(|v| v.as_str()).unwrap_or_default();
        let singer = track
            .get("singer")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let source = track
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let interval = track.get("interval").and_then(|v| v.as_str());
        let meta = track
            .get("meta")
            .map(|m| m.to_string())
            .unwrap_or_else(|| "{}".to_string());
        // Legacy restored tracks carry no timestamp; never fabricate one here.
        let added_at = track.get("addedAt").and_then(|v| v.as_i64());
        info_stmt
            .execute(params![music_id, list_id, name, singer, source, interval, meta, added_at])
            .map_err(|e| e.to_string())?;
        ordered_ids.push(music_id.to_string());
    }
    drop(info_stmt);
    rewrite_list_order(tx, list_id, &ordered_ids)
}

fn add_music_to_list_tx(
    tx: &Connection,
    list_id: &str,
    music_infos: &[Value],
    location_type: &str,
    fabricate_added_at: bool,
) -> Result<(), String> {
    let existing = query_ordered_music_ids(tx, list_id)?;
    let existing_set: HashSet<String> = existing.iter().cloned().collect();
    let now = now_ms();

    let mut info_stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO my_list_music_info (id, listId, name, singer, source, interval, meta, added_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .map_err(|e| e.to_string())?;

    let mut new_ids = Vec::new();
    let mut new_seen = HashSet::new();
    for track in music_infos {
        let Some(music_id) = track.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        if existing_set.contains(music_id) || !new_seen.insert(music_id.to_string()) {
            continue;
        }
        let name = track.get("name").and_then(|v| v.as_str()).unwrap_or_default();
        let singer = track
            .get("singer")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let source = track
            .get("source")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let interval = track.get("interval").and_then(|v| v.as_str());
        let meta = track
            .get("meta")
            .map(|m| m.to_string())
            .unwrap_or_else(|| "{}".to_string());
        let added_at = track
            .get("addedAt")
            .and_then(|v| v.as_i64())
            .or_else(|| if fabricate_added_at { Some(now) } else { None });
        info_stmt
            .execute(params![music_id, list_id, name, singer, source, interval, meta, added_at])
            .map_err(|e| e.to_string())?;
        new_ids.push(music_id.to_string());
    }
    drop(info_stmt);

    let combined = if location_type == "top" {
        let mut v = new_ids;
        v.extend(existing);
        v
    } else {
        let mut v = existing;
        v.extend(new_ids);
        v
    };
    rewrite_list_order(tx, list_id, &combined)
}

fn remove_music_from_list_tx(tx: &Connection, list_id: &str, ids: &[String]) -> Result<(), String> {
    let mut info_stmt = tx
        .prepare("DELETE FROM my_list_music_info WHERE listId = ?1 AND id = ?2")
        .map_err(|e| e.to_string())?;
    let mut order_stmt = tx
        .prepare("DELETE FROM my_list_music_info_order WHERE listId = ?1 AND musicInfoId = ?2")
        .map_err(|e| e.to_string())?;
    for id in ids {
        info_stmt
            .execute(params![list_id, id])
            .map_err(|e| e.to_string())?;
        order_stmt
            .execute(params![list_id, id])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn get_lyric_by_source_conn(
    conn: &Connection,
    id: &str,
    source: &str,
) -> Result<LyricInfo, String> {
    let mut stmt = conn
        .prepare("SELECT provider, type, text FROM lyric WHERE id = ?1 AND source = ?2")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![id, source], |row| {
            let provider: String = row.get(0)?;
            let lrc_type: String = row.get(1)?;
            let text_b64: String = row.get(2)?;
            Ok((provider, lrc_type, text_b64))
        })
        .map_err(|e| e.to_string())?;

    let mut by_provider: HashMap<String, HashMap<String, String>> = HashMap::new();
    for r in rows {
        let (provider, lrc_type, text_b64) = r.map_err(|e| e.to_string())?;
        if !LYRIC_TYPES.contains(&lrc_type.as_str()) {
            continue;
        }
        let decoded = decode_base64_utf8(&text_b64);
        by_provider
            .entry(provider)
            .or_default()
            .insert(lrc_type, decoded);
    }

    if by_provider.is_empty() {
        return Ok(LyricInfo::default());
    }

    let chosen_provider = choose_lyric_provider(&by_provider);
    let Some(provider) = chosen_provider else {
        return Ok(LyricInfo::default());
    };
    let map = by_provider.get(&provider);
    let get_field = |k: &str| -> Option<String> {
        map.and_then(|m| m.get(k))
            .filter(|s| !s.is_empty())
            .cloned()
    };

    Ok(LyricInfo {
        lyric: get_field("lyric").unwrap_or_default(),
        tlyric: get_field("tlyric"),
        rlyric: get_field("rlyric"),
        lxlyric: get_field("lxlyric"),
        ttml: get_field("ttml"),
        provider: Some(provider),
    })
}

fn choose_lyric_provider(by_provider: &HashMap<String, HashMap<String, String>>) -> Option<String> {
    let has_content = |m: &HashMap<String, String>| -> bool {
        m.get("lyric").is_some_and(|s| !s.is_empty())
            || m.get("ttml").is_some_and(|s| !s.is_empty())
            || m.get("lxlyric").is_some_and(|s| !s.is_empty())
    };

    for &p in PROVIDER_PRIORITY {
        if let Some(m) = by_provider.get(p) {
            if has_content(m) {
                return Some(p.to_string());
            }
        }
    }
    let mut fallback: Vec<&String> = by_provider
        .iter()
        .filter(|(_, m)| has_content(m))
        .map(|(k, _)| k)
        .collect();
    fallback.sort();
    fallback.first().map(|s| (*s).clone())
}

fn decode_base64_utf8(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    match BASE64.decode(raw.trim()) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => raw.to_string(),
    }
}

fn parse_dislike_rules(rules: &str) -> DislikeInfoDto {
    let mut names = Vec::new();
    let mut names_set = HashSet::new();
    let mut music_names = Vec::new();
    let mut music_set = HashSet::new();
    let mut singer_names = Vec::new();
    let mut singer_set = HashSet::new();
    let mut canonical_lines = Vec::new();
    let mut line_set = HashSet::new();

    for raw_line in rules.lines() {
        if raw_line.is_empty() {
            continue;
        }
        let mut parts = raw_line.splitn(2, '@');
        let raw_name = parts.next().unwrap_or("");
        let raw_singer = parts.next().unwrap_or("");
        let name = raw_name.replace('@', "#").to_lowercase().trim().to_string();
        let singer = raw_singer
            .replace('@', "#")
            .to_lowercase()
            .trim()
            .to_string();

        if !name.is_empty() {
            if !singer.is_empty() {
                let rule = format!("{name}@{singer}");
                if names_set.insert(rule.clone()) {
                    names.push(rule.clone());
                }
                if line_set.insert(rule.clone()) {
                    canonical_lines.push(rule);
                }
            } else {
                if music_set.insert(name.clone()) {
                    music_names.push(name.clone());
                }
                if line_set.insert(name.clone()) {
                    canonical_lines.push(name);
                }
            }
        } else if !singer.is_empty() {
            if singer_set.insert(singer.clone()) {
                singer_names.push(singer.clone());
            }
            let rule = format!("@{singer}");
            if line_set.insert(rule.clone()) {
                canonical_lines.push(rule);
            }
        }
    }

    DislikeInfoDto {
        names,
        music_names,
        singer_names,
        rules: canonical_lines.join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_index_entry(
        file_path: &str,
        mtime_ms: i64,
        file_size: u64,
        meta_json: &str,
    ) -> LocalFileIndexEntry {
        LocalFileIndexEntry {
            file_path: file_path.to_string(),
            mtime_ms,
            file_size,
            meta_json: meta_json.to_string(),
        }
    }

    fn local_index_snapshot(db: &SqliteDb) -> Vec<(String, LocalFileIndexEntry, i64)> {
        let conn = db.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT dir_path, file_path, mtime_ms, file_size, meta_json, updated_at \
                 FROM local_file_index ORDER BY file_path",
            )
            .unwrap();
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    LocalFileIndexEntry {
                        file_path: row.get(1)?,
                        mtime_ms: row.get(2)?,
                        file_size: row.get(3)?,
                        meta_json: row.get(4)?,
                    },
                    row.get(5)?,
                ))
            })
            .unwrap();
        rows.collect::<Result<Vec<_>, _>>().unwrap()
    }

    #[test]
    fn local_watch_schema_is_created_idempotently_for_new_and_existing_databases() {
        for existing_database in [false, true] {
            let conn = Connection::open_in_memory().unwrap();
            if existing_database {
                conn.execute_batch(
                    "CREATE TABLE music_url (id TEXT NOT NULL, url TEXT NOT NULL);
                     INSERT INTO music_url VALUES ('legacy', 'legacy-url');",
                )
                .unwrap();
            }
            init_schema(&conn).unwrap();
            for (table, columns) in [
                (
                    "local_watch_dirs",
                    vec!["dir_path", "list_id", "recursive", "added_at"],
                ),
                (
                    "local_file_index",
                    vec![
                        "file_path",
                        "dir_path",
                        "mtime_ms",
                        "file_size",
                        "meta_json",
                        "updated_at",
                    ],
                ),
            ] {
                let mut stmt = conn
                    .prepare(&format!("PRAGMA table_info(\"{table}\")"))
                    .unwrap();
                let actual: Vec<(String, bool, bool)> = stmt
                    .query_map([], |row| Ok((row.get(1)?, row.get(3)?, row.get(5)?)))
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap();
                let expected: Vec<_> = columns
                    .iter()
                    .enumerate()
                    .map(|(i, name)| (name.to_string(), true, i == 0))
                    .collect();
                assert_eq!(actual, expected, "{table}");
            }
            let index_column: String = conn
                .query_row("PRAGMA index_info('index_local_file_dir')", [], |row| {
                    row.get(2)
                })
                .unwrap();
            assert_eq!(index_column, "dir_path");
            conn.execute(
                "INSERT INTO local_watch_dirs (dir_path, list_id) VALUES ('music', 'local')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO local_file_index (file_path, dir_path, mtime_ms, file_size, meta_json) \
                 VALUES ('music/a.flac', 'music', 12, 34, '{}')",
                [],
            )
            .unwrap();
            init_schema(&conn).unwrap();
            init_schema(&conn).unwrap();
            let defaults: (bool, i64, i64) = conn
                .query_row(
                    "SELECT d.recursive, d.added_at, f.updated_at FROM local_watch_dirs d \
                     JOIN local_file_index f ON f.dir_path = d.dir_path",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .unwrap();
            assert_eq!(defaults, (true, 0, 0));
            assert!(conn
                .execute(
                    "INSERT INTO local_watch_dirs VALUES ('music', 'duplicate', 0, 1)",
                    []
                )
                .is_err());
            assert!(conn
                .execute(
                    "INSERT INTO local_file_index VALUES ('music/a.flac', 'other', 1, 2, '{}', 3)",
                    [],
                )
                .is_err());
            if existing_database {
                let url: String = conn
                    .query_row("SELECT url FROM music_url WHERE id = 'legacy'", [], |row| {
                        row.get(0)
                    })
                    .unwrap();
                assert_eq!(url, "legacy-url");
            }
        }
    }

    #[test]
    fn local_watch_dir_serialization_uses_camel_case() {
        let dir = LocalWatchDir {
            dir_path: "F:/Music".to_string(),
            list_id: "local-list".to_string(),
            recursive: true,
            added_at: 123,
            track_count: 2,
        };
        let value = json!({
            "dirPath": "F:/Music",
            "listId": "local-list",
            "recursive": true,
            "addedAt": 123,
            "trackCount": 2,
        });
        assert_eq!(serde_json::to_value(&dir).unwrap(), value);
        assert_eq!(serde_json::from_value::<LocalWatchDir>(value).unwrap(), dir);
    }

    #[test]
    fn local_watch_dir_upsert_roundtrips_and_updates_without_losing_indexed_tracks() {
        let db = SqliteDb::open_in_memory();
        let dir_path = r"F:\音乐\Artist's Music";
        assert!(db.list_local_watch_dirs().unwrap().is_empty());
        assert_eq!(db.get_local_watch_dir(dir_path).unwrap(), None);
        assert!(db
            .get_local_index_entries_for_dir(dir_path)
            .unwrap()
            .is_empty());
        assert_eq!(db.apply_local_index_diff(dir_path, &[], &[], 0).unwrap(), 0);

        db.upsert_local_watch_dir(dir_path, "local'list", true, 100)
            .unwrap();
        let mut expected = LocalWatchDir {
            dir_path: dir_path.to_string(),
            list_id: "local'list".to_string(),
            recursive: true,
            added_at: 100,
            track_count: 0,
        };
        assert_eq!(
            db.get_local_watch_dir(dir_path).unwrap(),
            Some(expected.clone())
        );
        let entry = local_index_entry(
            &format!(r"{dir_path}\track.flac"),
            1234,
            5678,
            r#"{"title":"Artist's song"}"#,
        );
        db.apply_local_index_diff(dir_path, std::slice::from_ref(&entry), &[], 200)
            .unwrap();
        let before = local_index_snapshot(&db);
        db.upsert_local_watch_dir(dir_path, "replacement", false, 300)
            .unwrap();
        db.upsert_local_watch_dir(dir_path, "replacement", false, 300)
            .unwrap();
        expected.list_id = "replacement".to_string();
        expected.recursive = false;
        expected.added_at = 300;
        expected.track_count = 1;
        assert_eq!(
            db.get_local_watch_dir(dir_path).unwrap(),
            Some(expected.clone())
        );
        assert_eq!(db.list_local_watch_dirs().unwrap(), vec![expected]);
        assert_eq!(local_index_snapshot(&db), before);
    }

    #[test]
    fn local_watch_dirs_are_ordered_by_added_at_with_exact_per_directory_counts() {
        let db = SqliteDb::open_in_memory();
        for (dir_path, list_id, recursive, added_at) in [
            ("music", "parent", true, 300),
            ("music/live", "nested", false, 100),
            ("empty", "empty-list", true, 200),
        ] {
            db.upsert_local_watch_dir(dir_path, list_id, recursive, added_at)
                .unwrap();
        }
        db.apply_local_index_diff(
            "music",
            &[
                local_index_entry("music/a.flac", 1, 10, "{}"),
                local_index_entry("music/b.flac", 2, 20, "{}"),
            ],
            &[],
            10,
        )
        .unwrap();
        for dir_path in ["music/live", "unwatched"] {
            db.apply_local_index_diff(
                dir_path,
                &[local_index_entry(
                    &format!("{dir_path}/c.flac"),
                    3,
                    30,
                    "{}",
                )],
                &[],
                10,
            )
            .unwrap();
        }
        let dirs = db.list_local_watch_dirs().unwrap();
        let summary: Vec<_> = dirs
            .iter()
            .map(|dir| (dir.dir_path.as_str(), dir.track_count))
            .collect();
        assert_eq!(summary, vec![("music/live", 1), ("empty", 0), ("music", 2)]);
        for dir in dirs {
            assert_eq!(db.get_local_watch_dir(&dir.dir_path).unwrap(), Some(dir));
        }
        assert_eq!(db.get_local_watch_dir("unwatched").unwrap(), None);
    }

    #[test]
    fn local_index_diff_adds_updates_and_removes_only_requested_directory_entries() {
        let db = SqliteDb::open_in_memory();
        db.upsert_local_watch_dir("music", "local", true, 1)
            .unwrap();
        let original = local_index_entry("music/a.flac", 1, 10, r#"{"title":"old"}"#);
        let removed = local_index_entry("music/b.flac", 2, 20, "{}");
        let unchanged = local_index_entry("music/c.flac", 3, 30, "raw metadata");
        let other = local_index_entry("other/a.flac", 4, 40, "{}");
        assert_eq!(
            db.apply_local_index_diff(
                "music",
                &[original.clone(), removed.clone(), unchanged.clone()],
                &[],
                10,
            )
            .unwrap(),
            3
        );
        db.apply_local_index_diff("other", std::slice::from_ref(&other), &[], 11)
            .unwrap();
        let updated = local_index_entry("music/a.flac", 100, 1000, r#"{"title":"new"}"#);
        let added = local_index_entry("music/d.flac", 5, 0, "{}");
        let removals = vec![
            removed.file_path.clone(),
            other.file_path.clone(),
            "missing.flac".to_string(),
            removed.file_path.clone(),
        ];
        for _ in 0..2 {
            assert_eq!(
                db.apply_local_index_diff(
                    "music",
                    &[updated.clone(), added.clone()],
                    &removals,
                    20
                )
                .unwrap(),
                3
            );
        }
        let expected = HashMap::from([
            (updated.file_path.clone(), updated.clone()),
            (unchanged.file_path.clone(), unchanged.clone()),
            (added.file_path.clone(), added.clone()),
        ]);
        assert_eq!(
            db.get_local_index_entries_for_dir("music").unwrap(),
            expected
        );
        assert_eq!(
            db.get_local_index_entries_for_dir("other").unwrap(),
            HashMap::from([(other.file_path.clone(), other.clone())])
        );
        assert_eq!(
            db.get_local_watch_dir("music")
                .unwrap()
                .unwrap()
                .track_count,
            3
        );
        assert_eq!(
            local_index_snapshot(&db),
            vec![
                ("music".to_string(), updated.clone(), 20),
                ("music".to_string(), unchanged, 10),
                ("music".to_string(), added, 20),
                ("other".to_string(), other, 11),
            ]
        );
        let before = local_index_snapshot(&db);
        assert_eq!(db.apply_local_index_diff("music", &[], &[], 99).unwrap(), 3);
        assert_eq!(local_index_snapshot(&db), before);
        // Removal happens before upsert, so a path in both inputs is retained.
        assert_eq!(
            db.apply_local_index_diff(
                "music",
                std::slice::from_ref(&updated),
                std::slice::from_ref(&updated.file_path),
                30,
            )
            .unwrap(),
            3
        );
        assert_eq!(
            db.get_local_index_entries_for_dir("music").unwrap(),
            expected
        );
        let all_paths: Vec<_> = expected.into_keys().collect();
        assert_eq!(
            db.apply_local_index_diff("music", &[], &all_paths, 40)
                .unwrap(),
            0
        );
        assert!(db
            .get_local_index_entries_for_dir("music")
            .unwrap()
            .is_empty());
        assert_eq!(db.list_local_watch_dirs().unwrap()[0].track_count, 0);
    }

    #[test]
    fn local_index_diff_reassigns_conflicting_paths_and_last_upsert_wins() {
        let db = SqliteDb::open_in_memory();
        for dir_path in ["music", "music/live"] {
            db.upsert_local_watch_dir(dir_path, dir_path, true, 1)
                .unwrap();
        }
        let original = local_index_entry("music/live/a.flac", 1, 10, "{}");
        let updated = local_index_entry(&original.file_path, 2, 20, "changed");
        db.apply_local_index_diff("music", std::slice::from_ref(&original), &[], 10)
            .unwrap();
        assert_eq!(
            db.apply_local_index_diff("music/live", &[original, updated.clone()], &[], 20)
                .unwrap(),
            1
        );
        assert!(db
            .get_local_index_entries_for_dir("music")
            .unwrap()
            .is_empty());
        assert_eq!(
            db.get_local_index_entries_for_dir("music/live").unwrap(),
            HashMap::from([(updated.file_path.clone(), updated.clone())])
        );
        assert_eq!(
            db.get_local_watch_dir("music")
                .unwrap()
                .unwrap()
                .track_count,
            0
        );
        assert_eq!(
            db.get_local_watch_dir("music/live")
                .unwrap()
                .unwrap()
                .track_count,
            1
        );
        assert_eq!(
            db.apply_local_index_diff("music", &[], &[updated.file_path], 30)
                .unwrap(),
            0
        );
        assert_eq!(
            db.get_local_index_entries_for_dir("music/live")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn local_index_diff_rolls_back_deletes_inserts_updates_and_timestamps_on_sql_errors() {
        for (event, blocked_path) in [
            ("DELETE", "music/b.flac"),
            ("INSERT", "music/blocked.flac"),
            ("UPDATE", "music/c.flac"),
        ] {
            let db = SqliteDb::open_in_memory();
            db.upsert_local_watch_dir("music", "local", true, 1)
                .unwrap();
            let a = local_index_entry("music/a.flac", 1, 10, "a");
            let b = local_index_entry("music/b.flac", 2, 20, "b");
            let c = local_index_entry("music/c.flac", 3, 30, "c");
            db.apply_local_index_diff("music", &[a.clone(), b.clone(), c], &[], 10)
                .unwrap();
            db.apply_local_index_diff(
                "other",
                &[local_index_entry("other/a.flac", 4, 40, "d")],
                &[],
                11,
            )
            .unwrap();
            let before = local_index_snapshot(&db);
            let watch_before = db.list_local_watch_dirs().unwrap();
            let path_column = if event == "DELETE" { "OLD" } else { "NEW" };
            db.conn
                .lock()
                .unwrap()
                .execute_batch(&format!(
                    "CREATE TRIGGER fail_local_index BEFORE {event} ON local_file_index \
                     WHEN {path_column}.file_path = '{blocked_path}' \
                     BEGIN SELECT RAISE(ABORT, 'forced local index failure'); END;"
                ))
                .unwrap();
            let result = db.apply_local_index_diff(
                "music",
                &[
                    local_index_entry("music/new.flac", 100, 1000, "new"),
                    local_index_entry("music/c.flac", 300, 3000, "updated"),
                    local_index_entry("music/blocked.flac", 400, 4000, "blocked"),
                ],
                &[a.file_path, b.file_path],
                20,
            );
            assert!(
                result.unwrap_err().contains("forced local index failure"),
                "{event}"
            );
            assert_eq!(local_index_snapshot(&db), before, "{event}");
            assert_eq!(db.list_local_watch_dirs().unwrap(), watch_before, "{event}");
            assert!(db.conn.lock().unwrap().is_autocommit(), "{event}");
        }
    }

    #[test]
    fn local_index_diff_checks_file_size_range_and_rolls_back_overflow() {
        let db = SqliteDb::open_in_memory();
        let original = local_index_entry("music/a.flac", i64::MIN, i64::MAX as u64, "{}");
        db.apply_local_index_diff("music", std::slice::from_ref(&original), &[], 10)
            .unwrap();
        assert_eq!(
            db.get_local_index_entries_for_dir("music").unwrap()[&original.file_path],
            original
        );
        let before = local_index_snapshot(&db);
        let result = db.apply_local_index_diff(
            "music",
            &[
                local_index_entry("music/new.flac", i64::MAX, 0, ""),
                local_index_entry("music/overflow.flac", 0, u64::MAX, "{}"),
            ],
            &[original.file_path],
            20,
        );
        assert!(result.is_err());
        assert_eq!(local_index_snapshot(&db), before);
        assert!(db.conn.lock().unwrap().is_autocommit());
    }

    #[test]
    fn local_watch_dir_removal_cleans_index_without_affecting_other_directories() {
        let db = SqliteDb::open_in_memory();
        for dir_path in ["music", "music/live", "empty"] {
            db.upsert_local_watch_dir(dir_path, dir_path, true, 1)
                .unwrap();
        }
        let a = local_index_entry("music/a.flac", 1, 10, "{}");
        let b = local_index_entry("music/b.flac", 2, 20, "{}");
        let nested = local_index_entry("music/live/c.flac", 3, 30, "{}");
        db.apply_local_index_diff("music", &[b.clone(), a.clone()], &[], 10)
            .unwrap();
        db.apply_local_index_diff("music/live", std::slice::from_ref(&nested), &[], 11)
            .unwrap();
        assert_eq!(
            db.remove_local_watch_dir("music").unwrap(),
            vec![a.file_path, b.file_path]
        );
        assert_eq!(db.get_local_watch_dir("music").unwrap(), None);
        assert!(db
            .get_local_index_entries_for_dir("music")
            .unwrap()
            .is_empty());
        assert_eq!(
            local_index_snapshot(&db),
            vec![("music/live".to_string(), nested, 11)]
        );
        assert_eq!(
            db.get_local_watch_dir("music/live")
                .unwrap()
                .unwrap()
                .track_count,
            1
        );
        assert!(db.remove_local_watch_dir("music").unwrap().is_empty());
        assert!(db.remove_local_watch_dir("missing").unwrap().is_empty());
        assert!(db.remove_local_watch_dir("empty").unwrap().is_empty());
        assert_eq!(db.get_local_watch_dir("empty").unwrap(), None);
        assert_eq!(db.list_local_watch_dirs().unwrap().len(), 1);
        // Orphaned index entries are cleaned even if the watch row is absent.
        db.apply_local_index_diff(
            "orphan",
            &[local_index_entry("orphan/a.flac", 0, 0, "{}")],
            &[],
            12,
        )
        .unwrap();
        assert_eq!(
            db.remove_local_watch_dir("orphan").unwrap(),
            vec!["orphan/a.flac"]
        );
        assert!(db
            .get_local_index_entries_for_dir("orphan")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn local_watch_dir_removal_rolls_back_index_cleanup_if_either_delete_fails() {
        for table in ["local_file_index", "local_watch_dirs"] {
            let db = SqliteDb::open_in_memory();
            db.upsert_local_watch_dir("music", "local", true, 1)
                .unwrap();
            db.apply_local_index_diff(
                "music",
                &[local_index_entry("music/a.flac", 1, 10, "{}")],
                &[],
                10,
            )
            .unwrap();
            let before = local_index_snapshot(&db);
            let watch_before = db.list_local_watch_dirs().unwrap();
            db.conn
                .lock()
                .unwrap()
                .execute_batch(&format!(
                    "CREATE TRIGGER fail_local_watch_removal BEFORE DELETE ON {table} \
                     BEGIN SELECT RAISE(ABORT, 'forced watch removal failure'); END;"
                ))
                .unwrap();
            assert!(db
                .remove_local_watch_dir("music")
                .unwrap_err()
                .contains("forced watch removal failure"));
            assert_eq!(local_index_snapshot(&db), before, "{table}");
            assert_eq!(db.list_local_watch_dirs().unwrap(), watch_before, "{table}");
            assert!(db.conn.lock().unwrap().is_autocommit(), "{table}");
        }
    }

    #[test]
    fn local_watch_directories_and_index_entries_persist_across_reopening() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_local_watch_test_{}_{}",
            std::process::id(),
            now_ms()
        ));
        let db_path = dir.join("lx.data.db");
        let entry = local_index_entry("music/a.flac", 123, 456, r#"{"title":"persisted"}"#);
        let expected;
        {
            let db = SqliteDb::open(&db_path).unwrap();
            db.upsert_local_watch_dir("music", "local", false, 100)
                .unwrap();
            db.apply_local_index_diff("music", std::slice::from_ref(&entry), &[], 200)
                .unwrap();
            expected = db.list_local_watch_dirs().unwrap();
        }
        {
            let db = SqliteDb::open(&db_path).unwrap();
            assert_eq!(db.list_local_watch_dirs().unwrap(), expected);
            assert_eq!(
                local_index_snapshot(&db),
                vec![("music".to_string(), entry, 200)]
            );
            assert_eq!(
                db.remove_local_watch_dir("music").unwrap(),
                vec!["music/a.flac"]
            );
        }
        {
            let db = SqliteDb::open(&db_path).unwrap();
            assert!(db.list_local_watch_dirs().unwrap().is_empty());
            assert!(local_index_snapshot(&db).is_empty());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn music_url_index_is_created_for_new_and_existing_databases() {
        for existing_table in [false, true] {
            let conn = Connection::open_in_memory().unwrap();
            if existing_table {
                conn.execute_batch(
                    "CREATE TABLE music_url (id TEXT NOT NULL, url TEXT NOT NULL);
                     INSERT INTO music_url VALUES ('legacy', 'legacy-url');",
                )
                .unwrap();
            }
            // Reinitialization must be idempotent too.
            init_schema(&conn).unwrap();
            init_schema(&conn).unwrap();
            let index_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master
                     WHERE type = 'index' AND name = 'index_music_url_id'
                     AND tbl_name = 'music_url'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(index_count, 1);
            let column: String = conn
                .query_row("PRAGMA index_info('index_music_url_id')", [], |r| r.get(2))
                .unwrap();
            assert_eq!(column, "id");
            if existing_table {
                let url: String = conn
                    .query_row("SELECT url FROM music_url WHERE id = 'legacy'", [], |r| {
                        r.get(0)
                    })
                    .unwrap();
                assert_eq!(url, "legacy-url");
            }
        }
    }

    #[test]
    fn music_url_pruning_keeps_exact_newest_rows_at_small_limits() {
        for limit in [1, 3] {
            for total in 0..=5 {
                let mut conn = Connection::open_in_memory().unwrap();
                init_schema(&conn).unwrap();
                let tx = conn.transaction().unwrap();
                for id in 1..=total {
                    tx.execute(
                        "INSERT INTO music_url (id, url) VALUES (?1, ?2)",
                        params![id.to_string(), format!("url-{id}")],
                    )
                    .unwrap();
                }
                prune_music_url_rows(&tx, limit).unwrap();
                tx.commit().unwrap();
                let mut stmt = conn
                    .prepare("SELECT id FROM music_url ORDER BY rowid")
                    .unwrap();
                let ids: Vec<String> = stmt
                    .query_map([], |r| r.get(0))
                    .unwrap()
                    .collect::<Result<_, _>>()
                    .unwrap();
                let expected: Vec<String> = ((total - limit).max(0) + 1..=total)
                    .map(|id| id.to_string())
                    .collect();
                assert_eq!(ids, expected, "limit={limit}, total={total}");
            }
        }
    }

    #[test]
    fn music_url_pruning_preserves_refreshed_duplicate_as_newest() {
        let db = SqliteDb::open_in_memory();
        for id in ["1", "2", "3", "4", "5"] {
            db.save_music_url(id, &format!("url-{id}")).unwrap();
        }
        // Simulate duplicate IDs left in an existing cache.
        db.conn
            .lock()
            .unwrap()
            .execute("INSERT INTO music_url VALUES ('2', 'stale-duplicate')", [])
            .unwrap();
        db.save_music_url("2", "refreshed-url").unwrap();
        assert_eq!(db.get_music_url_count().unwrap(), 5);
        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            prune_music_url_rows(&tx, 3).unwrap();
            tx.commit().unwrap();
            let ids = collect_ordered_ids(&conn, "SELECT id FROM music_url ORDER BY rowid").unwrap();
            assert_eq!(ids, vec!["4", "5", "2"]);
        }
        assert_eq!(db.get_music_url("2").unwrap(), "refreshed-url");
        assert_eq!(db.get_music_url_count().unwrap(), 3);
    }

    #[test]
    fn save_music_url_enforces_production_row_limit() {
        let db = SqliteDb::open_in_memory();
        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            for id in 0..MAX_MUSIC_URL_CACHE_ROWS {
                tx.execute(
                    "INSERT INTO music_url (id, url) VALUES (?1, 'cached-url')",
                    params![id.to_string()],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        db.save_music_url("0", "refreshed-url").unwrap();
        assert_eq!(db.get_music_url_count().unwrap(), MAX_MUSIC_URL_CACHE_ROWS);
        db.save_music_url("new", "new-url").unwrap();
        assert_eq!(db.get_music_url_count().unwrap(), MAX_MUSIC_URL_CACHE_ROWS);
        assert_eq!(db.get_music_url("1").unwrap(), "");
        assert_eq!(db.get_music_url("0").unwrap(), "refreshed-url");
        assert_eq!(db.get_music_url("new").unwrap(), "new-url");
    }

    #[test]
    fn audio_analysis_cache_roundtrips_prunes_and_respects_version() {
        let db = SqliteDb::open_in_memory();
        // Reopening an existing schema must leave both its table and index intact.
        {
            let conn = db.conn.lock().unwrap();
            init_schema(&conn).unwrap();
            let index_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index'
                     AND name = 'index_audio_analysis_updated_at'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(index_count, 1);
        }
        let payload = r#"{"integratedLufs":-14.5}"#;
        db.save_audio_analysis("track", "intro", 2, payload).unwrap();
        assert_eq!(
            db.get_audio_analysis("track", "intro", 2).unwrap(),
            Some(payload.to_string())
        );
        assert_eq!(db.get_audio_analysis("track", "intro", 1).unwrap(), None);
        assert_eq!(db.get_audio_analysis("track", "outro", 2).unwrap(), None);
        assert_eq!(db.get_audio_analysis("missing", "intro", 2).unwrap(), None);
        db.save_audio_analysis("track", "outro", 2, "outro").unwrap();
        db.save_audio_analysis("track", "intro", 3, "refreshed")
            .unwrap();
        assert_eq!(db.get_audio_analysis("track", "intro", 2).unwrap(), None);
        assert_eq!(
            db.get_audio_analysis("track", "intro", 3)
                .unwrap()
                .as_deref(),
            Some("refreshed")
        );
        assert_eq!(
            db.get_audio_analysis("track", "outro", 2)
                .unwrap()
                .as_deref(),
            Some("outro")
        );
        db.clear_audio_analysis_cache().unwrap();
        {
            let mut conn = db.conn.lock().unwrap();
            let tx = conn.transaction().unwrap();
            for id in 0..MAX_AUDIO_ANALYSIS_CACHE_ROWS {
                // Equal timestamps deliberately exercise the rowid tie-break.
                tx.execute(
                    "INSERT INTO audio_analysis_cache VALUES (?1, 'intro', 2, 'cached', 0)",
                    params![id.to_string()],
                )
                .unwrap();
            }
            tx.commit().unwrap();
        }
        db.save_audio_analysis("0", "intro", 2, "refreshed").unwrap();
        db.save_audio_analysis("new", "intro", 2, "new-payload")
            .unwrap();
        let count = || -> i64 {
            db.conn
                .lock()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM audio_analysis_cache", [], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        assert_eq!(count(), MAX_AUDIO_ANALYSIS_CACHE_ROWS);
        assert_eq!(db.get_audio_analysis("1", "intro", 2).unwrap(), None);
        assert_eq!(
            db.get_audio_analysis("0", "intro", 2).unwrap().as_deref(),
            Some("refreshed")
        );
        assert_eq!(
            db.get_audio_analysis("new", "intro", 2)
                .unwrap()
                .as_deref(),
            Some("new-payload")
        );
        db.clear_audio_analysis_cache().unwrap();
        assert_eq!(count(), 0);
        assert_eq!(db.get_audio_analysis("new", "intro", 2).unwrap(), None);
    }

    #[test]
    fn sqlite_crud_and_lyric_priority_work() {
        let dir = std::env::temp_dir().join(format!("lx_db_test_{}", std::process::id()));
        let db_path = dir.join("lx.data.db");
        let db = SqliteDb::open(&db_path).expect("open db");

        let t1 = json!({ "id": "m1", "name": "Song1", "singer": "A", "source": "wy", "interval": "03:00", "meta": { "songId": "1", "albumName": "" } });
        let t2 = json!({ "id": "m2", "name": "Song2", "singer": "B", "source": "tx", "interval": "04:00", "meta": { "songId": "2", "albumName": "" } });
        db.add_music_to_list("default", &[t1.clone()], "bottom")
            .unwrap();
        db.add_music_to_list("default", &[t2.clone()], "top")
            .unwrap();
        let list = db.get_music_list("default").unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], "m2");
        assert_eq!(list[1]["id"], "m1");

        db.save_lyric(
            "m1",
            "raw",
            Some("wy"),
            &LyricInfo {
                lyric: "[00:00.00]wy".to_string(),
                tlyric: Some("[00:00.00]tr".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        db.save_lyric(
            "m1",
            "raw",
            Some("apple"),
            &LyricInfo {
                lyric: "[00:00.00]apple".to_string(),
                ttml: Some("<tt/>".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        let p = db.get_player_lyric("m1").unwrap();
        assert!(!p.is_override);
        assert_eq!(p.provider.as_deref(), Some("apple"));
        assert_eq!(p.lyric, "[00:00.00]apple");

        db.save_lyric(
            "m1",
            "edited",
            Some("wy"),
            &LyricInfo {
                lyric: "[00:00.00]edited".to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        let p2 = db.get_player_lyric("m1").unwrap();
        assert!(p2.is_override);
        assert_eq!(p2.lyric, "[00:00.00]edited");
        assert_eq!(p2.rawlrc_info.provider.as_deref(), Some("apple"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shrink_memory_is_non_fatal() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_shrink_memory_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db_path = dir.join("lx.data.db");
        let db = SqliteDb::open(&db_path).expect("open db");
        let t1 = json!({ "id": "m1", "name": "Song1", "singer": "A", "source": "wy", "interval": "03:00", "meta": { "songId": "1" } });
        db.add_music_to_list("default", &[t1], "bottom").unwrap();

        db.shrink_memory();

        // Database must remain fully usable after shrinking.
        assert_eq!(db.get_music_list("default").unwrap().len(), 1);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrated_default_playlist_is_not_created_and_existing_one_is_cleaned_up() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_migrated_default_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db_path = dir.join("lx.data.db");

        {
            let db = SqliteDb::open(&db_path).expect("open db");
            let t1 = json!({ "id": "m1", "name": "Song1", "singer": "A", "source": "wy", "interval": "03:00", "meta": { "songId": "1", "albumName": "" } });
            db.add_music_to_list("default", &[t1], "bottom").unwrap();

            let report = db.migrate_legacy_library(true).unwrap();
            assert!(!report.default_list_migrated);
            let lists = db.get_all_user_lists().unwrap();
            assert!(
                !lists.iter().any(|l| l.id == "userlist_migrated_default"),
                "migrate must not create 原试听列表"
            );

            // Simulate an existing DB that already received the legacy migrated playlist.
            {
                let conn = db.conn.lock().unwrap();
                conn.execute(
                    "INSERT INTO my_list (id, name, position, kind) VALUES ('userlist_other', 'Other', 1, 'created')",
                    [],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO my_list (id, name, position, kind) VALUES ('userlist_migrated_default', '原试听列表', 0, 'created')",
                    [],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO my_list_music_info (id, listId, name, singer, source, interval, meta) \
                     VALUES ('m1', 'userlist_migrated_default', 'Song1', 'A', 'wy', '03:00', '{}')",
                    [],
                )
                .unwrap();
                conn.execute(
                    "INSERT INTO my_list_music_info_order (listId, musicInfoId, \"order\") \
                     VALUES ('userlist_migrated_default', 'm1', 0)",
                    [],
                )
                .unwrap();
                conn.execute(
                    "DELETE FROM db_info WHERE field_name = 'library_cleanup_migrated_default_v1'",
                    [],
                )
                .unwrap();
            }
        }

        {
            let db = SqliteDb::open(&db_path).expect("reopen db");
            let lists = db.get_all_user_lists().unwrap();
            assert!(
                !lists.iter().any(|l| l.id == "userlist_migrated_default"),
                "legacy migrated default playlist must be cleaned up"
            );
            assert!(
                lists.iter().any(|l| l.id == "userlist_other"),
                "other playlists must remain intact"
            );
            let conn = db.conn.lock().unwrap();
            let migrated_tracks: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM my_list_music_info WHERE listId = 'userlist_migrated_default'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(migrated_tracks, 0);
            let migrated_orders: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM my_list_music_info_order WHERE listId = 'userlist_migrated_default'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(migrated_orders, 0);
            let marker: String = conn
                .query_row(
                    "SELECT field_value FROM db_info WHERE field_name = 'library_cleanup_migrated_default_v1' LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(marker, "1");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lyric_offset_roundtrip_and_zero_deletes() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_lyric_offset_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db_path = dir.join("lx.data.db");
        let db = SqliteDb::open(&db_path).expect("open db");

        assert_eq!(db.get_lyric_offset("m1").unwrap(), 0);
        db.set_lyric_offset("m1", 1200).unwrap();
        assert_eq!(db.get_lyric_offset("m1").unwrap(), 1200);
        db.set_lyric_offset("m1", -2500).unwrap();
        assert_eq!(db.get_lyric_offset("m1").unwrap(), -2500);
        db.set_lyric_offset("m2", 300).unwrap();
        assert_eq!(db.get_lyric_offset("m2").unwrap(), 300);

        // Zero resets by deleting the row.
        db.set_lyric_offset("m1", 0).unwrap();
        assert_eq!(db.get_lyric_offset("m1").unwrap(), 0);
        {
            let conn = db.conn.lock().unwrap();
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM lyric_offset WHERE id = 'm1'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 0);
        }

        db.clear_lyric_offsets().unwrap();
        assert_eq!(db.get_lyric_offset("m2").unwrap(), 0);
        {
            let conn = db.conn.lock().unwrap();
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM lyric_offset", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 0);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_bytes_estimate_and_clear_preserves_edited_lyric() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_cache_clear_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let db_path = dir.join("lx.data.db");
        let db = SqliteDb::open(&db_path).expect("open db");

        let track = json!({
            "id": "m1",
            "name": "Song1",
            "singer": "A",
            "source": "wy",
            "interval": "03:00",
            "meta": { "songId": "1", "albumName": "" }
        });
        db.add_music_to_list("default", &[track], "bottom").unwrap();
        db.save_music_url("m1", "https://example.com/audio/m1.mp3")
            .unwrap();
        db.save_lyric(
            "m1",
            "raw",
            Some("wy"),
            &LyricInfo {
                lyric: "[00:00.00]raw lyric line".to_string(),
                tlyric: Some("[00:00.00]raw translation".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        db.save_lyric(
            "m1",
            "edited",
            Some("wy"),
            &LyricInfo {
                lyric: "[00:00.00]edited lyric line".to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        db.save_other_source(
            "src1",
            &[json!({
                "id": "o1",
                "source": "tx",
                "name": "Other Song",
                "singer": "Other Singer",
                "meta": { "songId": "9" }
            })],
        )
        .unwrap();
        db.upsert_artist_avatar_cache(&[ArtistAvatarCacheEntry {
            cache_key: "k1".to_string(),
            singer_id: Some("s1".to_string()),
            avatar_url: "https://example.com/avatar.png".to_string(),
            updated_at: now_ms(),
        }])
        .unwrap();
        db.set_lyric_offset("m1", 800).unwrap();

        let before = db.estimate_cache_bytes().unwrap();
        assert!(before > 0, "cache estimate should include stored data");

        db.clear_runtime_cache().unwrap();

        assert_eq!(db.get_music_url("m1").unwrap(), "");
        assert_eq!(db.get_music_url_count().unwrap(), 0);
        assert!(db.get_other_source("src1").unwrap().is_empty());
        assert!(db.get_all_artist_avatar_cache().unwrap().is_empty());
        assert_eq!(db.get_lyric_count_by_source("raw").unwrap(), 0);

        // Edited lyric, lyric offset and playlists must survive the cleanup.
        let player_lyric = db.get_player_lyric("m1").unwrap();
        assert!(player_lyric.is_override);
        assert_eq!(player_lyric.lyric, "[00:00.00]edited lyric line");
        assert!(player_lyric.rawlrc_info.lyric.is_empty());
        assert_eq!(db.get_lyric_offset("m1").unwrap(), 800);
        let list = db.get_music_list("default").unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["id"], "m1");

        let after = db.estimate_cache_bytes().unwrap();
        assert!(
            after < before,
            "cache estimate should shrink after cleanup (before={before}, after={after})"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_lx_db_detect_and_import_is_readonly_and_idempotent() {
        let dir = std::env::temp_dir().join(format!(
            "lx_db_legacy_import_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let legacy_path = dir.join("legacy_lx.data.db");

        // Build a legacy Electron-style DB with only the old 6 my_list columns.
        {
            let legacy = Connection::open(&legacy_path).unwrap();
            legacy
                .execute_batch(
                    "CREATE TABLE my_list (
                        id TEXT NOT NULL,
                        name TEXT NOT NULL,
                        source TEXT,
                        sourceListId TEXT,
                        position INTEGER NOT NULL,
                        locationUpdateTime INTEGER,
                        PRIMARY KEY(id)
                    );
                    CREATE TABLE my_list_music_info (
                        id TEXT NOT NULL,
                        listId TEXT NOT NULL,
                        name TEXT NOT NULL,
                        singer TEXT NOT NULL,
                        source TEXT NOT NULL,
                        interval TEXT,
                        meta TEXT NOT NULL,
                        UNIQUE(id, listId)
                    );
                    CREATE TABLE my_list_music_info_order (
                        listId TEXT NOT NULL,
                        musicInfoId TEXT NOT NULL,
                        \"order\" INTEGER NOT NULL
                    );
                    INSERT INTO my_list (id, name, source, sourceListId, position, locationUpdateTime) VALUES
                        ('default', '试听列表', NULL, NULL, 0, NULL),
                        ('love', '我的喜欢', NULL, NULL, 1, NULL),
                        ('temp', '临时列表', NULL, NULL, 2, NULL),
                        ('userlist_1', '自建歌单', NULL, NULL, 3, 1700000000000),
                        ('userlist_2', '收藏歌单', 'wy', '12345', 4, NULL);
                    INSERT INTO my_list_music_info (id, listId, name, singer, source, interval, meta) VALUES
                        ('l1', 'love', 'Love One', 'A', 'wy', '03:00', '{\"songId\":\"1\"}'),
                        ('l2', 'love', 'Love Two', 'B', 'tx', '04:00', '{\"songId\":\"2\"}'),
                        ('u1', 'userlist_1', 'User One', 'C', 'wy', '02:00', '{}'),
                        ('u2', 'userlist_1', 'User Two', 'D', 'kg', '02:30', '{}'),
                        ('u3', 'userlist_2', 'User Three', 'E', 'kw', '05:00', '{}'),
                        ('d1', 'default', 'Default One', 'F', 'wy', '01:00', '{}');
                    INSERT INTO my_list_music_info_order (listId, musicInfoId, \"order\") VALUES
                        ('love', 'l1', 1),
                        ('love', 'l2', 0),
                        ('userlist_1', 'u1', 0),
                        ('userlist_1', 'u2', 1),
                        ('userlist_2', 'u3', 0),
                        ('default', 'd1', 0);",
                )
                .unwrap();
        }
        let legacy_bytes_before = std::fs::read(&legacy_path).unwrap();

        // Missing legacy file: detect reports not found, import errors.
        let missing_path = dir.join("missing.data.db");
        let missing = SqliteDb::detect_legacy_lx_db(&missing_path).unwrap();
        assert!(!missing.found);
        assert!(missing.db_path.is_none());
        assert_eq!(missing.love_count, 0);
        assert_eq!(missing.user_list_count, 0);
        assert_eq!(missing.total_tracks, 0);

        let detect = SqliteDb::detect_legacy_lx_db(&legacy_path).unwrap();
        assert!(detect.found);
        let expected_path = legacy_path.to_string_lossy().into_owned();
        assert_eq!(detect.db_path.as_deref(), Some(expected_path.as_str()));
        assert_eq!(detect.love_count, 2);
        assert_eq!(detect.user_list_count, 2);
        assert_eq!(detect.total_tracks, 6);

        let target_path = dir.join("target").join("lx.data.db");
        let db = SqliteDb::open(&target_path).expect("open target db");
        assert_eq!(
            db.import_legacy_lx_db(&missing_path).unwrap_err(),
            "legacy database file not found"
        );

        let report = db.import_legacy_lx_db(&legacy_path).unwrap();
        assert_eq!(report.imported_love_tracks, 2);
        assert_eq!(report.imported_user_lists, 2);
        assert_eq!(report.imported_list_tracks, 3);
        assert_eq!(report.skipped_duplicates, 0);

        let love_ids: Vec<String> = db
            .get_music_list("love")
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(love_ids, vec!["l2", "l1"]);
        assert!(db.get_music_list("default").unwrap().is_empty());

        let lists = db.get_all_user_lists().unwrap();
        let list_ids: Vec<&str> = lists.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(list_ids, vec!["userlist_1", "userlist_2"]);
        let list1 = lists.iter().find(|l| l.id == "userlist_1").unwrap();
        assert_eq!(list1.kind.as_deref(), Some("created"));
        assert_eq!(list1.location_update_time, Some(1700000000000));
        let list2 = lists.iter().find(|l| l.id == "userlist_2").unwrap();
        assert_eq!(list2.kind.as_deref(), Some("collected"));
        assert_eq!(list2.source_list_id.as_deref(), Some("12345"));

        let user_list_1_ids: Vec<String> = db
            .get_music_list("userlist_1")
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(user_list_1_ids, vec!["u1", "u2"]);
        let user_list_2_ids: Vec<String> = db
            .get_music_list("userlist_2")
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(user_list_2_ids, vec!["u3"]);

        // The legacy file must remain byte-for-byte untouched (read-only access).
        assert_eq!(std::fs::read(&legacy_path).unwrap(), legacy_bytes_before);

        // Second import must be idempotent: everything is skipped as duplicate.
        let report2 = db.import_legacy_lx_db(&legacy_path).unwrap();
        assert_eq!(report2.imported_love_tracks, 0);
        assert_eq!(report2.imported_user_lists, 0);
        assert_eq!(report2.imported_list_tracks, 0);
        assert_eq!(report2.skipped_duplicates, 5);
        assert_eq!(db.get_music_list("love").unwrap().len(), 2);
        assert_eq!(db.get_music_list("userlist_1").unwrap().len(), 2);
        assert_eq!(db.get_music_list("userlist_2").unwrap().len(), 1);
        assert_eq!(db.get_all_user_lists().unwrap().len(), 2);
        assert_eq!(std::fs::read(&legacy_path).unwrap(), legacy_bytes_before);

        let _ = std::fs::remove_dir_all(&dir);
    }

    impl SqliteDb {
        fn open_in_memory() -> Self {
            let conn = Connection::open_in_memory().expect("open in-memory sqlite");
            init_schema(&conn).expect("init schema");
            Self {
                conn: Mutex::new(conn),
                db_path: None,
            }
        }
    }

    fn make_list(id: &str, name: &str, source_list_id: Option<&str>) -> UserListInfo {
        UserListInfo {
            id: id.to_string(),
            name: name.to_string(),
            source: Some("wy".to_string()),
            source_list_id: source_list_id.map(str::to_string),
            location_update_time: None,
            kind: None,
            cover_url: None,
            description: None,
            creator: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn dislike_rules_roundtrip_dedupes_and_appends() {
        let db = SqliteDb::open_in_memory();
        db.overwrite_dislike_music_infos(
            "Song A@Singer A\n@singer B\nsong a@singer a\n@SINGER B\nSong C",
        )
        .unwrap();
        let dto = db.get_dislike_music_infos().unwrap();
        assert_eq!(dto.names, vec!["song a@singer a"]);
        assert_eq!(dto.singer_names, vec!["singer b"]);
        assert_eq!(dto.music_names, vec!["song c"]);
        let mut rule_lines: Vec<&str> = dto.rules.lines().collect();
        rule_lines.sort_unstable();
        assert_eq!(
            rule_lines,
            vec!["@singer b", "song a@singer a", "song c"]
        );

        db.add_dislike_music_infos(&[
            DislikeMusicInfo {
                name: Some("Song D".to_string()),
                singer: Some("Singer D".to_string()),
            },
            DislikeMusicInfo {
                name: Some("Song A".to_string()),
                singer: Some("Singer A".to_string()),
            },
        ])
        .unwrap();
        let dto2 = db.get_dislike_music_infos().unwrap();
        assert_eq!(dto2.names.len(), 2);
        assert!(dto2.names.contains(&"song d@singer d".to_string()));
        assert!(dto2.names.contains(&"song a@singer a".to_string()));

        db.clear_dislike_music_infos().unwrap();
        let cleared = db.get_dislike_music_infos().unwrap();
        assert!(cleared.rules.is_empty());
        assert!(cleared.names.is_empty());
        assert!(cleared.music_names.is_empty());
        assert!(cleared.singer_names.is_empty());
    }

    #[test]
    fn user_list_crud_positions_and_cascade_cleanup() {
        let db = SqliteDb::open_in_memory();
        db.add_user_lists(
            0,
            &[
                make_list("userlist_a", "A", None),
                make_list("userlist_b", "B", Some("wy__album__1")),
            ],
        )
        .unwrap();
        let lists = db.get_all_user_lists().unwrap();
        let ids: Vec<&str> = lists.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, vec!["userlist_a", "userlist_b"]);
        assert_eq!(lists[0].kind.as_deref(), Some("created"));
        assert_eq!(lists[1].kind.as_deref(), Some("collected"));
        assert!(lists[0].created_at.is_some());

        db.add_user_lists(0, &[make_list("userlist_c", "C", None)])
            .unwrap();
        let ids: Vec<String> = db
            .get_all_user_lists()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, vec!["userlist_c", "userlist_a", "userlist_b"]);

        db.update_user_list_position(1, &["userlist_c".to_string()])
            .unwrap();
        let ids: Vec<String> = db
            .get_all_user_lists()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, vec!["userlist_a", "userlist_c", "userlist_b"]);

        db.update_user_list_position(99, &["userlist_a".to_string()])
            .unwrap();
        let ids: Vec<String> = db
            .get_all_user_lists()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, vec!["userlist_c", "userlist_b", "userlist_a"]);

        db.update_user_list_position(-5, &["userlist_a".to_string()])
            .unwrap();
        let ids: Vec<String> = db
            .get_all_user_lists()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids, vec!["userlist_a", "userlist_c", "userlist_b"]);

        let mut upd = make_list("userlist_a", "A Renamed", None);
        upd.cover_url = Some("https://img/a.jpg".to_string());
        upd.created_at = None;
        db.update_user_lists(&[upd]).unwrap();
        let lists = db.get_all_user_lists().unwrap();
        let a = lists.iter().find(|l| l.id == "userlist_a").unwrap();
        assert_eq!(a.name, "A Renamed");
        assert_eq!(a.cover_url.as_deref(), Some("https://img/a.jpg"));
        assert!(a.created_at.is_some(), "existing created_at must be preserved");

        // Re-adding an existing id replaces it without duplicating.
        db.add_user_lists(0, &[make_list("userlist_a", "A Again", None)])
            .unwrap();
        let ids: Vec<String> = db
            .get_all_user_lists()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(ids[0], "userlist_a");

        let track = json!({
            "id": "t1",
            "name": "Track",
            "singer": "S",
            "source": "wy",
            "interval": "03:00",
            "meta": { "x": 1 }
        });
        db.add_music_to_list("userlist_a", &[track], "bottom")
            .unwrap();
        assert!(db.check_music_exist_list("userlist_a", "t1").unwrap());
        assert_eq!(
            db.get_music_exist_list_ids("t1").unwrap(),
            vec!["userlist_a".to_string()]
        );

        db.remove_user_lists(&["userlist_a".to_string()]).unwrap();
        assert!(!db.check_music_exist_list("userlist_a", "t1").unwrap());
        assert!(db.get_music_list("userlist_a").unwrap().is_empty());
        assert!(db
            .get_all_user_lists()
            .unwrap()
            .iter()
            .all(|l| l.id != "userlist_a"));
        let conn = db.conn.lock().unwrap();
        let orphan: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM my_list_music_info_order WHERE listId = 'userlist_a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphan, 0);
    }

    #[test]
    fn music_list_ordering_mutations_and_malformed_meta() {
        let db = SqliteDb::open_in_memory();
        let track = |id: &str| {
            json!({
                "id": id,
                "name": format!("N{id}"),
                "singer": "S",
                "source": "wy",
                "interval": "03:00",
                "meta": { "id": id },
                "addedAt": 12345
            })
        };

        db.add_music_to_list("default", &[track("m1"), track("m2")], "bottom")
            .unwrap();
        db.add_music_to_list("default", &[track("m3"), track("m1")], "top")
            .unwrap();
        let list = db.get_music_list("default").unwrap();
        let ids: Vec<&str> = list.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["m3", "m1", "m2"]);
        assert_eq!(list[0]["addedAt"], 12345);
        assert_eq!(list[0]["meta"]["id"], "m3");

        db.update_music_in_lists(&[json!({
            "id": "default",
            "musicInfo": {
                "id": "m2",
                "name": "New",
                "singer": "S2",
                "source": "tx",
                "interval": "04:00",
                "meta": { "k": true }
            }
        })])
        .unwrap();
        let m2 = db
            .get_music_list("default")
            .unwrap()
            .into_iter()
            .find(|v| v["id"] == "m2")
            .unwrap();
        assert_eq!(m2["name"], "New");
        assert_eq!(m2["source"], "tx");
        assert_eq!(m2["meta"]["k"], true);

        db.update_music_position("default", 0, &["m2".to_string(), "m1".to_string()])
            .unwrap();
        let ids: Vec<String> = db
            .get_music_list("default")
            .unwrap()
            .into_iter()
            .map(|v| v["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, vec!["m2", "m1", "m3"]);

        db.move_music_across_lists("default", "other", &[track("m1")], "bottom")
            .unwrap();
        assert_eq!(db.get_music_list("default").unwrap().len(), 2);
        let other_ids: Vec<String> = db
            .get_music_list("other")
            .unwrap()
            .into_iter()
            .map(|v| v["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(other_ids, vec!["m1"]);

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE my_list_music_info SET meta = 'not-json' WHERE listId = 'other' AND id = 'm1'",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.get_music_list("other").unwrap()[0]["meta"], json!({}));

        let overwrite = json!({
            "defaultList": [track("d1")],
            "loveList": [track("l1")],
            "tempList": [track("tmp1")],
            "userList": [{
                "id": "userlist_x",
                "name": "X",
                "source": "wy",
                "list": [track("u1")]
            }]
        });
        db.overwrite_list_data(&overwrite).unwrap();
        assert_eq!(db.get_music_list("default").unwrap().len(), 1);
        assert_eq!(db.get_music_list("love").unwrap().len(), 1);
        assert_eq!(db.get_music_list("temp").unwrap().len(), 1);
        assert_eq!(db.get_music_list("userlist_x").unwrap().len(), 1);
        assert!(db
            .get_all_user_lists()
            .unwrap()
            .iter()
            .all(|l| l.id != "other"));

        // Overwrite without tempList keeps temp tracks and replaces everything else.
        db.overwrite_list_data(&json!({ "defaultList": [track("d2")] }))
            .unwrap();
        assert_eq!(db.get_music_list("default").unwrap()[0]["id"], "d2");
        assert_eq!(db.get_music_list("temp").unwrap()[0]["id"], "tmp1");
        assert!(db.get_music_list("love").unwrap().is_empty());
    }

    #[test]
    fn lyric_provider_priority_edited_override_and_clears() {
        let db = SqliteDb::open_in_memory();
        let info = |lyric: &str, tlyric: Option<&str>, ttml: Option<&str>| LyricInfo {
            lyric: lyric.to_string(),
            tlyric: tlyric.map(str::to_string),
            ttml: ttml.map(str::to_string),
            ..Default::default()
        };

        db.save_lyric("s1", "raw", None, &LyricInfo::default())
            .unwrap();
        let empty = db.get_lyric_by_source("s1", "raw").unwrap();
        assert!(empty.lyric.is_empty());
        assert!(empty.provider.is_none());

        db.save_lyric(
            "s1",
            "raw",
            Some("wy"),
            &info("wy lyric", Some("wy tr"), None),
        )
        .unwrap();
        db.save_lyric(
            "s1",
            "raw",
            Some("apple"),
            &info("apple lyric", None, Some("<tt/>")),
        )
        .unwrap();
        let raw = db.get_lyric_by_source("s1", "raw").unwrap();
        assert_eq!(raw.provider.as_deref(), Some("apple"));
        assert_eq!(raw.lyric, "apple lyric");
        assert_eq!(raw.ttml.as_deref(), Some("<tt/>"));
        assert_eq!(raw.tlyric, None);
        assert_eq!(db.get_lyric_count_by_source("raw").unwrap(), 1);

        db.save_lyric("s1", "edited", Some("wy"), &info("edited lyric", None, None))
            .unwrap();
        let p = db.get_player_lyric("s1").unwrap();
        assert!(p.is_override);
        assert_eq!(p.lyric, "edited lyric");
        assert_eq!(p.rawlrc_info.lyric, "apple lyric");
        assert_eq!(p.rawlrc_info.provider.as_deref(), Some("apple"));

        db.remove_lyric_edited("s1").unwrap();
        let p2 = db.get_player_lyric("s1").unwrap();
        assert!(!p2.is_override);
        assert_eq!(p2.lyric, "apple lyric");

        db.clear_lyric_by_source("raw").unwrap();
        assert_eq!(db.get_lyric_count_by_source("raw").unwrap(), 0);
        assert_eq!(db.get_player_lyric("s1").unwrap().lyric, "");
    }

    #[test]
    fn library_migration_converts_album_and_singer_lists_idempotently() {
        let db = SqliteDb::open_in_memory();
        db.add_user_lists(
            0,
            &[
                make_list("userlist_album", "Album List", Some("wy__album__123")),
                make_list("userlist_singer", "Singer List", Some("tx__singer__777")),
                make_list("userlist_created", "Created List", None),
            ],
        )
        .unwrap();
        let album_track = json!({
            "id": "a1",
            "name": "A1",
            "singer": "Album Singer",
            "source": "wy",
            "interval": "03:00",
            "meta": { "picUrl": "https://img/album.jpg" }
        });
        db.add_music_to_list("userlist_album", &[album_track], "bottom")
            .unwrap();
        let created_track = json!({
            "id": "c1",
            "name": "C1",
            "singer": "Created Singer",
            "source": "wy",
            "interval": "03:00",
            "meta": { "picUrl": "https://img/created.jpg" }
        });
        db.add_music_to_list("userlist_created", &[created_track], "bottom")
            .unwrap();

        let report = db.migrate_legacy_library(false).unwrap();
        assert!(report.migrated);
        assert_eq!(report.albums_migrated, 1);
        assert_eq!(report.artists_migrated, 1);
        assert!(!report.default_list_migrated);

        let albums = db.get_all_library_albums().unwrap();
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].id, "wy__album__123");
        assert_eq!(albums[0].source, "wy");
        assert_eq!(albums[0].album_id, "123");
        assert_eq!(albums[0].name, "Album List");
        assert_eq!(albums[0].artist, "Album Singer");
        assert_eq!(albums[0].pic_url.as_deref(), Some("https://img/album.jpg"));
        assert_eq!(albums[0].song_count, Some(1));

        let artists = db.get_all_library_artists().unwrap();
        assert_eq!(artists.len(), 1);
        // `resolve_source` prefers the row's own source column ("wy") over the listId prefix.
        assert_eq!(artists[0].id, "wy__singer__777");
        assert_eq!(artists[0].source, "wy");
        assert_eq!(artists[0].singer_id.as_deref(), Some("777"));
        assert_eq!(artists[0].name, "Singer List");

        let remaining = db.get_all_user_lists().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "userlist_created");
        assert_eq!(remaining[0].kind.as_deref(), Some("created"));
        assert_eq!(
            remaining[0].cover_url.as_deref(),
            Some("https://img/created.jpg")
        );
        assert!(db.get_music_list("userlist_album").unwrap().is_empty());

        let report2 = db.migrate_legacy_library(false).unwrap();
        assert!(!report2.migrated);
        assert_eq!(report2.albums_migrated, 0);

        let report3 = db.migrate_legacy_library(true).unwrap();
        assert!(report3.migrated);
        assert_eq!(db.get_all_library_albums().unwrap().len(), 1);
        assert_eq!(db.get_all_library_artists().unwrap().len(), 1);
    }

    #[test]
    fn legacy_schema_init_schema_adds_missing_columns_idempotently() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE my_list (
                id TEXT NOT NULL PRIMARY KEY,
                name TEXT NOT NULL,
                source TEXT,
                sourceListId TEXT,
                position INTEGER NOT NULL,
                locationUpdateTime INTEGER
            );
            CREATE TABLE my_list_music_info (
                id TEXT NOT NULL,
                listId TEXT NOT NULL,
                name TEXT NOT NULL,
                singer TEXT NOT NULL,
                source TEXT NOT NULL,
                interval TEXT,
                meta TEXT NOT NULL,
                UNIQUE(id, listId)
            );",
        )
        .unwrap();
        init_schema(&conn).unwrap();
        init_schema(&conn).unwrap();

        let cols = |table: &str| -> Vec<String> {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info(\"{table}\")"))
                .unwrap();
            let rows = stmt.query_map([], |r| r.get::<_, String>(1)).unwrap();
            rows.map(|r| r.unwrap()).collect()
        };
        let list_cols = cols("my_list");
        for expected in [
            "kind",
            "cover_url",
            "description",
            "creator",
            "created_at",
            "updated_at",
        ] {
            assert!(
                list_cols.iter().any(|c| c == expected),
                "missing my_list.{expected}"
            );
        }
        assert!(cols("my_list_music_info")
            .iter()
            .any(|c| c == "added_at"));

        let version: String = conn
            .query_row(
                "SELECT field_value FROM db_info WHERE field_name = 'version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, "3");

        conn.execute(
            "INSERT INTO my_list (id, name, position) VALUES ('userlist_old', 'Old', 0)",
            [],
        )
        .unwrap();
        let kind: String = conn
            .query_row(
                "SELECT kind FROM my_list WHERE id = 'userlist_old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kind, "created");
    }

    #[test]
    fn download_list_and_other_source_crud_roundtrips() {
        let db = SqliteDb::open_in_memory();
        let item = |id: &str, total: i64, downloaded: i64| {
            json!({
                "id": id,
                "isComplate": false,
                "status": "downloading",
                "statusText": "DL",
                "downloaded": downloaded,
                "total": total,
                "metadata": {
                    "url": "https://x/a.mp3",
                    "quality": "320k",
                    "ext": "mp3",
                    "fileName": "a.mp3",
                    "filePath": "C:\\Music\\a.mp3",
                    "musicInfo": { "id": id, "name": "Song" }
                }
            })
        };
        db.add_download_list(&[item("d1", 0, 0), item("d2", 200, 50)], "top")
            .unwrap();
        db.add_download_list(&[item("d3", 100, 100)], "bottom")
            .unwrap();
        // Duplicate id is ignored on add.
        db.add_download_list(&[item("d2", 999, 999)], "top")
            .unwrap();
        let list = db.get_download_list().unwrap();
        let ids: Vec<&str> = list.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["d1", "d2", "d3"]);
        assert_eq!(list[0]["progress"].as_f64(), Some(0.0));
        assert_eq!(list[1]["progress"].as_f64(), Some(25.0));
        assert_eq!(list[2]["progress"].as_f64(), Some(100.0));
        assert_eq!(list[1]["metadata"]["musicInfo"]["name"], "Song");
        assert_eq!(list[1]["isComplate"], false);

        db.update_download_list(&[json!({
            "id": "d2",
            "isComplate": true,
            "status": "completed",
            "statusText": "Done",
            "downloaded": 200,
            "total": 200,
            "metadata": {
                "url": "https://x/b.mp3",
                "quality": "flac",
                "ext": "flac",
                "fileName": "b.flac",
                "filePath": "C:\\Music\\b.flac",
                "musicInfo": { "id": "d2", "name": "Song2" }
            }
        })])
        .unwrap();
        let updated = db.get_download_list().unwrap();
        assert_eq!(updated[0]["id"], "d1");
        let d2 = updated.iter().find(|v| v["id"] == "d2").unwrap();
        assert_eq!(d2["isComplate"], true);
        assert_eq!(d2["status"], "completed");
        assert_eq!(d2["metadata"]["fileName"], "b.flac");

        db.remove_download_list(&["d1".to_string()]).unwrap();
        assert_eq!(db.get_download_list().unwrap().len(), 2);
        db.clear_download_list().unwrap();
        assert!(db.get_download_list().unwrap().is_empty());

        db.save_other_source(
            "src1",
            &[
                json!({"id":"o1","source":"tx","name":"N1","singer":"S1","meta":{"a":1}}),
                json!({"id":"o2","source":"kw","name":"N2","singer":"S2"}),
            ],
        )
        .unwrap();
        db.save_other_source(
            "src2",
            &[json!({"id":"o3","source":"wy","name":"N3","singer":"S3","meta":{}})],
        )
        .unwrap();
        assert_eq!(db.get_other_source_count().unwrap(), 2);
        let o = db.get_other_source("src1").unwrap();
        assert_eq!(o.len(), 2);
        assert_eq!(o[0]["id"], "o1");
        assert_eq!(o[0]["meta"]["a"], 1);
        assert_eq!(o[1]["meta"], json!({}));

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE music_info_other_source SET meta = 'bad-json' WHERE source_id = 'src1' AND id = 'o1'",
                [],
            )
            .unwrap();
        }
        assert_eq!(db.get_other_source("src1").unwrap()[0]["meta"], json!({}));

        db.save_other_source(
            "src1",
            &[json!({"id":"o9","source":"tx","name":"N9","singer":"S9","meta":{}})],
        )
        .unwrap();
        let o2 = db.get_other_source("src1").unwrap();
        assert_eq!(o2.len(), 1);
        assert_eq!(o2[0]["id"], "o9");
        assert_eq!(db.get_other_source("src2").unwrap().len(), 1);
        db.clear_other_source().unwrap();
        assert_eq!(db.get_other_source_count().unwrap(), 0);
    }

    #[test]
    fn music_url_cache_and_avatar_cache_roundtrip() {
        let db = SqliteDb::open_in_memory();
        db.save_music_url("m1", "https://a/1.mp3").unwrap();
        db.save_music_url("m1", "https://a/2.mp3").unwrap();
        db.save_music_url("m2", "https://a/3.mp3").unwrap();
        assert_eq!(db.get_music_url_count().unwrap(), 2);
        assert_eq!(db.get_music_url("m1").unwrap(), "https://a/2.mp3");
        assert_eq!(db.get_music_url("missing").unwrap(), "");
        assert!(db.estimate_cache_bytes().unwrap() > 0);
        db.clear_music_url().unwrap();
        assert_eq!(db.get_music_url_count().unwrap(), 0);

        db.upsert_artist_avatar_cache(&[
            ArtistAvatarCacheEntry {
                cache_key: "k1".to_string(),
                singer_id: Some("s1".to_string()),
                avatar_url: "https://img/1.jpg".to_string(),
                updated_at: 10,
            },
            ArtistAvatarCacheEntry {
                cache_key: "k2".to_string(),
                singer_id: None,
                avatar_url: "https://img/2.jpg".to_string(),
                updated_at: 20,
            },
        ])
        .unwrap();
        db.upsert_artist_avatar_cache(&[ArtistAvatarCacheEntry {
            cache_key: "k1".to_string(),
            singer_id: Some("s1".to_string()),
            avatar_url: "https://img/1b.jpg".to_string(),
            updated_at: 30,
        }])
        .unwrap();
        let entries = db.get_all_artist_avatar_cache().unwrap();
        assert_eq!(entries.len(), 2);
        let k1 = entries.iter().find(|e| e.cache_key == "k1").unwrap();
        assert_eq!(k1.avatar_url, "https://img/1b.jpg");
        assert_eq!(k1.updated_at, 30);
    }
}
