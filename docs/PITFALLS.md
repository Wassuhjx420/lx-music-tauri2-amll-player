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
2. **Windows DirectWrite text shift/blur**: Never apply `transform: scale(...)` to text-bearing elements (buttons/tabs/cards with text inside); keep `font-weight` identical between active and inactive states; avoid animating layout geometry.
3. **`postcss-pxtorem` & `remScale`**: CSS `px` scales with `rootFontSize / 16`. JS calculations for virtual-list row heights, stage heights, or scroll offsets must multiply by `remScale`.
4. **CSS 3D `perspective` isolation**: Do not put an `opacity < 1` transition on an ancestor between a `perspective` container and `rotateY(...)` cards (e.g., `CoverFlowView.vue` keeps `perspective: 1120px` directly on `.cardsPlane`).
5. **WebView2 flags (`src-tauri/tauri.conf.json`)**:
   - NEVER add `--enable-zero-copy`.
   - Keep `transparent: false` on `main` window for 120Hz DirectFlip.
   - Keep `--disable-background-timer-throttling --disable-backgrounding-occluded-windows --disable-renderer-backgrounding` so visible/occluded desktop windows are not throttled into lag; only trigger deep sleep / `SetMemoryUsageTargetLevel(LOW)` when truly minimized or hidden to tray (`hiddenByBackend` in `windowLifecycle.ts`).
   - JS heap cap is `--js-flags=--max-old-space-size=512`.

## C. Vue 3.3, TypeScript, ESLint & UI Interaction Quirks
1. **ESLint style & CWD**: `.eslintrc.base.cjs` enforces `space-before-function-paren: ['error', 'never']` (write `async()`, `function foo()`) and `comma-dangle: ['error', 'always-multiline']`. Always run `npx eslint` from the repo root (`lx-music-tauri2-amll-player/`) so nested `src/renderer/.eslintrc.cjs` (`root: true`) and tsconfig paths resolve accurately.
2. **`ts-loader` vs `tsc`**: Plain `tsc --noEmit` ignores `.vue` files. Always verify modified `.vue` files with `check-vue-ts.cjs`. Explicitly type array callback params on `withDefaults(defineProps<...>())` props without redundant `as` assertions.
3. **Type registration & runtime props**: Register new `src/common/types/*.d.ts` in `src/renderer/types/common.d.ts`; use `type: Number as PropType<number | null>` instead of `[Number, null]`; avoid multi-branch `v-if`/`v-else-if` inside a single `<transition>`.
4. **`useSlidingIndicator` TDZ**: Declare any `ref`/`computed` used in `watchSource` *before* calling `useSlidingIndicator`; place CSS animated modifier classes *after* base `transition: none`.
5. **`@common/utils/vueTools`**: Does NOT export `onActivated`/`onDeactivated` — use `watch(..., { flush: 'post' })` or direct Vue imports where appropriate.
6. **Un-like regret UX**: In liked songs list, clicking the filled heart to un-like must NOT immediately remove the row (which causes list flicker and prevents undo); show an empty heart until the user leaves/refreshes the view.

## D. Rust Audio Engine, IPC & Builds
1. **Seek consistency**: In `src-tauri/src/audio/engine.rs`, `apply_active_seek` must only reset the pipeline, flush `cons_pcm`, and update `position_us` when `active.seek(sec)` succeeds (`true`); skip `Progress` ticks while `seeking == true`. Frontend `plugins/player/index.ts` guards stale progress for `1500ms` (cleared immediately on confirming `Progress` within `0.75s`) and supersedes stale seeks via `seekSeq`.
2. **LowFreq IPC throttling & lock-free background emission**: Throttle `LowFreq`-only events in `engine.rs` (`>= 48ms`, `delta > 0.01`), coalesce `Progress`/`LowFreq`/`Spectrum` in `queue.rs`, and NEVER call `win.is_visible()`/`win.is_minimized()` or hold `self.app.lock()` across `emit` on background threads (Tauri's `is_visible`/`is_minimized` synchronously blocks on the Win32 UI thread). Gate live streams via lock-free atomics (`WindowState::can_emit_live_stream`) + renderer rAF heartbeats.
3. **`rquickjs` on Windows MSVC**: Do NOT enable the `bindgen` feature (uses pre-generated bindings, no LLVM required).
4. **Cargo target bloat**: Keep `[lib] crate-type = ["rlib"]`, `[profile.dev] debug = "line-tables-only"`, and `[profile.dev.package."*"] debug = false` in `src-tauri/Cargo.toml`. If `src-tauri/target` grows large from old hashes, `cargo clean --manifest-path src-tauri/Cargo.toml --profile dev` (or `--profile release`) safely reclaims space.
5. **Known skipped Rust test**: Always run `cargo test --manifest-path src-tauri/Cargo.toml -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs`.
6. **Release NSIS build (only when user explicitly asks)**:
   ```powershell
   $env:TEMP = "F:\DevCache\tmp"; $env:TMP = "F:\DevCache\tmp"
   $env:HTTP_PROXY = "http://127.0.0.1:7890"; $env:HTTPS_PROXY = "http://127.0.0.1:7890"
   npm run build
   ```
