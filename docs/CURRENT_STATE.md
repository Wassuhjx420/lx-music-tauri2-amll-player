# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-21
- **Branch**: `main` (merged from `feat/ui-yesplaymusic-v3` and pushed to `origin`)
- **Verification baseline**: `tsc` (0 errors), `check-vue-ts.cjs` (0 errors), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (34 passed, 0 failed), forbidden CSS scan (0 hits).

## Recently Completed Milestones
1. **YesPlayMusic v3.0 UI, Motion & Library Refactor**:
   - Unified 4-tab library (Songs / Albums / Playlists / Artists) + List / RecordShelf / CoverFlow views (persisting CoverFlow across tabs), global unified `TrackContextMenu`, `VolumeBtn`, split shuffle/repeat mode buttons, un-like regret window, Windows taskbar thumbnail toolbar buttons, upstream `wy` search fix (`#3108`), and DirectWrite text-shift/blur fixes.
2. **Rust Backend Phase 3 & Memory Optimization**:
   - Native streaming downloader (`download.rs`), `lofty` metadata/tagging (`local_meta.rs`), WASAPI exclusive output, system theme watcher, memory trimming, and `Cargo.toml` `crate-type = ["rlib"]` (cut `src-tauri/target` from 37.2 GB to ~4 GB). Desktop lyrics (`winLyric`) permanently dropped.
3. **AMLL `0.7.2` + `lyric@1.1.0` & Titanium Quicksand Background**:
   - Upgraded AMLL core/lyric, refactored `amllPerfPatch.ts`, added `'titanium'` (`TitaniumRenderer`) background mode, fixed `pixi-stub.js` (`utils`), and fixed PlayDetail tab-switch lyric focus/scroll/disappear bug.
4. **Cross-Machine PlayDetail Lag / Click / Seek / Desync Root-Cause Fixes**:
   - Prevented hidden duplicate `AppleMusicCover` mount, enabled `hls.js` worker + `preload="metadata"`, split `rawDelta`/`springDelta` + continuous clock anchoring + adaptive low-FPS blur rescue, prioritized `'seek'` emit before sync layout, stripped `blur(0.00px)` RenderPass & permanent `will-change`, rejected software WebGL, fixed Rust `apply_active_seek` silent desync + throttled `LowFreq` IPC + `seekSeq`/`1500ms` guard, raised WebView2 JS heap cap to `512MB`.

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_1.2.2_x64-setup.exe` (**12.09 MiB**, built 2026-12-19 15:06) — **up to date**, includes all milestones above.

## Open / Pending Items
1. **Awaiting friend's test feedback** on the latest `LX Music_1.2.2_x64-setup.exe` (whether cross-machine PlayDetail click/seek/sync issues are fully resolved; if any persist, investigate `player.audioVisualization`, G-Sync/MPO, or WASAPI shared/exclusive device differences).
