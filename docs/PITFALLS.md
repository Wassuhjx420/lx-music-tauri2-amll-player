# Subsystem Pitfalls & Hard-Won Lessons

Read the relevant section before modifying any of these areas to avoid reintroducing solved bugs.

## A. AMLL `0.7.2`, Lyrics & Backgrounds
1. **Synchronous `calcLayout`**: In `@applemusic-like-lyrics/core@0.7.2`, `calcLayout(reason: LayoutReason)` is synchronous and takes 1 enum arg (`LayoutReasonStrategyMap[reason]`), NOT the old 2-arg async `calcLayout(true, true)`. Use `setLyricProcessConfig` (not `setOptimizeOptions`).
2. **`v-show` / `display: none` zero-height deadlock**: AMLL `0.7.2` `ResizeObserver` lacks zero-size guards — hiding the player via `v-show` stamps `heights[i] = 0; isMeasured[i] = 1`, permanently breaking scroll/focus and hiding lines when switching PlayDetail tabs (Lyrics ↔ Vinyl/Comments/Queue).
   - Keep `AmllLyricPlayer`'s `visible` prop decoupled from `isPlaying`.
   - Keep zero-size prototype guards + `restoreAmllPlayerVisibility()` in `amllPerfPatch.ts`.
   - Keep `grid-template-rows: minmax(0, 1fr)` on PlayDetail `.main`.
3. **Timestamp sanitization**: `0.7.2` throws `TypeError`/`RangeError` on invalid timestamps (`startTime > endTime`, negative, `NaN`). Always pass lyric lines through `sanitizeLyricLines()` in `amllLyricAdapter.ts` (covers lines, words, and `word.ruby`).
4. **Pixi stub parity**: `build-config/renderer/pixi-stub.js` must export every symbol AMLL `0.7.2` imports from `@pixi/*` (including `utils: { isWebGLSupported: () => false }` from `@pixi/core`). Check `amll-core.mjs` imports after any AMLL upgrade.
5. **GPU / Compositor pressure on lyric lines**:
   - Never add permanent `will-change: transform, opacity` on `[data-amll-role="line-wrapper"]` or `will-change: transform` on `[data-amll-role="line"]`.
   - AMLL writes literal `style.filter = "blur(0.00px)"` on zero-blur lines; `amllPerfPatch.ts` strips it to `''` to eliminate dead GPU filter RenderPasses.
   - `AmllLyricPlayer.vue` separates uncapped `rawDelta` (for clock advancement & adaptive low-FPS blur rescue at <18 FPS) from `springDelta = Math.min(100, rawDelta)`, and anchors `estimatedPlayTime` continuously to `getCurrentTime()`.
   - In `handleLineClick`, emit `'seek'` **before** local synchronous layout/style work so audio seek is never delayed by main-thread rendering.
6. **Backgrounds & HLS Cover**:
   - `AmllBackground.vue` must never hold two live WebGL contexts simultaneously when switching `'dynamic' | 'titanium' | 'static'`.
   - `amllIsolationBg.ts` and `amllTitaniumBg.ts` reject software WebGL renderers (`SwiftShader`, `Microsoft Basic Render`, `llvmpipe`, `Software Adapter`) and fall back to lightweight CSS gradients.
   - Do not mount a hidden duplicate `AppleMusicCover` in PlayDetail's secondary column (gate with `v-if="!isPrimaryView && playMusicInfo.musicInfo"`). Keep `preload="metadata"` and `hls.js` `enableWorker: true`.
7. **AMLL `measureWords()` first-word padding trap**: `0.7.2` `measureWords()` reads only `words[0].mainElement`'s `paddingLeft` and applies it to every word; mixed padding (non-emphasized `.4em` vs emphasized `1em`) collapses later words' `height`/`width` and breaks word masking. `amllPerfPatch.ts` patches `lineProto.measureWords` to measure each word's own padding/size (computed style cached per `className` per call).

## B. WebView2, Windows Rendering & Motion
1. **Forbidden CSS**: ZERO `backdrop-filter: blur(...)` and ZERO `transition: all` anywhere in `src/renderer/`.
2. **Windows DirectWrite text shift/blur & compositor demotion snap**: Never apply `transform: scale(...)` to text-bearing elements (buttons/tabs/cards/popups with text inside); keep `font-weight` identical between active and inactive states; avoid animating layout geometry. In modern Chromium/WebView2 (`CompositeAfterPaint`), identity `transform: translate3d(0,0,0) scale3d(1,1,1)` is still demoted when an animation ends, causing a 0.5–1px re-rasterization snap on scaled SVG icon buttons or rounded covers — pin small icon buttons with `will-change: transform` and isolate rounded cover frames with `isolation: isolate; transform: translateZ(0)`.
3. **`postcss-pxtorem` & `remScale`**: CSS `px` scales with `rootFontSize / 16`. JS calculations for virtual-list row heights, stage heights, or scroll offsets must multiply by `remScale`.
4. **CSS 3D `perspective` isolation**: Do not put an `opacity < 1` transition on an ancestor between a `perspective` container and `rotateY(...)` cards (e.g., `CoverFlowView.vue` keeps `perspective: 1120px` directly on `.cardsPlane`).
5. **WebView2 flags (`src-tauri/tauri.conf.json`)**:
   - NEVER add `--enable-zero-copy`.
   - Keep `transparent: false` on `main` window for 120Hz DirectFlip.
   - Keep `--disable-background-timer-throttling --disable-backgrounding-occluded-windows --disable-renderer-backgrounding` so visible/occluded desktop windows are not throttled into lag; only trigger deep sleep / `SetMemoryUsageTargetLevel(LOW)` when truly minimized or hidden to tray (`hiddenByBackend` in `windowLifecycle.ts`).
   - JS heap cap is `--js-flags=--max-old-space-size=512`.

## C. Vue 3.3, TypeScript, ESLint & UI Interaction Quirks
1. **ESLint style & CWD**: `.eslintrc.base.cjs` enforces `space-before-function-paren: ['error', 'never']` (write `async()`, `function foo()`) and `comma-dangle: ['error', 'always-multiline']`. Always run `npx eslint` from the repo root (`lx-music-tauri2-amll-player/`) so nested `src/renderer/.eslintrc.cjs` (`root: true`) and tsconfig paths resolve accurately.
2. **`ts-loader` / `vue-loader` vs `tsc` & `eslint`**: Plain `tsc --noEmit` ignores `.vue` files, and ESLint's TypeScript parser silently accepts TS type annotations accidentally written inside plain JS `<script>` / `<script setup>` blocks (which then fail `vue-loader` / `@vue/compiler-sfc` at dev/build time). Always verify **all** modified `.vue` files (both JS and TS) with `check-vue-ts.cjs` (which compiles both scripts and HTML templates via `@vue/compiler-sfc` plus TS type-checks `lang="ts"` blocks). Explicitly type array callback params on `withDefaults(defineProps<...>())` props without redundant `as` assertions.
3. **Type registration & runtime props**: Register new `src/common/types/*.d.ts` in `src/renderer/types/common.d.ts`; use `type: Number as PropType<number | null>` instead of `[Number, null]`; avoid multi-branch `v-if`/`v-else-if` inside a single `<transition>`.
4. **`useSlidingIndicator` TDZ**: Declare any `ref`/`computed` used in `watchSource` *before* calling `useSlidingIndicator`; place CSS animated modifier classes *after* base `transition: none`.
5. **`@common/utils/vueTools`**: Does NOT export `onActivated`/`onDeactivated` — use `watch(..., { flush: 'post' })` or direct Vue imports where appropriate.
6. **Un-like regret UX**: In liked songs list, clicking the filled heart to un-like must NOT immediately remove the row (which causes list flicker and prevents undo); show an empty heart until the user leaves/refreshes the view.
7. **`postcss-pxtorem` vs inline `max-width` on `<material-modal>`**: `Modal.vue` writes `maxWidth` as raw inline `px`, whereas inner `.main` CSS `width` converts to `rem` and clips on the right when root `font-size > 16px`. Pass viewport-relative `max-width="calc(100vw - 32px)"` with `max-width: 100%; box-sizing: border-box;`.
8. **Non-reactive `allMusicList` & `historyList`**: `allMusicList` is `markRaw(new Map())` (non-reactive — never read directly in `computed()` without a reactive `shallowRef` updated by `getListMusics` + `myListUpdate`), and `historyList` in `store/search/state.ts` is `shallowReactive([])` (not a `ref`, so access `.length`, never `.value.length`).
9. **Global `plugins/Tips` `aria-label` hijack**: Any element with `aria-label` pops up a legacy tooltip unless it has `ignore-tip`. Always pair accessibility `aria-label` with `ignore-tip` when tooltips are intentionally suppressed or managed elsewhere.
10. **WAAPI `OdometerNumber` + parent `transition: color`**: Never run CSS `transition: color` on an ancestor of `<common-odometer-number>` — Chromium caches the mid-transition color on WAAPI-promoted digit layers. Transition `opacity` instead.
11. **Full-height scroll behind floating PlayBar**: `View.vue` must NOT clip `.view-container` with `padding-bottom: 90px`; let scroll containers extend to `bottom: 0` behind `PlayBar`'s `110px` `.bottomFade` with `110px` inner content bottom padding (and `104px–108px` bottom clearance on fixed non-scrolling hero columns/shelves).
12. **TTML-only lyrics in `core/lyric.ts`**: Apple Music / AMLL TTML DB returns `{ lyric: '', ttml: '<tt ...>' }`; `core/lyric.ts` must fall back to `convertTtmlToLrc(ttml)` and listen to `setProgress` -> `seek()` so mini-lyric stays synced.

## D. Rust Audio Engine, IPC & Builds
1. **Seek consistency**: In `src-tauri/src/audio/engine.rs`, `apply_active_seek` must only reset the pipeline, flush `cons_pcm`, and update `position_us` when `active.seek(sec)` succeeds (`true`); skip `Progress` ticks while `seeking == true`. Frontend `plugins/player/index.ts` guards stale progress for `1500ms` (cleared immediately on confirming `Progress` within `0.75s`) and supersedes stale seeks via `seekSeq`.
2. **LowFreq IPC throttling & lock-free background emission**: Throttle `LowFreq`-only events in `engine.rs` (`>= 48ms`, `delta > 0.01`), coalesce `Progress`/`LowFreq`/`Spectrum` in `queue.rs`, and NEVER call `win.is_visible()`/`win.is_minimized()` or hold `self.app.lock()` across `emit` on background threads (Tauri's `is_visible`/`is_minimized` synchronously blocks on the Win32 UI thread). Gate live streams via lock-free atomics (`WindowState::can_emit_live_stream`) + renderer rAF heartbeats.
3. **`rquickjs` on Windows MSVC**: Do NOT enable the `bindgen` feature (uses pre-generated bindings, no LLVM required).
4. **Cargo target bloat**: Keep `[lib] crate-type = ["rlib"]`, `[profile.dev] debug = "line-tables-only"`, and `[profile.dev.package."*"] debug = false` in `src-tauri/Cargo.toml`. If `src-tauri/target` grows large from old hashes, `cargo clean --manifest-path src-tauri/Cargo.toml --profile dev` (or `--profile release`) safely reclaims space.
5. **Known skipped Rust test**: Always run `cargo test --manifest-path src-tauri/Cargo.toml -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs`.
6. **Rust `serde_json` key-reordering breaks signed JSON bodies**: `serde_json = "1"` (without `preserve_order`) uses `BTreeMap` and re-sorts object keys alphabetically. Any SDK that signs `JSON.stringify(data)` (e.g., QQ Music `zzcSign` in `tx/utils/index.js`) MUST pass the exact pre-stringified `body` string with `Content-Type: application/json; charset=utf-8` to `http_bridge`, otherwise the remote API rejects with `code: 2000`.
7. **Music SDK comment pagination traps**: QQ Music `music.globalComment.CommentRead.GetNewCommentList` (`PicEnable: 1`) requires `LastCommentSeqNo` cursor pagination (not `PageNum` alone); NetEase `/weapi/comment/resource/comments/get` rejects `offset >= 200` with `code: 400` — use `cursor: 0, orderType: 0` to jump directly to the last page (earliest comments).
8. **Gapless epoch separation & frontend seek guard**: In `src-tauri/src/audio/engine.rs`, `decode_epoch` advances ahead of audible `load_epoch` during gapless pre-decode; the CPAL/WASAPI render callback uses a lock-free `AtomicU64` frame countdown (`gapless_countdown_frames`) and only touches `gapless_pending` at the boundary frame. On the frontend, `applyGaplessTransition` sets `isGaplessTransitioning()` around `setPlayMusicInfo` so `usePlayProgress.ts`'s `musicToggled` handler skips `setCurrentTime`/`handlePause`, and `lib.rs` calls `audio.clear_next()` when destroying the main window to tray mode.
9. **Release NSIS build (only when user explicitly asks)**:
   ```powershell
   $env:TEMP = "F:\DevCache\tmp"; $env:TMP = "F:\DevCache\tmp"
   $env:HTTP_PROXY = "http://127.0.0.1:7890"; $env:HTTPS_PROXY = "http://127.0.0.1:7890"
   npm run build
   ```
