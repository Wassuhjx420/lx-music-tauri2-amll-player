# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-29
- **Version / Branch**: `v2.2.0` on `main`
- **Verification baseline**: `tsc` (0 errors), `check-vue-ts.cjs` (0 errors across all 12 modified JS/TS `.vue`), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (146 passed, 0 failed), `node --test "tests/*.test.mjs"` (45 passed, 0 failed), forbidden CSS scan (0 hits), active Pug templates (0).

## Recently Completed Milestones
1. **v2.2.0 — Rust Audio Engine 2.0 (Gapless, ReplayGain, Local Watcher) & Full-Repo Stability Hardening**:
   - **Gapless Playback**: Sample-accurate successor pre-decoding (`audio_preload_next` / `audio_clear_next` / `audio_set_gapless`) with lock-free atomic frame-countdown handoff in `engine.rs`, emitting `audio_gapless_transition` to advance frontend metadata/lyrics/history seamlessly without interrupting playback (`usePlayProgress` seek-guarded, tray-destroy safe, invalidated on seek/queue mutations).
   - **ReplayGain & Transparent Soft Limiter**: `lofty` ReplayGain & Opus R128 tag parsing in `local_meta.rs`, `off/track/album` modes + `±6 dB` preamp + clipping prevention + `0.98` soft-knee limiter + smooth gain ramping in `dsp.rs` & `engine.rs`.
   - **Local Music Library Incremental Watcher**: Added `notify 8` + `local_watcher.rs` + SQLite `local_watch_dirs`/`local_file_index` tables; `(mtime_ms, file_size)` skip-unchanged incremental scans, 600ms debounce, overlap rejection, retarget seeding, ordered revisions, startup offline reconciliation (`local_watch_reconcile_all`), and management UI in `SettingPlay.vue`.
   - **Full-Repo Hardening & Test Expansion**: Fixed audio device hot-unplug auto-recovery, sample-rate switch resync seek, seek-prebuffer fatal/tail flush, WSOLA `[0.25, 4.0]` range, HTTP 32 MiB bounded chunk streaming, `music_url` index + 5000-row cap, `metadataResolver` single-flight + 3-min negative TTL + `AbortSignal`, hidden motion cover pausing, scrubber rAF/rect caching, lyric source/offset track-switch races, TTML keyed translation & romanization toggle, download `.part.owner` cross-quality guard & unrelated-task cancel bug, cover magic-byte sniffing, background queue stale-retry guard, and view/search stale-request races. Tests expanded to **146 Rust + 45 Node**.
2. **v2.1.0 — Tech Debt Cleanup, Pug-to-HTML, AMLL/Rust Hardening & Global Motion Unification**:
   - Deleted unreferenced Setting/Theme/Sync orphans, migrated all 10 remaining Pug SFCs to AST-verified HTML, hardened AMLL 120Hz rAF/visibility/cache lifecycles, and unified global 120Hz anti-jitter + YesPlayMusic press/crossfade motion.
3. **v2.0.1 — Lyric Ranking, Unified Metadata Main Line, QQ/WY Comment Fixes & Perceptual Volume**:
   - Strict `getLyricRank`, AMLL inline translation borrowing + instant toggle-off, `metadataResolver.ts` (`wy → tx → native`), QQ `zzcSign` & `GetNewCommentList`, NetEase tail pagination, quadratic perceptual volume (`v²`) with 3% scroll step.
4. **v2.0.0 — Global YesPlayMusic v3.0 Visual & Interaction Unification**:
   - Rebuilt views, full-height `v-scroll-edge-fade`, RGB Chroma `coverTone.ts`, PlayBar mini-lyric, `1440×900` startup window, native Rust downloader & WASAPI exclusive output. Desktop lyrics (`winLyric`) permanently dropped.

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_2.2.0_x64-setup.exe` (GitHub Release `v2.2.0`).

## Open / Pending Items
- None blocking; ready for ongoing feature & polish iterations.
