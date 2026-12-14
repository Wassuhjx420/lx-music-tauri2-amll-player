use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PROVIDER_PRIORITY: &[&str] = &[
    "local", "amll", "apple", "tx", "wy", "kg", "kw", "mg", "legacy",
];
const LYRIC_TYPES: &[&str] = &["lyric", "tlyric", "rlyric", "lxlyric", "ttml"];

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

pub struct SqliteDb {
    conn: Mutex<Connection>,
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
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn get_all_user_lists(&self) -> Result<Vec<UserListInfo>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, source, sourceListId, locationUpdateTime FROM my_list ORDER BY position ASC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                Ok(UserListInfo {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    source: row.get(2)?,
                    source_list_id: row.get(3)?,
                    location_update_time: row.get(4)?,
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

        let mut inserted_ids = Vec::with_capacity(list_infos.len());
        {
            let mut stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO my_list (id, name, source, sourceListId, position, locationUpdateTime) VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                )
                .map_err(|e| e.to_string())?;
            for info in list_infos {
                stmt.execute(params![
                    info.id,
                    info.name,
                    info.source,
                    info.source_list_id,
                    info.location_update_time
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
        {
            let mut stmt = tx
                .prepare(
                    "UPDATE my_list SET name = ?1, source = ?2, sourceListId = ?3, locationUpdateTime = ?4 WHERE id = ?5",
                )
                .map_err(|e| e.to_string())?;
            for info in list_infos {
                stmt.execute(params![
                    info.name,
                    info.source,
                    info.source_list_id,
                    info.location_update_time,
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
                "SELECT m.id, m.name, m.singer, m.source, m.interval, m.meta \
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
                let meta: Value = serde_json::from_str(&meta_str).unwrap_or_else(|_| json!({}));
                Ok(json!({
                    "id": id,
                    "name": name,
                    "singer": singer,
                    "source": source,
                    "interval": interval,
                    "meta": meta,
                }))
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
            let mut list_stmt = tx
                .prepare(
                    "INSERT OR REPLACE INTO my_list (id, name, source, sourceListId, position, locationUpdateTime) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| e.to_string())?;
            for (pos, ul) in user_lists.iter().enumerate() {
                let id = ul.get("id").and_then(|v| v.as_str()).unwrap_or_default();
                let name = ul.get("name").and_then(|v| v.as_str()).unwrap_or_default();
                let source = ul.get("source").and_then(|v| v.as_str());
                let source_list_id = ul.get("sourceListId").and_then(|v| v.as_str());
                let loc_time = ul.get("locationUpdateTime").and_then(|v| v.as_i64());
                list_stmt
                    .execute(params![id, name, source, source_list_id, pos as i64, loc_time])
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
        add_music_to_list_tx(&tx, list_id, music_infos, location_type)?;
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
        add_music_to_list_tx(&tx, to_id, music_infos, location_type)?;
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
        ",
    )
    .map_err(|e| format!("failed to init sqlite schema: {e}"))?;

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
            "INSERT OR IGNORE INTO my_list_music_info (id, listId, name, singer, source, interval, meta) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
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
        info_stmt
            .execute(params![music_id, list_id, name, singer, source, interval, meta])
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
) -> Result<(), String> {
    let existing = query_ordered_music_ids(tx, list_id)?;
    let existing_set: HashSet<String> = existing.iter().cloned().collect();

    let mut info_stmt = tx
        .prepare(
            "INSERT OR IGNORE INTO my_list_music_info (id, listId, name, singer, source, interval, meta) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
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
        info_stmt
            .execute(params![music_id, list_id, name, singer, source, interval, meta])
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
}
