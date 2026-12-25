# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-25
- **Branch**: `main` (PR #1 merged + review follow-up hardening pushed)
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
5. **Download, Album Library, Volume, Lyric Pipeline & PlayDetail Idle-Freeze Fixes** (PR #1 + follow-ups):
   - Fixed Download page blank screen, album real track count enrichment (`albumCountEnrichment.ts`, viewport-prioritized + deep-sleep cleanup), isolated song vs. album library favorites, VolumeBtn mute hitbox, and FPS overlay visibility in PlayDetail.
   - Lyric pipeline: single-commit zero-overwrite delivery, Apple Music 1-RTT album track ID cache & connection warmup, AMLL circuit breaker (incl. HTTP 5xx/429), syllable-lyric grace budget, album-priority scoring & artwork matching, monotonic syllable clock, and AMLL `measureWords()` mixed-padding fix.
   - PlayDetail idle/occluded freeze root-cause fix: lock-free atomic live-stream gating (monotonic heartbeat clock) & event coalescing in Rust (`queue.rs`/`ipc_router.rs`), WebView2 occlusion anti-throttling flags, backend-minimized-only 15s deep-sleep guard, 0ms optimistic serialized play/pause with IPC latency compensation, AMLL `RebuildView` instant snap & substep spring catch-up, plus `runner-dev.js` wait-for-Webpack-200 startup.

## Latest Release Artifact
- Local `src-tauri/target/release/bundle/nsis/LX Music_1.2.2_x64-setup.exe` (**12.09 MiB**, built 2026-12-19 15:06) predates PR #1 — rebuild when distributing a new installer.

## Open / Pending Items
1. Real-machine verification of PR #1 (`VolumeBtn` onCover high-volume hover, PlayDetail occluded recovery, lyric 1-RTT switch) in `npm run dev`; rebuild NSIS installer when ready to distribute.
