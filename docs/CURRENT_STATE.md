# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-28
- **Version / Branch**: `v2.0.1` (with post-`v2.0.1` hardening commits) on `main`
- **Verification baseline**: `tsc` (0 errors), `check-vue-ts.cjs` (0 errors across all modified JS/TS `.vue`), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (79 passed, 0 failed), `node --test "tests/*.test.mjs"` (18 passed, 0 failed), forbidden CSS scan (0 hits), active Pug templates (0).

## Recently Completed Milestones
1. **Post-v2.0.1 — Tech Debt Cleanup, Pug-to-HTML, AMLL/Rust Hardening & Global Motion Unification**:
   - **Dead code & Pug retirement**: Deleted unreferenced Setting orphans (`SettingSync/`, `SettingOpenAPI.vue`, `SettingDesktopLyric.vue`, `ThemeEditModal/`, `ThemeSelectorModal.vue`, `SettingOdc.vue`, legacy `components/base/MusicList.vue`), removed unimplemented `powerSaveBlocker`/`isShowTaskProgess` controls & dead `winLyric` hooks (keeping `defaultSetting.ts` keys intact), wired `search.isFocusSearchBox`, and migrated all 10 remaining `<template lang="pug">` SFCs to AST-verified HTML templates.
   - **AMLL, cache & timer hardening**: Fixed overlapping `heavyRenderPause` killing AMLL 120Hz rAF loop, visibility-restore `0×0` freeze, TTML-only untimed blank state & `lxlrc`→`lrc` fallback; guarded `amllIsolationBg` refcount detach, `metadataResolver` all-error negative caching, bounded `artistAvatarCache` + `MusicComment` deep-sleep trim, and unmount/track-switch timer cleanups; added zero-dep Node unit tests (`tests/lyricMetadata.test.mjs`, `tests/lruCache.test.mjs`, 18 passed).
   - **Rust audit & test expansion**: Added NaN/Inf guards across `audio/dsp.rs` & `audio/engine.rs`, `#` fragment stripping in `audio/source.rs`, saturating interval math + reduced mutex hold scope in `queue.rs`, body-read cancellation in `http_bridge.rs`, and +44 Rust unit tests (35 → 79 passed).
   - **Global anti-jitter & YesPlayMusic motion parity**: Eliminated cover/icon compositor demotion jitter (`will-change: transform` on icon buttons, `isolation: isolate; transform: translateZ(0)` on rounded cover frames), unified sidebar/PlayBar/detail circular icon press physics (`220ms` `ease-out` / `spring-30`), upgraded play/pause & repeat icon swaps to persistent dual-slot `180ms` cross-scale transitions, and removed text-bearing `scale(...)` on popups/dropdowns/modals.
2. **v2.0.1 — Lyric Ranking, Unified Metadata Main Line, QQ/WY Comment Fixes & Perceptual Volume**:
   - **Lyric pipeline & translation borrowing**: Rewrote cross-provider selection & cache upgrades to strict quality-tier `getLyricRank` (word-synced tiers > line+trans > line > untimed, early-exit via `getProviderMaxRank`), upgraded translation borrowing (AMLL inline `ttm:role="x-translation"`, global offset + monotonic BIT DP alignment, coverage gate, `data-lx-borrowed="true"` instant hide on toggle-off for both auto and manual overrides).
   - **Unified metadata main line (`wy → tx → native`)**: Added `src/renderer/core/metadataResolver.ts` unifying Album Detail, Singer Detail, unified artist avatar cache (`unified::<name>`), and Music Comments (including local songs, multi-edition top-3 candidate fallback, and comment source switcher).
   - **QQ Music / NetEase SDK & comment polish**: Fixed QQ Music `zzcSign` `code: 2000` (pass pre-stringified JSON body to avoid Rust `serde_json` `BTreeMap` key reordering), migrated QQ Music latest comments to `GetNewCommentList` (`PicEnable: 1` + `LastCommentSeqNo` cursor), fixed NetEase latest-comment tail jump (`cursor: 0, orderType: 0` bypassing `offset >= 200` 400 cap), added zero-`backdrop-filter` blurred Lightbox for comment images, renamed `"企鹅音乐"` → `"QQ音乐"`, unified global source order (`wy/tx/kg/kw/mg`).
   - **Audio & UI cleanup**: Added quadratic perceptual volume curve (`v²`) in Rust `engine.rs` (0 dB bit-exact at 100%, -12 dB at 50%), set mouse-wheel volume step to 3% with touchpad smoothing, removed translucent white outer border rings on PlayDetail/Comment pills, and cleaned up dead/conflicting Settings tabs & options (Sync, OpenAPI, transparentWindow, tray theme, legacy lyric switches, desktop-lyric hotkeys, progress bar style, random modal animation, left/right window controls).
2. **v2.0.0 — Global YesPlayMusic v3.0 Visual & Interaction Unification**:
   - Rebuilt Artist/Album/Playlist/Search/Download/Discover/Leaderboard views, full-height scroll behind floating PlayBar with `v-scroll-edge-fade`, RGB Chroma `coverTone.ts`, PlayBar mini-lyric, `<common-singer-links>`, `1440×900` startup window.
3. **Rust Backend & AMLL `0.7.2`**:
   - Native downloader (`download.rs`), `lofty` tagging (`local_meta.rs`), WASAPI exclusive output, lock-free live-stream gating, AMLL `0.7.2` + `lyric@1.1.0` Titanium/Dynamic backgrounds, zero-drift `OdometerNumber`, un-like regret window (`pendingUnlike.ts`). Desktop lyrics (`winLyric`) permanently dropped.

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_2.0.1_x64-setup.exe` (GitHub Release `v2.0.1`).

## Open / Pending Items
- None blocking; ready for ongoing feature & polish iterations.
