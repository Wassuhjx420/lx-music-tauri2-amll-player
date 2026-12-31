# Architecture & Module Map

Concise codebase map so AI agents can jump directly to the owning file without broad exploration.

## 1. Frontend (`src/renderer/`, `src/common/`, `build-config/`)
- **Build & Tooling**:
  - `build-config/renderer/webpack.config.{base,dev,prod}.js`: Webpack 5 (`target: 'web'`, `vue-loader` + `ts-loader`, `pug`, `less` CSS Modules, `postcss-pxtorem`, `svg-sprite-loader`).
  - `build-config/renderer/pixi-stub.js`: Lightweight `@pixi/*` stub aliased in Webpack (AMLL `0.7.2` imports Pixi symbols for feature detection; we use native WebGL/DOM renderers).
  - `build-config/runner-dev.js`: Dev preview runner (`npm run dev`).
- **IPC & Platform Bridges (`src/common/`, `src/renderer/`)**:
  - `src/common/rendererIpc.ts` + `src/common/ipcNames.ts`: Maps all LX Music channels to Tauri `invoke('lx_ipc_invoke' | 'lx_ipc_send')` and `@tauri-apps/api/event` `listen()`.
  - `src/common/utils/{electron,nodejs}.ts`: Opener, clipboard, path helpers, MD5, Rust `fs_*` bridge.
  - `src/renderer/utils/request.js`: Routes HTTP requests to Rust `http_bridge.rs` (`http_request_bin` / `http_cancel`).
  - `src/renderer/plugins/player/index.ts`: Frontend audio adapter wrapping Rust `audio_*` commands (including Gapless/AutoMix transitions & `audio_update_next_vocal_spans`) with local clock interpolation, `desiredPlayState` arbitration, `seekSeq` superseding, and `seekGuardUntilPerfMs` guard.
  - `src/renderer/utils/lyricVocalSpans.ts`: Extracts absolute vocal intervals from TTML, word-timed LXLRC, and `[offset:]`-aware LRC for AutoMix vocal-clash avoidance.
  - **IPC Casing Convention**: Frontend `invoke()` passes **camelCase** keys matching Rust `#[tauri::command]` `snake_case` parameters or `#[serde(rename_all = "camelCase")]` structs. Standard app channels route via `lx_ipc_invoke` / `lx_ipc_send`; `src-tauri/capabilities/default.json` grants permissions to the `main` window.
- **PlayDetail & AMLL 120Hz Subsystem (`src/renderer/components/layout/PlayDetail/`)**:
  - `index.vue`: Fullscreen PlayDetail shell (primary Lyrics view + secondary Vinyl / Comments / Queue showcase panel, cover card draw transitions).
  - `AmllLyricPlayer.vue`: AMLL `0.7.2` Vue host (`visible` prop decoupled from `isPlaying`, `rawDelta` vs `springDelta` clock anchoring, adaptive low-FPS blur rescue).
  - `amllLyricAdapter.ts`: Converts LX/AMLL lyric data and runs `sanitizeLyricLines()` (enforces finite non-negative `startTime <= endTime`).
  - `amllPerfPatch.ts`: Lean `0.7.2` runtime patch layer (`dispose()` cleanup, zero-size `ResizeObserver`/layout deadlock guards, `restoreAmllPlayerVisibility()`, `blur(0.00px)` RenderPass strip, background vocal freeze, PR `#653` word-animation teardown).
  - `AmllBackground.vue` + `amllIsolationBg.ts` + `amllTitaniumBg.ts`: Switches cleanly among `'dynamic'` (fluid mesh), `'titanium'` (TitaniumRenderer quicksand), and `'static'` (CSS gradient) without dual WebGL contexts; rejects software WebGL adapters.
  - `AppleMusicCover.vue`: HLS animated cover (`hls.js` with `enableWorker: true`, `preload="metadata"`).
  - `components/`: `ControlBtns.vue`, `LyricSourcePanel.vue`, `CoverSourcePanel.vue`, `PlayDetailQueue.vue`, `MusicComment/`.
- **YesPlayMusic-Style Library & Views (`src/renderer/views/`)**:
  - `List/index.vue` + `List/components/`: Unified 4-tab library (`LibrarySongsView`, `LibraryPlaylistsView`, `LibraryArtistsView`, albums via `RecordShelfView` / `CoverFlowView`), `LibraryHeader`, `LibraryModeSwitch` (persists CoverFlow mode across tabs), `LibraryYearScrubber`.
  - `album/Detail/`, `singer/Detail/`, `songList/{List,Detail}/`, `Leaderboard/`, `Search/`, `Download/`, `Setting/`.
- **Shared UI & Motion Primitives**:
  - `src/renderer/assets/styles/{variables,index}.less`: Global motion tokens (`--motion-dur-*`, `--motion-ease-*`), accent color tokens, crisp motion mixins.
  - `src/renderer/utils/springMotion.ts`, `src/renderer/utils/compositions/useSlidingIndicator.ts`.
  - `src/renderer/components/common/`: `TrackContextMenu.vue` (unified global song right-click menu), `VolumeBtn.vue`, `TogglePlayModeBtn.vue`, `PlayListPanel.vue`, `LikeHeart.vue`, `OdometerNumber.vue`, `MusicPic.vue` + `musicPicLoader.ts`, `YmToast.vue`, `FpsMonitor.vue`, `AudioVisualizer.vue`.
- **Frontend Conventions & Dev Runtime**:
  - **No Pinia/Vuex**: Stores (`src/renderer/store/index.ts` and `store/*/state.ts`) export module-level `ref`/`reactive` directly; mutating exported `reactive` arrays/objects in place is the established pattern.
  - **Vue SFC Templates & Styles**: All active SFCs use standard HTML templates (Pug retired in v2.1.0); CSS Modules are opt-in `<style lang="less" module>` (`$style.*`, `exportLocalsConvention: 'camelCase'`); `postcss-pxtorem` (`rootValue: 16`) ignores `html` and `.ignore-to-rem`.
  - **Dev Preview Runtime**: `npm run dev` (`build-config/runner-dev.js`) binds `LX_DATA_DIR=./dev-data` and port `9180` (`LX_DEV_RENDERER_PORT` override). `src/renderer/main.ts` awaits `get_init_state` + `getSetting()` before mounting.
- **Stores (`src/renderer/store/`)**:
  - `library/` (songs/albums/artists/playlists selectors & avatar cache), `list/`, `player/` (state, progress, lyric, volume, playbackRate), `setting.ts`, `download/`, `leaderboard/`, `search/`, `songList/`, `album/`, `singer/`, `dislikeList/`.

## 2. Rust Backend (`src-tauri/src/`)
| File | Responsibility |
|---|---|
| `main.rs` / `lib.rs` | Tauri 2 app bootstrap, managed state, command registration. |
| `ipc_router.rs` | Central dispatcher for `lx_ipc_invoke` / `lx_ipc_send` channels from frontend. |
| `windows.rs` | Main window lifecycle, work-area clamping, WebView2 default context-menu disable, tray destroy/restore. |
| `storage/{mod,db}.rs` | SQLite v3 (`rusqlite` bundled, WAL) + `config_v2.json` + settings/list/lyric/url/download tables. |
| `audio/{mod,engine,dsp,analyzer,automix_types,automix_planner,automix_dsp,source,mf_decoder,wasapi_exclusive}.rs` | Lock-free native audio engine: `symphonia` + Windows MF fallback, `rubato` resampler, `signalsmith-stretch-rust` AutoMix beatmatching/post-mix tail & bounded multi-channel analyzer/planner, ReplayGain + lookahead peak limiter, 10-band EQ + low-freq energy (`LowFreq` throttled ~20Hz), `cpal` shared & WASAPI exclusive output, accurate seek & cue handling. |
| `audio_proxy.rs` | Local HTTP range/prefetch proxy for streaming tracks. |
| `queue.rs` | Backend mirror of playback queue for autonomous track switching when WebView2 is destroyed in tray. |
| `user_api/{mod.rs,bootstrap.js}` | Embedded QuickJS (`rquickjs`) custom music-source sandbox (`lx` v2.0.0 API, 16 MB cap, idle GC). |
| `http_bridge.rs` | Shared `reqwest` (`rustls-tls`) HTTP/2 client with per-request cancellation & proxy support. |
| `lyric_decode.rs` | Pure Rust KRC / QRC (3DES+zlib) / KW lyric decoders. |
| `download.rs` | Native concurrent streaming downloader with resume & progress events. |
| `local_meta.rs` | Pure Rust `lofty` local audio metadata/cover/lyric reader & tag writer. |
| `platform/{mod,smtc,taskbar,theme_watcher}.rs` | Windows tray, SMTC media controls, taskbar thumbnail toolbar buttons, system dark/light theme watcher. |

## 3. Intentionally Removed / Abandoned Features (Do NOT Re-Add)
- **Desktop lyrics (`winLyric` / `src/renderer-lyric`)**: Explicitly discarded by user decision. Do not build, wire, or surface desktop-lyric UI/window flows.
- **Legacy audition / default listening list ("试听列表")**: Removed from playlists view during YesPlay library refactor.
- **Top-right pin-window button & duplicate PlayDetail top-right hide button**: Intentionally removed; PlayDetail collapse uses the bottom-left control only.
