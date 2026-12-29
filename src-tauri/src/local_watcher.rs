use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::local_meta::{self, LocalAudioMeta};
use crate::storage::db::{LocalFileIndexEntry, LocalWatchDir, SqliteDb};

const MAX_FILES: usize = 20_000;
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSyncDiff {
    pub dir_path: String,
    pub list_id: String,
    #[serde(default)]
    pub revision: u64,
    pub added: Vec<LocalAudioMeta>,
    pub updated: Vec<LocalAudioMeta>,
    pub removed_paths: Vec<String>,
    pub total_indexed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWatchSnapshot {
    pub dir_path: String,
    pub list_id: String,
    pub revision: u64,
    pub tracks: Vec<LocalAudioMeta>,
}

#[derive(Default)]
struct WatcherState {
    native: Option<RecommendedWatcher>,
    dirs: HashMap<String, bool>,
    started: bool,
}

pub struct LocalLibraryWatcher {
    db: Arc<SqliteDb>,
    watcher: Mutex<WatcherState>,
    app: Mutex<Option<AppHandle>>,
    // Keep registration, scans, snapshots, and publication in commit order. In
    // particular, remove_dir must not race an in-flight scan or its emitted diff.
    operation_lock: Mutex<()>,
    revision: AtomicU64,
    #[cfg(test)]
    metadata_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    emitted_diffs: Mutex<Vec<LocalSyncDiff>>,
}

impl LocalLibraryWatcher {
    pub fn new(db: Arc<SqliteDb>) -> Self {
        Self {
            db,
            watcher: Mutex::new(WatcherState::default()),
            app: Mutex::new(None),
            operation_lock: Mutex::new(()),
            revision: AtomicU64::new(0),
            #[cfg(test)]
            metadata_reads: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            emitted_diffs: Mutex::new(Vec::new()),
        }
    }

    pub fn sync_dir(&self, dir_path: &str) -> Result<LocalSyncDiff, String> {
        let _operation = self.operation_lock.lock();
        let dir_path = self.resolve_dir_path(dir_path)?;
        self.sync_dir_locked(&dir_path, false)
    }

    // The caller holds operation_lock until this scan's diff has been published.
    fn sync_dir_locked(&self, dir_path: &str, seed_all: bool) -> Result<LocalSyncDiff, String> {
        let watch_dir = self
            .db
            .get_local_watch_dir(dir_path)?
            .ok_or_else(|| format!("Directory is not watched: {dir_path}"))?;
        let root = Path::new(&watch_dir.dir_path);
        let (paths, truncated) = collect_audio_files(root, watch_dir.recursive, MAX_FILES)?;
        let existing = self
            .db
            .get_local_index_entries_for_dir(&watch_dir.dir_path)?;
        let mut seen = HashSet::with_capacity(paths.len());
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let metadata = match fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => metadata,
                Ok(_) => continue,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("Cannot stat {}: {error}", path.display())),
            };
            let file_path = path.to_string_lossy().into_owned();
            seen.insert(file_path.clone());
            files.push((path, file_path, metadata));
        }

        let mut removed_paths = Vec::new();
        for file_path in existing.keys().filter(|path| !seen.contains(*path)) {
            // Reaching the cap is not evidence of deletion. Preserve indexed files
            // outside this partial walk unless they really disappeared or left scope.
            let path = Path::new(file_path);
            let in_scope =
                path.parent() == Some(root) || (watch_dir.recursive && path.starts_with(root));
            let removed = if !truncated || !in_scope {
                true
            } else {
                match fs::metadata(path) {
                    Ok(metadata) => !metadata.is_file(),
                    Err(error) if error.kind() == ErrorKind::NotFound => true,
                    Err(error) => {
                        return Err(format!("Cannot stat {}: {error}", path.display()));
                    }
                }
            };
            if removed {
                removed_paths.push(file_path.clone());
            }
        }
        removed_paths.sort();

        let mut added = Vec::new();
        let mut updated = Vec::new();
        let mut upserts = Vec::new();
        let retained_count = existing.len().saturating_sub(removed_paths.len());
        for (path, file_path, metadata) in files {
            let mtime_ms = unix_ms(metadata.modified().map_err(|error| {
                format!(
                    "Cannot read modification time of {}: {error}",
                    path.display()
                )
            })?);
            let file_size = metadata.len();
            let previous = existing.get(&file_path);
            if previous
                .is_some_and(|entry| entry.mtime_ms == mtime_ms && entry.file_size == file_size)
            {
                // Crucially, do not invoke lofty (or deserialize cached metadata)
                // for unchanged files, including during the startup scan.
                continue;
            }
            if previous.is_none() && retained_count + added.len() >= MAX_FILES {
                continue;
            }
            #[cfg(test)]
            self.metadata_reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut meta = local_meta::read_local_meta(&path)?;
            // Persist the fingerprint taken before parsing. A concurrent write then
            // remains detectable by the next notification/rescan.
            meta.mtime_ms = mtime_ms;
            meta.file_size = file_size;
            upserts.push(LocalFileIndexEntry {
                file_path,
                mtime_ms,
                file_size,
                meta_json: serde_json::to_string(&meta).map_err(|error| error.to_string())?,
            });
            if previous.is_some() {
                updated.push(meta);
            } else {
                added.push(meta);
            }
        }
        let total_indexed = self.db.apply_local_index_diff(
            &watch_dir.dir_path,
            &upserts,
            &removed_paths,
            now_unix_ms(),
        )?;
        if seed_all {
            // Retargeting must populate the new playlist even when every file's
            // fingerprint is unchanged. Reuse the complete committed index/cache.
            added = self.indexed_tracks(&watch_dir.dir_path)?;
            updated.clear();
        }
        let diff = LocalSyncDiff {
            dir_path: watch_dir.dir_path,
            list_id: watch_dir.list_id,
            revision: self.revision.fetch_add(1, Ordering::Relaxed) + 1,
            added,
            updated,
            removed_paths,
            total_indexed,
        };
        self.emit_diff(&diff);
        Ok(diff)
    }

    fn indexed_tracks(&self, dir_path: &str) -> Result<Vec<LocalAudioMeta>, String> {
        let entries = self.db.get_local_index_entries_for_dir(dir_path)?;
        let mut tracks = entries
            .into_values()
            .map(|entry| serde_json::from_str::<LocalAudioMeta>(&entry.meta_json))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Cannot read indexed metadata for {dir_path}: {error}"))?;
        tracks.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(tracks)
    }

    pub fn reconcile_all(&self) -> Result<Vec<LocalWatchSnapshot>, String> {
        let _operation = self.operation_lock.lock();
        let mut snapshots = Vec::new();
        for dir in self.db.list_local_watch_dirs()? {
            // Always check fingerprints: changes while headless may have already
            // been indexed/emitted, or may not have produced a native notification.
            let diff = self.sync_dir_locked(&dir.dir_path, false)?;
            snapshots.push(LocalWatchSnapshot {
                tracks: self.indexed_tracks(&dir.dir_path)?,
                dir_path: diff.dir_path,
                list_id: diff.list_id,
                revision: diff.revision,
            });
        }
        Ok(snapshots)
    }

    pub fn start(self: &Arc<Self>, app: AppHandle) {
        let operation = self.operation_lock.lock();
        let mut state = self.watcher.lock();
        if state.started {
            return;
        }
        state.started = true;
        *self.app.lock() = Some(app);
        let dirs = match self.db.list_local_watch_dirs() {
            Ok(dirs) => dirs,
            Err(error) => {
                eprintln!("[lx-local-watcher] Cannot load watched directories: {error}");
                Vec::new()
            }
        };
        state.dirs = dirs
            .iter()
            .map(|dir| (dir.dir_path.clone(), dir.recursive))
            .collect();
        let (tx, rx) = mpsc::unbounded_channel();
        // The native callback only enqueues. In particular, it never waits for a
        // mutex held while watch()/unwatch() waits for the native watcher thread.
        match notify::recommended_watcher(move |event| {
            let _ = tx.send(event);
        }) {
            Ok(mut native) => {
                for dir in &dirs {
                    if let Err(error) =
                        native.watch(Path::new(&dir.dir_path), recursive_mode(dir.recursive))
                    {
                        eprintln!("[lx-local-watcher] Cannot watch {}: {error}", dir.dir_path);
                    }
                }
                state.native = Some(native);
            }
            Err(error) => eprintln!("[lx-local-watcher] Cannot initialize notify: {error}"),
        }
        drop(state);
        drop(operation);

        tauri::async_runtime::spawn(debounce_events(Arc::downgrade(self), rx));
        let watcher = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            for dir in dirs {
                let Some(watcher) = watcher.upgrade() else {
                    break;
                };
                if let Err(error) = watcher.rescan_dir(dir.dir_path).await {
                    eprintln!("[lx-local-watcher] Initial sync failed: {error}");
                }
            }
        });
    }

    pub async fn add_dir(
        self: &Arc<Self>,
        dir_path: String,
        list_id: String,
        recursive: bool,
    ) -> Result<LocalSyncDiff, String> {
        let watcher = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let _operation = watcher.operation_lock.lock();
            let (dir_path, retargeted) =
                watcher.register_dir_locked(&dir_path, &list_id, recursive)?;
            watcher.sync_dir_locked(&dir_path, retargeted)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    fn register_dir_locked(
        &self,
        dir_path: &str,
        list_id: &str,
        recursive: bool,
    ) -> Result<(String, bool), String> {
        let path = fs::canonicalize(dir_path)
            .map_err(|error| format!("Cannot open directory {dir_path}: {error}"))?;
        if !path.is_dir() {
            return Err(format!("Path is not a directory: {dir_path}"));
        }
        let key = path_key(&path);
        let mut previous = None;
        for dir in self.db.list_local_watch_dirs()? {
            let existing_key = path_key(Path::new(&dir.dir_path));
            if key == existing_key {
                previous = Some(dir);
            } else if key.starts_with(&existing_key) || existing_key.starts_with(&key) {
                return Err("监控目录与已有目录存在包含重叠，请先移除原目录".to_string());
            }
        }
        // Reuse the saved spelling for exact normalized matches so SQLite's
        // case-sensitive dir_path key and its existing index rows stay together.
        let dir_path = previous.as_ref().map_or_else(
            || clean_path(&path).to_string_lossy().into_owned(),
            |dir| dir.dir_path.clone(),
        );
        let retargeted = previous.as_ref().is_some_and(|dir| dir.list_id != list_id);
        let mut state = self.watcher.lock();
        if state.started && state.native.is_none() {
            return Err("The filesystem watcher could not be initialized".to_string());
        }
        self.db.upsert_local_watch_dir(
            &dir_path,
            list_id,
            recursive,
            previous
                .as_ref()
                .map_or_else(now_unix_ms, |dir| dir.added_at),
        )?;
        let previous_mode = state.dirs.get(&dir_path).copied();
        if let Some(native) = state.native.as_mut() {
            let result = (|| {
                if previous_mode.is_some() {
                    unwatch_if_present(native, Path::new(&dir_path))?;
                }
                native
                    .watch(Path::new(&dir_path), recursive_mode(recursive))
                    .map_err(|error| error.to_string())
            })();
            if let Err(error) = result {
                if let Some(dir) = previous.as_ref() {
                    if let Err(restore_error) =
                        native.watch(Path::new(&dir_path), recursive_mode(dir.recursive))
                    {
                        eprintln!(
                            "[lx-local-watcher] Cannot restore native watch: {restore_error}"
                        );
                    }
                }
                let rollback = match previous {
                    Some(dir) => self.db.upsert_local_watch_dir(
                        &dir.dir_path,
                        &dir.list_id,
                        dir.recursive,
                        dir.added_at,
                    ),
                    None => self.db.remove_local_watch_dir(&dir_path).map(|_| ()),
                };
                rollback.map_err(|rollback_error| {
                    format!("Cannot watch {dir_path}: {error}; rollback failed: {rollback_error}")
                })?;
                return Err(format!("Cannot watch {dir_path}: {error}"));
            }
        }
        state.dirs.insert(dir_path.clone(), recursive);
        Ok((dir_path, retargeted))
    }

    pub async fn remove_dir(self: &Arc<Self>, dir_path: String) -> Result<Vec<String>, String> {
        let watcher = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let _operation = watcher.operation_lock.lock();
            let dir_path = watcher.resolve_dir_path(&dir_path)?;
            let mut state = watcher.watcher.lock();
            if let Some(native) = state.native.as_mut() {
                unwatch_if_present(native, Path::new(&dir_path))?;
            }
            let removed = match watcher.db.remove_local_watch_dir(&dir_path) {
                Ok(removed) => removed,
                Err(error) => {
                    if let Some(recursive) = state.dirs.get(&dir_path).copied() {
                        if let Some(native) = state.native.as_mut() {
                            if let Err(restore_error) =
                                native.watch(Path::new(&dir_path), recursive_mode(recursive))
                            {
                                eprintln!("[lx-local-watcher] Cannot restore native watch: {restore_error}");
                            }
                        }
                    }
                    return Err(error);
                }
            };
            state.dirs.remove(&dir_path);
            Ok(removed)
        })
        .await
        .map_err(|error| error.to_string())?
    }

    pub async fn rescan_dir(self: &Arc<Self>, dir_path: String) -> Result<LocalSyncDiff, String> {
        let watcher = Arc::clone(self);
        tokio::task::spawn_blocking(move || watcher.sync_dir(&dir_path))
            .await
            .map_err(|error| error.to_string())?
    }

    fn resolve_dir_path(&self, dir_path: &str) -> Result<String, String> {
        // Saved paths (including case/separator aliases) remain removable even
        // after the directory is gone and canonicalize can no longer resolve it.
        if self.db.get_local_watch_dir(dir_path)?.is_some() {
            return Ok(dir_path.to_string());
        }
        let path = fs::canonicalize(dir_path)
            .map(|path| clean_path(&path))
            .unwrap_or_else(|_| PathBuf::from(dir_path));
        let key = path_key(&path);
        Ok(self
            .db
            .list_local_watch_dirs()?
            .into_iter()
            .find(|dir| path_key(Path::new(&dir.dir_path)) == key)
            .map_or_else(|| path.to_string_lossy().into_owned(), |dir| dir.dir_path))
    }

    fn emit_diff(&self, diff: &LocalSyncDiff) {
        if diff.added.is_empty() && diff.updated.is_empty() && diff.removed_paths.is_empty() {
            return;
        }
        // A test sink captures the same publication payload without a WebView.
        #[cfg(test)]
        self.emitted_diffs.lock().push(diff.clone());
        let app = self.app.lock().clone();
        if let Some(app) = app {
            if let Err(error) = app.emit("local_library_changed", diff) {
                eprintln!("[lx-local-watcher] Cannot emit library diff: {error}");
            }
        }
    }
}

async fn debounce_events(
    watcher: Weak<LocalLibraryWatcher>,
    mut rx: mpsc::UnboundedReceiver<notify::Result<Event>>,
) {
    let mut pending: HashMap<String, Instant> = HashMap::new();
    loop {
        let deadline = pending
            .values()
            .copied()
            .min()
            .unwrap_or_else(|| Instant::now() + DEBOUNCE_WINDOW);
        tokio::select! {
            event = rx.recv() => {
                let Some(event) = event else { break };
                let Some(watcher) = watcher.upgrade() else { break };
                let state = watcher.watcher.lock();
                let dirs = match event {
                    Ok(event) => affected_dirs(&state.dirs, &event),
                    Err(error) => {
                        eprintln!("[lx-local-watcher] notify error; scheduling resync: {error}");
                        state.dirs.keys().cloned().collect()
                    }
                };
                let deadline = Instant::now() + DEBOUNCE_WINDOW;
                for dir_path in dirs {
                    pending.insert(dir_path, deadline);
                }
            }
            _ = tokio::time::sleep_until(deadline), if !pending.is_empty() => {
                let now = Instant::now();
                let ready: Vec<_> = pending.iter()
                    .filter(|(_, deadline)| **deadline <= now)
                    .map(|(dir_path, _)| dir_path.clone())
                    .collect();
                for dir_path in ready {
                    pending.remove(&dir_path);
                    let Some(watcher) = watcher.upgrade() else { return };
                    if !watcher.watcher.lock().dirs.contains_key(&dir_path) {
                        continue;
                    }
                    // Keep receiving events while disk/lofty/SQLite work is in flight,
                    // so another root's quiet window is independent of this scan.
                    tauri::async_runtime::spawn(async move {
                        if let Err(error) = watcher.rescan_dir(dir_path).await {
                            eprintln!("[lx-local-watcher] Incremental sync failed: {error}");
                        }
                    });
                }
            }
        }
    }
}

fn affected_dirs(dirs: &HashMap<String, bool>, event: &Event) -> Vec<String> {
    if matches!(event.kind, EventKind::Access(_)) {
        // Reading metadata must not cause a self-sustaining rescan loop on Linux.
        return Vec::new();
    }
    let paths: Vec<_> = event.paths.iter().map(|path| path_key(path)).collect();
    let mut affected: Vec<_> = dirs
        .iter()
        .filter(|(dir_path, recursive)| {
            let root = path_key(Path::new(dir_path));
            event.need_rescan()
                || paths.is_empty()
                || paths.iter().any(|path| {
                    path == &root
                        || root.starts_with(path)
                        || path.parent() == Some(root.as_path())
                        || (**recursive && path.starts_with(&root))
                })
        })
        .map(|(dir_path, _)| dir_path.clone())
        .collect();
    affected.sort();
    affected
}

fn collect_audio_files(
    root: &Path,
    recursive: bool,
    max_files: usize,
) -> Result<(Vec<PathBuf>, bool), String> {
    let mut paths = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    let mut visited = HashSet::new();
    if let Ok(canonical) = fs::canonicalize(root) {
        visited.insert(canonical);
    }
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Cannot read directory {}: {error}", dir.display())),
        };
        // Stable traversal keeps the same selection when the safety cap is reached.
        let mut entries = entries
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("Cannot enumerate {}: {error}", dir.display()))?;
        entries.sort_by_key(|entry| entry.file_name());
        let mut subdirs = Vec::new();
        for entry in entries {
            let path = entry.path();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("Cannot stat {}: {error}", path.display())),
            };
            if file_type.is_dir() {
                if recursive {
                    let canonical = match fs::canonicalize(&path) {
                        Ok(canonical) => canonical,
                        Err(error) if error.kind() == ErrorKind::NotFound => continue,
                        Err(error) => {
                            return Err(format!("Cannot resolve {}: {error}", path.display()));
                        }
                    };
                    if visited.insert(canonical) {
                        subdirs.push(path);
                    }
                }
                continue;
            }
            let supported = path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(local_meta::is_supported_audio_ext);
            // Never descend through directory symlinks (loop/out-of-root safety).
            if !supported || !(file_type.is_file() || (file_type.is_symlink() && path.is_file())) {
                continue;
            }
            if paths.len() == max_files {
                paths.sort();
                return Ok((paths, true));
            }
            paths.push(path);
        }
        stack.extend(subdirs.into_iter().rev());
    }
    paths.sort();
    Ok((paths, false))
}

fn recursive_mode(recursive: bool) -> RecursiveMode {
    if recursive {
        RecursiveMode::Recursive
    } else {
        RecursiveMode::NonRecursive
    }
}

fn unwatch_if_present(native: &mut RecommendedWatcher, path: &Path) -> Result<(), String> {
    match native.unwatch(path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind,
                notify::ErrorKind::WatchNotFound | notify::ErrorKind::PathNotFound
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(format!("Cannot unwatch {}: {error}", path.display())),
    }
}

fn clean_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(local) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(local);
        }
    }
    path.to_path_buf()
}

fn path_key(path: &Path) -> PathBuf {
    // Components remove trailing separators/dot aliases without dropping a root.
    let path: PathBuf = clean_path(path).components().collect();
    #[cfg(windows)]
    {
        // notify paths may differ in drive-letter/name casing or verbatim prefix.
        PathBuf::from(path.to_string_lossy().to_lowercase())
    }
    #[cfg(not(windows))]
    path
}

fn unix_ms(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

fn now_unix_ms() -> i64 {
    unix_ms(SystemTime::now())
}

#[tauri::command]
pub async fn local_watch_list_dirs(
    watcher: State<'_, Arc<LocalLibraryWatcher>>,
) -> Result<Vec<LocalWatchDir>, String> {
    let watcher = Arc::clone(watcher.inner());
    tokio::task::spawn_blocking(move || watcher.db.list_local_watch_dirs())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn local_watch_reconcile_all(
    watcher: State<'_, Arc<LocalLibraryWatcher>>,
) -> Result<Vec<LocalWatchSnapshot>, String> {
    let watcher = Arc::clone(watcher.inner());
    tokio::task::spawn_blocking(move || watcher.reconcile_all())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn local_watch_add_dir(
    dir_path: String,
    list_id: String,
    recursive: Option<bool>,
    watcher: State<'_, Arc<LocalLibraryWatcher>>,
) -> Result<LocalSyncDiff, String> {
    watcher
        .add_dir(dir_path, list_id, recursive.unwrap_or(true))
        .await
}

#[tauri::command]
pub async fn local_watch_remove_dir(
    dir_path: String,
    watcher: State<'_, Arc<LocalLibraryWatcher>>,
) -> Result<Vec<String>, String> {
    watcher.remove_dir(dir_path).await
}

#[tauri::command]
pub async fn local_watch_rescan_dir(
    dir_path: String,
    watcher: State<'_, Arc<LocalLibraryWatcher>>,
) -> Result<LocalSyncDiff, String> {
    watcher.rescan_dir(dir_path).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "lx_local_watcher_{}_{}_{}",
                std::process::id(),
                nanos,
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn minimal_wav(path: &Path, frames: u32) {
        // Real, silent 16-bit mono PCM; no external audio fixture is needed.
        let data_len = frames * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        fs::write(path, bytes).unwrap();
    }

    fn fixture(temp: &TempDir, recursive: bool) -> (Arc<LocalLibraryWatcher>, String) {
        let db = Arc::new(SqliteDb::open(&temp.0.join("index.sqlite")).unwrap());
        let root = temp.0.join("music");
        fs::create_dir_all(&root).unwrap();
        let watcher = Arc::new(LocalLibraryWatcher::new(db));
        let root = {
            let _operation = watcher.operation_lock.lock();
            watcher
                .register_dir_locked(root.to_str().unwrap(), "local-list", recursive)
                .unwrap()
                .0
        };
        (watcher, root)
    }

    #[test]
    fn incremental_sync_adds_skips_updates_and_removes_real_wav() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let path = Path::new(&root).join("track.WAV");
        minimal_wav(&path, 8000);
        let path_str = path.to_string_lossy().into_owned();
        let first = watcher.sync_dir(&root).unwrap();
        assert_eq!(first.dir_path, root);
        assert_eq!(first.list_id, "local-list");
        assert_eq!(first.added.len(), 1);
        assert_eq!(first.added[0].path, path_str);
        assert_eq!(first.added[0].duration_ms, 1000);
        assert!(first.updated.is_empty());
        assert!(first.removed_paths.is_empty());
        assert_eq!(first.total_indexed, 1);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 1);
        let indexed = watcher.db.get_local_index_entries_for_dir(&root).unwrap();
        let cached: LocalAudioMeta = serde_json::from_str(&indexed[&path_str].meta_json).unwrap();
        assert_eq!(cached.path, path_str);
        assert_eq!(cached.mtime_ms, indexed[&path_str].mtime_ms);
        assert_eq!(cached.file_size, indexed[&path_str].file_size);

        let unchanged = watcher.sync_dir(&root).unwrap();
        assert!(unchanged.added.is_empty());
        assert!(unchanged.updated.is_empty());
        assert!(unchanged.removed_paths.is_empty());
        assert_eq!(unchanged.total_indexed, 1);
        assert_eq!(
            watcher.metadata_reads.load(Ordering::Relaxed),
            1,
            "unchanged files must bypass lofty"
        );
        assert_eq!(
            watcher.db.get_local_index_entries_for_dir(&root).unwrap(),
            indexed
        );

        // Size changes guarantee detection even on coarse-resolution filesystems.
        minimal_wav(&path, 16000);
        let modified = watcher.sync_dir(&root).unwrap();
        assert!(modified.added.is_empty());
        assert_eq!(modified.updated.len(), 1);
        assert_eq!(modified.updated[0].duration_ms, 2000);
        assert!(modified.removed_paths.is_empty());
        assert_eq!(modified.total_indexed, 1);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 2);

        fs::remove_file(&path).unwrap();
        let deleted = watcher.sync_dir(&root).unwrap();
        assert!(deleted.added.is_empty());
        assert!(deleted.updated.is_empty());
        assert_eq!(deleted.removed_paths, vec![path_str]);
        assert_eq!(deleted.total_indexed, 0);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 2);
        assert!(watcher
            .db
            .get_local_index_entries_for_dir(&root)
            .unwrap()
            .is_empty());
        assert_eq!(
            watcher.db.list_local_watch_dirs().unwrap()[0].track_count,
            0
        );
    }

    #[test]
    fn mtime_and_size_are_both_required_to_skip_parsing() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let path = Path::new(&root).join("track.wav");
        minimal_wav(&path, 8000);
        watcher.sync_dir(&root).unwrap();
        let path_str = path.to_string_lossy().into_owned();
        let original =
            watcher.db.get_local_index_entries_for_dir(&root).unwrap()[&path_str].clone();
        for changed in [
            LocalFileIndexEntry {
                mtime_ms: original.mtime_ms - 1,
                ..original.clone()
            },
            LocalFileIndexEntry {
                file_size: original.file_size - 1,
                ..original.clone()
            },
        ] {
            watcher
                .db
                .apply_local_index_diff(&root, &[changed], &[], now_unix_ms())
                .unwrap();
            let diff = watcher.sync_dir(&root).unwrap();
            assert!(diff.added.is_empty());
            assert_eq!(diff.updated.len(), 1);
            assert_eq!(diff.total_indexed, 1);
        }
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 3);
    }

    #[tokio::test]
    async fn add_rescan_remove_normalize_paths_and_handle_a_deleted_root() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, false);
        let nested = Path::new(&root).join("album");
        fs::create_dir_all(&nested).unwrap();
        minimal_wav(&Path::new(&root).join("top.wav"), 8000);
        minimal_wav(&nested.join("deep.wav"), 8000);
        fs::write(Path::new(&root).join("ignored.txt"), b"not audio").unwrap();
        assert_eq!(
            watcher.rescan_dir(root.clone()).await.unwrap().added.len(),
            1
        );
        let alias = Path::new(&root).join(".").to_string_lossy().into_owned();
        let diff = watcher
            .add_dir(alias, "local-list".into(), true)
            .await
            .unwrap();
        assert_eq!(diff.dir_path, root);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.total_indexed, 2);
        assert_eq!(watcher.db.list_local_watch_dirs().unwrap().len(), 1);

        let flat = watcher
            .add_dir(root.clone(), "local-list".into(), false)
            .await
            .unwrap();
        assert_eq!(
            flat.removed_paths,
            vec![nested.join("deep.wav").to_string_lossy()]
        );
        assert_eq!(flat.total_indexed, 1);
        fs::remove_dir_all(&root).unwrap();
        let removed = watcher.remove_dir(root.clone()).await.unwrap();
        assert_eq!(
            removed,
            vec![Path::new(&root).join("top.wav").to_string_lossy()]
        );
        assert!(watcher.db.list_local_watch_dirs().unwrap().is_empty());
        assert!(watcher
            .db
            .get_local_index_entries_for_dir(&root)
            .unwrap()
            .is_empty());
        assert!(watcher.remove_dir(root.clone()).await.unwrap().is_empty());
        assert!(watcher.rescan_dir(root).await.is_err());
    }

    fn track_paths(tracks: &[LocalAudioMeta]) -> Vec<String> {
        let mut paths: Vec<_> = tracks.iter().map(|meta| meta.path.clone()).collect();
        paths.sort();
        paths
    }

    #[tokio::test]
    async fn add_rejects_parent_and_child_roots_but_allows_exact_aliases_and_siblings() {
        for recursive in [false, true] {
            let temp = TempDir::new();
            let (watcher, root) = fixture(&temp, recursive);
            let child = Path::new(&root).join("album");
            let sibling = temp.0.join("music-other");
            fs::create_dir_all(&child).unwrap();
            fs::create_dir_all(&sibling).unwrap();
            let saved = watcher.db.list_local_watch_dirs().unwrap();
            for candidate in [&child, &temp.0] {
                assert_eq!(
                    watcher
                        .add_dir(
                            candidate.to_string_lossy().into_owned(),
                            "overlap".into(),
                            recursive,
                        )
                        .await
                        .unwrap_err(),
                    "监控目录与已有目录存在包含重叠，请先移除原目录"
                );
                assert_eq!(watcher.db.list_local_watch_dirs().unwrap(), saved);
            }

            let alias = format!("{root}{}", std::path::MAIN_SEPARATOR);
            #[cfg(windows)]
            let alias = alias.to_uppercase();
            let same = watcher
                .add_dir(alias, "local-list".into(), recursive)
                .await
                .unwrap();
            assert_eq!(same.dir_path, root);
            assert_eq!(watcher.db.list_local_watch_dirs().unwrap(), saved);
            watcher
                .add_dir(
                    sibling.to_string_lossy().into_owned(),
                    "sibling".into(),
                    recursive,
                )
                .await
                .unwrap();
            assert_eq!(watcher.db.list_local_watch_dirs().unwrap().len(), 2);
        }
    }

    #[tokio::test]
    async fn retarget_seeds_every_track_into_added_and_publishes_the_seeded_diff() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let album = Path::new(&root).join("album");
        fs::create_dir_all(&album).unwrap();
        let unchanged = album.join("unchanged.wav");
        let changed = Path::new(&root).join("changed.wav");
        let removed = Path::new(&root).join("removed.wav");
        for path in [&unchanged, &changed, &removed] {
            minimal_wav(path, 8000);
        }
        let first = watcher.sync_dir(&root).unwrap();
        assert_eq!(first.added.len(), 3);
        minimal_wav(&changed, 16000);
        fs::remove_file(&removed).unwrap();
        let new = Path::new(&root).join("new.wav");
        minimal_wav(&new, 80);

        let diff = watcher
            .add_dir(
                format!("{root}{}", std::path::MAIN_SEPARATOR),
                "new-list".into(),
                true,
            )
            .await
            .unwrap();
        let mut expected: Vec<_> = [&unchanged, &changed, &new]
            .into_iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        expected.sort();
        assert_eq!(diff.dir_path, root);
        assert_eq!(diff.list_id, "new-list");
        assert!(diff.revision > first.revision);
        assert_eq!(track_paths(&diff.added), expected);
        assert!(diff.updated.is_empty());
        assert_eq!(diff.removed_paths, vec![removed.to_string_lossy()]);
        assert_eq!(diff.total_indexed, 3);
        assert_eq!(
            diff.added
                .iter()
                .find(|meta| Path::new(&meta.path) == changed)
                .unwrap()
                .duration_ms,
            2000
        );
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 5);
        assert_eq!(
            serde_json::to_value(watcher.emitted_diffs.lock().last().unwrap()).unwrap(),
            serde_json::to_value(&diff).unwrap()
        );

        let repeated = watcher
            .add_dir(root.clone(), "new-list".into(), true)
            .await
            .unwrap();
        assert!(repeated.added.is_empty());
        assert_eq!(watcher.emitted_diffs.lock().len(), 2);
        let retargeted = watcher
            .add_dir(root, "third-list".into(), true)
            .await
            .unwrap();
        assert_eq!(track_paths(&retargeted.added), expected);
        assert!(retargeted.updated.is_empty());
        assert!(retargeted.removed_paths.is_empty());
        assert!(retargeted.revision > repeated.revision);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 5);
    }

    #[tokio::test]
    async fn reconcile_all_returns_full_headless_snapshots_with_monotonic_revisions() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let a = Path::new(&root).join("a.wav");
        let b = Path::new(&root).join("b.wav");
        minimal_wav(&a, 8000);
        minimal_wav(&b, 8000);
        let empty = temp.0.join("empty");
        fs::create_dir_all(&empty).unwrap();
        let empty_diff = watcher
            .add_dir(
                empty.to_string_lossy().into_owned(),
                "empty-list".into(),
                true,
            )
            .await
            .unwrap();
        assert!(watcher.app.lock().is_none());

        let first = watcher.reconcile_all().unwrap();
        assert_eq!(first.len(), 2);
        let initial = first.iter().find(|dir| dir.dir_path == root).unwrap();
        assert_eq!(initial.list_id, "local-list");
        assert_eq!(
            track_paths(&initial.tracks),
            vec![a.to_string_lossy(), b.to_string_lossy()]
        );
        assert!(first.iter().all(|dir| dir.revision > empty_diff.revision));
        assert!(first
            .iter()
            .find(|dir| dir.list_id == "empty-list")
            .unwrap()
            .tracks
            .is_empty());
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 2);

        // These events were already committed with no frontend listener. A new
        // reconciliation must return unchanged cached tracks, not just its diff.
        minimal_wav(&a, 16000);
        fs::remove_file(&b).unwrap();
        let c = Path::new(&root).join("c.wav");
        minimal_wav(&c, 80);
        let headless = watcher.rescan_dir(root.clone()).await.unwrap();
        assert!(headless.revision > first.iter().map(|dir| dir.revision).max().unwrap());
        assert_eq!(headless.added.len(), 1);
        assert_eq!(headless.updated.len(), 1);
        assert_eq!(headless.removed_paths.len(), 1);
        let second = watcher.reconcile_all().unwrap();
        let snapshot = second.iter().find(|dir| dir.dir_path == root).unwrap();
        assert!(snapshot.revision > headless.revision);
        assert_eq!(
            track_paths(&snapshot.tracks),
            vec![a.to_string_lossy(), c.to_string_lossy()]
        );
        assert_eq!(snapshot.tracks[0].duration_ms, 2000);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 4);
        assert_eq!(
            serde_json::to_value(&snapshot.tracks).unwrap(),
            serde_json::to_value(watcher.indexed_tracks(&root).unwrap()).unwrap()
        );
        let serialized = serde_json::to_value(snapshot).unwrap();
        assert_eq!(serialized["dirPath"], root);
        assert_eq!(serialized["listId"], "local-list");
        assert_eq!(serialized["revision"], snapshot.revision);
        assert_eq!(serialized["tracks"].as_array().unwrap().len(), 2);
        assert!(serialized.get("dir_path").is_none());

        // Missing notifications/root deletion are reconciled too, preserving an
        // empty snapshot so the frontend can remove every previously saved track.
        fs::remove_dir_all(&root).unwrap();
        let third = watcher.reconcile_all().unwrap();
        let missing = third.iter().find(|dir| dir.dir_path == root).unwrap();
        assert!(missing.tracks.is_empty());
        assert!(missing.revision > second.iter().map(|dir| dir.revision).max().unwrap());
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn reconcile_all_recovers_persisted_tracks_without_reparsing_unchanged_files() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        minimal_wav(&Path::new(&root).join("saved.wav"), 8000);
        let added = watcher.sync_dir(&root).unwrap().added;
        drop(watcher);

        let db = Arc::new(SqliteDb::open(&temp.0.join("index.sqlite")).unwrap());
        let restarted = LocalLibraryWatcher::new(db);
        let snapshots = restarted.reconcile_all().unwrap();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].dir_path, root);
        assert_eq!(snapshots[0].list_id, "local-list");
        assert!(snapshots[0].revision > 0);
        assert_eq!(
            serde_json::to_value(&snapshots[0].tracks).unwrap(),
            serde_json::to_value(added).unwrap()
        );
        assert_eq!(restarted.metadata_reads.load(Ordering::Relaxed), 0);
        assert!(restarted.emitted_diffs.lock().is_empty());
        assert!(restarted.reconcile_all().unwrap()[0].revision > snapshots[0].revision);
        let empty = LocalLibraryWatcher::new(Arc::new(
            SqliteDb::open(&temp.0.join("empty.sqlite")).unwrap(),
        ));
        assert!(empty.reconcile_all().unwrap().is_empty());
    }

    #[test]
    fn rescan_holds_operation_lock_through_publication_before_a_later_removal() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let path = Path::new(&root).join("track.wav");
        minimal_wav(&path, 8000);
        // Stall publication after the test sink observes the first diff. A later
        // scan must not commit while that earlier publication is still in flight.
        let publication = watcher.app.lock();
        let first_watcher = Arc::clone(&watcher);
        let first_root = root.clone();
        let first = std::thread::spawn(move || first_watcher.sync_dir(&first_root));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while watcher.emitted_diffs.lock().is_empty() {
            if std::time::Instant::now() >= deadline {
                drop(publication);
                let result = first.join().unwrap();
                panic!("Timed out waiting for diff publication: {result:?}");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let holds_operation = watcher.operation_lock.try_lock().is_none();
        fs::remove_file(&path).unwrap();
        let second_watcher = Arc::clone(&watcher);
        let second = std::thread::spawn(move || second_watcher.sync_dir(&root));
        drop(publication);
        let added = first.join().unwrap().unwrap();
        let removed = second.join().unwrap().unwrap();
        assert!(
            holds_operation,
            "publication must retain the scan/commit lock"
        );
        assert_eq!(added.added.len(), 1);
        assert_eq!(removed.removed_paths, vec![path.to_string_lossy()]);
        assert!(removed.revision > added.revision);
        let published = watcher.emitted_diffs.lock();
        assert_eq!(published.len(), 2);
        assert_eq!(published[0].revision, added.revision);
        assert_eq!(published[1].revision, removed.revision);
    }

    #[tokio::test]
    async fn concurrent_retargets_publish_diffs_in_revision_order() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        let path = Path::new(&root).join("track.wav");
        minimal_wav(&path, 8000);
        watcher.sync_dir(&root).unwrap();
        let mut tasks = Vec::new();
        for id in 0..8 {
            let watcher = Arc::clone(&watcher);
            let root = root.clone();
            tasks.push(tokio::spawn(async move {
                watcher.add_dir(root, format!("list-{id}"), true).await
            }));
        }
        for task in tasks {
            assert_eq!(task.await.unwrap().unwrap().added.len(), 1);
        }
        fs::remove_file(&path).unwrap();
        let removed = watcher.rescan_dir(root).await.unwrap();
        let published = watcher.emitted_diffs.lock();
        assert_eq!(published.len(), 10);
        assert!(published
            .windows(2)
            .all(|pair| pair[0].revision < pair[1].revision));
        assert_eq!(published.last().unwrap().revision, removed.revision);
        assert_eq!(published.last().unwrap().removed_paths.len(), 1);
        assert_eq!(watcher.metadata_reads.load(Ordering::Relaxed), 1);
    }

    #[cfg(windows)]
    #[test]
    fn windows_path_keys_ignore_case_verbatim_prefixes_and_trailing_separators() {
        assert_eq!(
            path_key(Path::new(r"\\?\F:\Music\\")),
            path_key(Path::new("f:/music/"))
        );
        assert_eq!(
            path_key(Path::new(r"\\?\UNC\Server\Share\Music\")),
            path_key(Path::new(r"\\server\share\music"))
        );
        assert_eq!(path_key(Path::new(r"F:\")), PathBuf::from(r"f:\"));
    }

    #[test]
    fn walk_is_capped_and_missing_root_removes_indexed_files() {
        let temp = TempDir::new();
        let (watcher, root) = fixture(&temp, true);
        for name in ["a.wav", "b.wav", "c.wav"] {
            minimal_wav(&Path::new(&root).join(name), 80);
        }
        let (paths, truncated) = collect_audio_files(Path::new(&root), true, 2).unwrap();
        assert!(truncated);
        assert_eq!(
            paths,
            vec![
                Path::new(&root).join("a.wav"),
                Path::new(&root).join("b.wav")
            ]
        );
        assert_eq!(watcher.sync_dir(&root).unwrap().total_indexed, 3);
        fs::remove_dir_all(&root).unwrap();
        let missing = watcher.sync_dir(&root).unwrap();
        assert_eq!(missing.removed_paths.len(), 3);
        assert_eq!(missing.total_indexed, 0);
    }

    #[test]
    fn events_match_root_boundaries_recursion_renames_and_rescan_flags() {
        use notify::event::{AccessKind, Flag, ModifyKind, RenameMode};
        let parent = std::env::temp_dir().join("lx_event_mapping");
        let root = parent.join("music");
        let other = parent.join("music-other");
        let root_str = root.to_string_lossy().into_owned();
        let other_str = other.to_string_lossy().into_owned();
        let mut dirs = HashMap::from([(root_str.clone(), false), (other_str.clone(), true)]);
        let nested = Event::new(EventKind::Any).add_path(root.join("album").join("track.wav"));
        assert!(affected_dirs(&dirs, &nested).is_empty());
        dirs.insert(root_str.clone(), true);
        assert_eq!(affected_dirs(&dirs, &nested), vec![root_str.clone()]);
        let direct = Event::new(EventKind::Any).add_path(other.join("track.wav"));
        assert_eq!(affected_dirs(&dirs, &direct), vec![other_str.clone()]);
        let read = Event::new(EventKind::Access(AccessKind::Read)).add_path(root.join("track.wav"));
        assert!(affected_dirs(&dirs, &read).is_empty());
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(root.join("old.wav"))
            .add_path(other.join("new.wav"));
        let mut all_dirs = vec![root_str, other_str];
        all_dirs.sort();
        assert_eq!(affected_dirs(&dirs, &rename), all_dirs);
        let ancestor = Event::new(EventKind::Any).add_path(parent);
        assert_eq!(affected_dirs(&dirs, &ancestor), all_dirs);
        let overflow = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        assert_eq!(affected_dirs(&dirs, &overflow), all_dirs);
    }

    #[test]
    fn sync_diff_serialization_is_camel_case() {
        let diff = LocalSyncDiff {
            dir_path: "music".into(),
            list_id: "local".into(),
            revision: 42,
            added: Vec::new(),
            updated: Vec::new(),
            removed_paths: vec!["old.wav".into()],
            total_indexed: 0,
        };
        let json = serde_json::to_value(&diff).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "dirPath": "music", "listId": "local", "revision": 42,
                "added": [], "updated": [],
                "removedPaths": ["old.wav"], "totalIndexed": 0,
            })
        );
        assert_eq!(
            serde_json::from_value::<LocalSyncDiff>(json.clone())
                .unwrap()
                .removed_paths,
            diff.removed_paths
        );
        assert_eq!(
            serde_json::from_value::<LocalSyncDiff>(json.clone())
                .unwrap()
                .revision,
            42
        );
        let mut legacy = json;
        legacy.as_object_mut().unwrap().remove("revision");
        assert_eq!(
            serde_json::from_value::<LocalSyncDiff>(legacy)
                .unwrap()
                .revision,
            0
        );
    }
}
