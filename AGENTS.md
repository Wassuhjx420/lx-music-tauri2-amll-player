# AGENTS.md — LX Music Tauri 2 + AMLL Player

Authoritative repo guide for AI coding agents (Antigravity & Pi workers). Keep this file concise; read `docs/*.md` on demand.

## 1. Project Snapshot
- **Stack**: Tauri 2 + Rust backend (`src-tauri/`) + Vue 3.3 (`~3.3.13`) / TypeScript 5.9 / Less / Webpack 5 frontend (`src/renderer/`) + AMLL `0.7.2` 120Hz lyrics (`@applemusic-like-lyrics/core@0.7.2`, `lyric@1.1.0`).
- **Design direction**: YesPlayMusic v3.0 visual hierarchy, library model, and crisp GPU-composited motion (`transform` / `opacity` only), tuned for 120Hz Windows WebView2 DirectFlip.
- **Path aliases**: `@renderer/*` -> `src/renderer/*`, `@common/*` -> `src/common/*`, `@static/*` -> `src/static/*`, `@root/*` -> `src/*`.
- **Active branch**: `main` (YesPlayMusic v3.0 refactor merged from `feat/ui-yesplaymusic-v3`).

## 2. On-Demand Docs (Read Before Editing Relevant Areas)
- **[docs/CURRENT_STATE.md](./docs/CURRENT_STATE.md)**: Read first when resuming ongoing work, checking latest completed batches, installer status, or open items.
- **[docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)**: Read before modifying unfamiliar frontend views/stores, IPC channels, or Rust backend modules (also lists intentionally removed/abandoned features).
- **[docs/PITFALLS.md](./docs/PITFALLS.md)**: Read before touching AMLL lyrics/backgrounds, WebView2/window config, CSS animations/3D views, Vue 3.3 TS, or Rust audio/builds.
- `docs/archive/TAURI2_RUST_MIGRATION_PLAN.md`: **Historical archive only — DO NOT follow.**

## 3. Exact Verification Commands
Run only the commands relevant to modified files (PowerShell 5.1 syntax: `;` + `$LASTEXITCODE`, never `&&` or `||`):
- **Frontend `.ts`**:
  `npx tsc -p src/renderer/tsconfig.json --noEmit`
  *(NEVER run bare `npx tsc --noEmit` — it scans `src-tauri/target/` and fails.)*
- **Vue SFC `.vue`** *(catches `ts-loader` errors that plain `tsc` skips)*:
  `node C:\Users\wassuh\.gemini\config\skills\pi-commander\scripts\check-vue-ts.cjs --project src/renderer/tsconfig.json <modified .vue files>`
- **ESLint**:
  `npx eslint <modified files>`
- **CSS red-line check** *(must return 0 hits in `src/renderer/`)*:
  Scan modified files for `backdrop-filter:` and `transition: all`.
- **Rust**:
  `cargo check --manifest-path src-tauri/Cargo.toml`
  `cargo test --manifest-path src-tauri/Cargo.toml -- --skip rsa_spki_and_dev_user_apis_load_in_quickjs`
  *(The skipped test depends on an external local custom-source fixture and fails by design in standard runs.)*

## 4. Non-Negotiable Red Lines (Zero Tolerance)
1. **UI & 120Hz Motion**:
   - **ZERO `backdrop-filter: blur(...)`** anywhere in `src/renderer/`.
   - **ZERO `transition: all`** anywhere in `src/renderer/` — animate explicit properties only (`transform`, `opacity`, `color`, `background-color`).
   - Do **not** apply `transform: scale(...)` to text-bearing elements, and keep active/inactive tab `font-weight` constant (prevents Windows DirectWrite subpixel shift/blur).
   - Drive durations/easings via `--motion-dur-*` / `--motion-ease-*` tokens and honor `:root.disableAnimation` + `@media (prefers-reduced-motion: reduce)`.
2. **WebView2 & Windows**:
   - **NEVER** add `--enable-zero-copy` to WebView2 browser args (causes ~200 MB GPU commit spike on dual-GPU laptops).
   - Keep `main` window `transparent: false` (required for DirectFlip 120Hz).
   - Desktop lyrics (`winLyric`) are **intentionally abandoned** — do not implement or re-wire them.
3. **Vue 3.3 & TypeScript**:
   - Register any new `src/common/types/*.d.ts` inside `src/renderer/types/common.d.ts`.
   - In `<script setup lang="ts">`, explicitly type array callback params on `withDefaults(defineProps<...>())` props (prevents Webpack `ts-loader` `TS7006`), without redundant `as` casts.
   - Never write `type: [Number, null]` in runtime `defineProps` — use `type: Number as PropType<number | null>`.
   - Avoid multi-branch `v-if / v-else-if` inside a single `<transition>` in Vue 3.3 (`parentNode` null crash).
4. **Rust & Cargo**:
   - Keep `src-tauri/Cargo.toml` `[lib] crate-type = ["rlib"]` (never restore `staticlib`/`cdylib`, which produces 1.2 GB `.lib` files per build hash).
5. **Build, Safety & Environment**:
   - Daily testing uses `npm run dev` (`LX Music [Dev Preview]`). **NEVER** run `npm run build`, `npm run build:renderer`, `npx tauri build`, `git push`, `git reset --hard`, or `git clean` unless explicitly ordered.
   - Keep temporary/cache files off `C:\` (use `F:\DevCache\tmp\`). Never commit `dev-data/` or personal DB/config files.
   - When the user explicitly requests an NSIS release build, set `$env:TEMP = "F:\DevCache\tmp"`, `$env:TMP = "F:\DevCache\tmp"`, and local proxy env vars if needed before `npm run build` / `npx tauri build --bundles nsis`.

## 5. Living Doc Maintenance
- After finishing a major feature batch, bugfix milestone, or release build, briefly update `docs/CURRENT_STATE.md` (keep `< 60` lines) and record any new recurring trap in `docs/PITFALLS.md`.
