# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-25
- **Version / Branch**: `v2.0.0` on `main`
- **Verification baseline**: `tsc` (0 errors), `check-vue-ts.cjs` (0 errors), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (34 passed, 0 failed), forbidden CSS scan (0 hits).

## Recently Completed Milestones
1. **v2.0.0 — Global YesPlayMusic v3.0 Visual & Interaction Unification**:
   - **Pages rebuilt 1:1 to YesPlayMusic**: Artist Detail (148px avatar, 60px title, 400×276 deep-toned Latest Release card, inline 5→50 Hot Songs expand with 26px rank numbers, double-click play, full `TrackContextMenu`, 6-card horizontal Album shelf with `< >` smooth paging & auto-append), Album Detail (grand poster layout, clean tracklist, unclipped soft elevation shadow, word-boundary title wrap), Playlist Detail (Plan A 2×2 collage, Top Artists chips, sort tabs, reactive `shallowRef` loading), Search (56px borderless capsule bar, idle two-column ranked Hot Search + Recent Searches, custom source order `wy/tx/kg/kw/all`, full `AllOverview` right-click menu, sleek dropdown scrollbar), Download (custom `DownloadContextMenu` & unified progress/quality UI), Discover & Leaderboard.
   - **Global polish**: Full-height scroll behind the floating PlayBar with YesPlayMusic `110px` bottom scrim + `v-scroll-edge-fade` (vertical & horizontal 24px alpha mask); RecordShelf center-out `25ms` staggered fan-out entrance wave; RGB Chroma `coverTone.ts` + 640px `CoverWash`; unified PlayDetail Control Center & full-window modal backdrop scrim; mini-lyric in PlayBar (Plan A in-place opacity transition, TTML sync, `common.miniLyricAlwaysShow` setting); 600ms PlayBar tooltip delay & window/cover tooltip cleanup; individual multi-artist clickable `<common-singer-links>`; default startup window `1440×900`.
2. **Rust Backend Phase 3 & Stability**:
   - Native streaming downloader (`download.rs`), `lofty` metadata/tagging (`local_meta.rs`), WASAPI exclusive output, lock-free atomic live-stream gating & coalescing, `Cargo.toml` `crate-type = ["rlib"]`. Desktop lyrics (`winLyric`) permanently dropped.
3. **AMLL `0.7.2` + `lyric@1.1.0` & Lyric Pipeline**:
   - Titanium Quicksand background, single-commit zero-overwrite lyric delivery, Apple Music 1-RTT cache, AMLL circuit breaker & `measureWords()` mixed-padding fix, `PlayDetail` idle-freeze & tab-switch focus fixes, `OdometerNumber` zero-drift WAAPI roller, un-like regret window (`pendingUnlike.ts`).

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_2.0.0_x64-setup.exe` (GitHub Release `v2.0.0`).

## Open / Pending Items
- None blocking; ready for ongoing feature & polish iterations.
