# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2026-12-31
- **Version / Branch**: `v3.0.0` on `main`
- **Verification baseline**: `tsc` (0 errors), `check-vue-ts.cjs` (0 errors across all 4 modified `.vue`), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (303 passed, 0 failed), `node --test "tests/*.test.mjs"` (180 passed, 0 failed), forbidden CSS scan (0 hits), active Pug templates (0).

## Recently Completed Milestones
1. **v3.0.0 — AutoMix Intelligent Seamless Mixing Engine (Phase 1 + Phase 2)**:
   - **Audio Analysis & Caching (`analyzer.rs`, `storage/db.rs`)**: Bounded 16 MiB `BoundedMediaSource` + Coarse outro seek, original-rate multi-channel BS.1770 LUFS/RMS/peak + 10 Hz absolute dBFS energy envelope (`energy_curve_db_10hz`, `ANALYZER_VERSION = 5`), BPM/beats/Camelot key/ending classification & SQLite persistence.
   - **Musical Planner (`automix_planner.rs`, `automix_types.rs`)**: `auto | dj | smooth` profiles (default off, skip same-album on), tail-preserving outro & runway-aware intro scoring, 8–12s non-beatmatched blends, 17-point local mixed-power continuity scoring, audibility-weighted fade harmonic cost, Gapless quality floor, `plan_tempo_glide_for_limit`, and `plan_automix_from_earliest_start` late/async re-planning.
   - **Real-Time DSP & Post-Mix Tail (`automix_dsp.rs`, `dsp.rs`, `engine.rs`)**: `signalsmith-stretch-rust` beatmatching + post-mix glide, reshaped 3-stage Reverb/Echo coexistence & flat-bass SmoothEnergy / mid-full FilterSweep / calibrated BassSwap curves, independent `AutoMixPostTail` decaying past `MixEnd` with live ReplayGain shadow recalibration & early-EOF draining, dB-domain smoothstep level-match release, precise Symphonia `cue_to` with Vorbis pre-roll, and lock-free/zero-alloc RT audio callback boundary SPSC.
   - **Frontend, Lyric Vocals & IPC (`lyricVocalSpans.ts`, `plugins/player/index.ts`, `usePreloadNextMusic.ts`, `PlayBar`, `PlayDetail`, `SettingPlay.vue`)**: TTML/LXLRC/LRC (`[offset:]` + secondary role filtering) vocal span extraction, live `audio_update_next_vocal_spans` plan revision, `audio_clear_next -> audibleEpoch` reconciliation, `AudioSnapshot.{epoch, userPlaybackRate}`, non-contiguous epoch & pause-intent guards, and short-track overlap preload deferral. Tests expanded to **303 Rust + 180 Node**.
2. **v2.2.0 — Rust Audio Engine 2.0 (Gapless, ReplayGain, Local Watcher) & Full-Repo Stability Hardening**:
   - Sample-accurate Gapless playback, `lofty` ReplayGain/Opus R128 + soft limiter, `notify 8` local library incremental watcher & offline reconciliation, and broad audio/lyric/download/metadata race fixes (**146 Rust + 45 Node**).
3. **v2.1.0 — Tech Debt Cleanup, Pug-to-HTML, AMLL/Rust Hardening & Global Motion Unification**:
   - Removed unused Setting/Theme/Sync orphans, migrated final 10 Pug SFCs to HTML, hardened AMLL 120Hz lifecycles & global motion.
4. **v2.0.1 / v2.0.0 — YesPlayMusic v3 Visual Unification, Native Downloader, WASAPI Exclusive & Lyric/Comment Fixes**:
   - Rebuilt views & PlayDetail, native Rust downloader, WASAPI exclusive output, unified `wy → tx → native` metadata, quadratic perceptual volume; desktop lyrics (`winLyric`) permanently dropped.

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_2.2.0_x64-setup.exe` (v3.0.0 source tagged; NSIS installer not yet rebuilt).

## Open / Pending Items
- None blocking; optional `v3.0.0` NSIS release build when requested.
