# Current State & Open Items

*Keep concise (< 60 lines). Update after each major milestone or release build.*

- **Last updated**: 2027-01-01
- **Version / Branch**: `v3.1.0` on `main`
- **Verification baseline**: `tsc` (0 errors), `eslint` (0 errors), `cargo check` (0 warnings), `cargo test -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs` (402 passed, 0 failed), `node --test "tests/*.test.mjs"` (180 passed, 0 failed), forbidden CSS scan (0 hits), active Pug templates (0).

## Recently Completed Milestones
1. **v3.1.0 — AutoMix 3.1 Tier 1 + Tier 2 Pure-Rust Sonic & Engine Upgrades**:
   - **Analyzer v7 (`analyzer.rs`)**: Added per-bar `bar_chromas`, 10 Hz `drum/bass/vocal` activity curves, multi-channel `<200 Hz` gated `low_band_rms_db`, musical `phrase_boundaries_sec`, and clean instrumental Outro `loop_units` (`ANALYZER_VERSION = 7`, keeping 48s / 16 MiB bounded seek).
   - **Musical Planner (`automix_planner.rs`, `automix_types.rs`)**: Local overlap `bar_chromas` harmony & `local_overlap_bpm` beat-grid locking, phrase-aligned candidate scoring, activity-driven bass swap center & `HandoffTimelineProfile` (`Balanced / DrumFirst / BassLast / AmbientBed`), harmonic-adaptive dynamic 2.5 kHz vocal ducking spans, drum-gated B spatial entry & `echo_feedback`, RG-aware `b_low_trim_db`, vocal-safe ±1 semitone harmonic pitch bridge, short-outro `LoopExtensionPlan`, DJ-only `BeatRollPlan` (full pre-roll vocal guard), and `refresh_plan_arrangement`.
   - **Real-Time DSP & Engine (`automix_dsp.rs`, `dsp.rs`, `engine.rs`)**: Continuous RBJ 2.5 kHz `PeakingFilter`, independent `reverb_b` spatial entry bed (ducks on B vocals, exact zero by `p >= 0.96`), bounded +6 dB bass-handoff compensation eliminating offset-center dips, live RG `set_b_low_trim_db`, per-deck formant-preserving `SpectralTimeScaler::set_transpose_semitones`, zero-alloc DJ `DeckABeatRoll`, and Pre-Roll equal-period `DeckALoopExtender` with quantized source-frame budgets & ≤16 ms cancellation splice. Tests expanded to **402 Rust + 180 Node**.
2. **v3.0.0 — AutoMix Intelligent Seamless Mixing Engine (Phase 1 + Phase 2)**:
   - Bounded multi-channel audio analysis, SQLite persistence, 5 DSP strategies with independent `AutoMixPostTail`, dB-domain level release, TTML/LXLRC/LRC vocal avoidance & live IPC revision, SPSC lock-free/zero-alloc RT audio callback (**303 Rust + 180 Node**).
3. **v2.2.0 — Rust Audio Engine 2.0 (Gapless, ReplayGain, Local Watcher) & Full-Repo Stability Hardening**:
   - Sample-accurate Gapless playback, `lofty` ReplayGain/Opus R128 + soft limiter, `notify 8` local library incremental watcher & offline reconciliation (**146 Rust + 45 Node**).
4. **v2.1.0 / v2.0.x — YesPlayMusic v3 Visual Unification, Pug-to-HTML, Native Downloader & WASAPI Exclusive**:
   - Unified YesPlayMusic v3 UI & 120Hz motion, migrated final Pug SFCs, native Rust downloader, WASAPI exclusive output; desktop lyrics (`winLyric`) permanently dropped.

## Latest Release Artifact
- `src-tauri/target/release/bundle/nsis/LX Music_3.0.0_x64-setup.exe` (GitHub Release `v3.0.0`, 12.41 MiB; `v3.1.0` build pending).

## Open / Pending Items
- None blocking; ready for ongoing feature & polish iterations.
