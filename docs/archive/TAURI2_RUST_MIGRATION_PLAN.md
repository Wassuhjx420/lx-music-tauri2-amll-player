> **[HISTORICAL ARCHIVE — DO NOT FOLLOW]**
> This document is the initial Electron-to-Tauri2 migration plan (legacy D:\ paths, superseded UI/HLS/desktop-lyric decisions). For active rules and architecture, read ../../AGENTS.md and ../ARCHITECTURE.md, ../PITFALLS.md, ../CURRENT_STATE.md.

---

# LX Music Tauri 2 + Rust 后端迁移优化计划书（三阶段完整实施方案）

> **新独立项目路径**：`D:\lx-music-tauri2-amll-player`（独立仓库，与原 Electron 版彻底隔离）  
> **只读参考/前端源项目**：`D:\lx-music-desktop-2.12.2-amll-player`（**严禁修改原项目任何文件**；Phase 1 从中复制 `src/renderer`、`src/common`、`src/lang`、`src/renderer-lyric`、`src/static` 等前端资产到新目录）  
> **目标平台**：Windows 10 / Windows 11 (x64, MSVC + 系统自带 Edge WebView2)  
> **核心策略**：**100% 复用现有 Vue 3 + AMLL 120Hz 歌词页（含 `amllPerfPatch.ts`、流体背景、动态封面、全套歌单/搜索/主题/多语言页面），零 UI 重写！** 仅把 **Electron 宿主、Node 主进程、SQLite Worker、`userApi` 隐藏浏览器窗口、HTTP/加密/解密层、音频播放引擎** 全部替换为 **Tauri 2 + 纯 Rust 后端**。

---

## 0. 执行红线与性能验收目标（执行 AI 必读）

### 0.1 安全与隔离红线
1. **目录隔离**：全部代码生成与修改只允许在 `D:\lx-music-tauri2-amll-player\` 内执行，**严禁改动** `D:\lx-music-desktop-2.12.2-amll-player\`。
2. **用户生产数据保护**：开发调试阶段将 `%AppData%\lx-music-desktop\LxDatas\lx.data.db` 和 `config_v2.json` **只读复制**到 `D:\lx-music-tauri2-amll-player\dev-data\` 测试，严禁直接覆盖用户正式目录，直到 Phase 3 验收通过。
3. **视觉与动效 100% 零降级**：
   - 原样保留 [AmllLyricPlayer.vue](file:///D:/lx-music-desktop-2.12.2-amll-player/src/renderer/components/layout/PlayDetail/AmllLyricPlayer.vue)、[amllPerfPatch.ts](file:///D:/lx-music-desktop-2.12.2-amll-player/src/renderer/components/layout/PlayDetail/amllPerfPatch.ts)、[AmllBackground.vue](file:///D:/lx-music-desktop-2.12.2-amll-player/src/renderer/components/layout/PlayDetail/AmllBackground.vue)、[AppleMusicCover.vue](file:///D:/lx-music-desktop-2.12.2-amll-player/src/renderer/components/layout/PlayDetail/AppleMusicCover.vue) 与 [FpsMonitor.vue](file:///D:/lx-music-desktop-2.12.2-amll-player/src/renderer/components/common/FpsMonitor.vue) 的全部视觉效果与 120Hz 滑动窗口优化。
   - **前端构建保留 Webpack 5（仅把 `target` 从 `'electron-renderer'` 改为 `'web'`）**，**严禁顺手把前端重构迁移到 Vite**（原项目大量使用 `pug`、`less` CSS Modules、`svg-sprite-loader`，换 Vite 会制造大量无关打包报错）。
4. **Dev 预览开发红线（禁止每次改动打包）**：
   - 以后全部代码修改、UI/动效调试与问题修复，**一律在项目根目录 `D:\lx-music-tauri2-amll-player` 运行 `npm run dev`**，直接在独立 `LX Music [Dev Preview]` 预览窗口中验证修改（支持热更新），无需每次编译打包安装包。
   - **严禁未受指令自动执行 `npm run build` / `tauri build`**，仅在用户**明确下达打包安装包命令**时才执行构建/打包。

### 0.2 硬性性能与内存目标（Release 打包版、关闭 DevTools、任务管理器总进程树私有工作集）

| 运行场景 | 验收目标 | 核心技术来源 |
|---|---:|---|
| **后台托盘听歌**（无损播放 + 自动切歌 + SMTC + 全局热键） | **`15 ~ 30 MB`**（硬红线 **`< 50 MB`**） | 最小化到托盘后调用 `main_window.destroy()` **彻底销毁 WebView2 进程树**，仅留 Rust 音频引擎 + QuickJS + SQLite 后台运行 |
| **前台主界面**（歌单大列表 / 搜索 / 排行榜） | **`95 ~ 135 MB`**（硬红线 **`< 150 MB`**） | Rust 后端（~12 MB）+ QuickJS 音源（~4 MB）+ 精简 WebView2（无 AudioService、无 Node 主进程、无 `userApi` 渲染进程） |
| **前台 AMLL 歌词页（静态封面 + 流体背景 + 逐字歌词）** | **`125 ~ 150 MB`**（力争 **`< 150 MB`**） | 冻结底层主界面 + 滑动窗口预热 + WebView2 关闭透明通道与非必要特性 + Rust 接管音频（省去 WebView AudioContext） |
| **前台 AMLL 歌词页（含 Apple Music 高清 HLS 动态封面）** | **`145 ~ 175 MB`**（尽力压至 **`<= 155 MB`**） | 关闭 HLS Worker + 限制封面视频档位 `<= 720p` + 切歌立即释放 MediaSource |
| **120Hz 歌词页帧率** | **FPS `118 ~ 120`，1% LOW `>= 100 ~ 118`** | WebView2 底层为 Chromium，100% 继承 `amllPerfPatch.ts` + 非透明窗口解锁 DirectFlip |
| **Release 安装包体积** | **`< 18 MB`**（原 Electron ~103 MB） | 复用系统 Edge WebView2 + Rust Release LTO/strip |

---

## 1. 原项目前端耦合点全量审计结果（已逐文件核实）

经逐文件审计 `D:\lx-music-desktop-2.12.2-amll-player`，原项目虽然开启了 `nodeIntegration: true`，但 Node/Electron 调用**高度集中在以下 6 个边界文件**，非常适合低成本平移到 Tauri 2：

| # | 原耦合点文件 | 原实现依赖 | Tauri 2 替换方案 | 改动复杂度 |
|---|---|---|---|---|
| **C1** | `src/common/rendererIpc.ts`（45 行）+ `src/common/ipcNames.ts`（205 行） | `import { ipcRenderer } from 'electron'` | **单文件替换**：`rendererInvoke` → `@tauri-apps/api/core` `invoke('lx_ipc', { channel, payload })`；`rendererSend` → `invoke('lx_ipc_send', ...)`；`rendererOn/Off` → `@tauri-apps/api/event` `listen()` | ⭐ 极低 |
| **C2** | `src/common/utils/electron.ts`（44 行） | `import { shell, clipboard } from 'electron'` | **单文件替换**：`openUrl` → `@tauri-apps/plugin-opener`；`clipboard*` → `@tauri-apps/plugin-clipboard-manager`；`openDirInExplorer` → `invoke('show_item_in_folder', { path })` | ⭐ 极低 |
| **C3** | `src/common/utils/nodejs.ts`（246 行） | `node:fs`, `node:crypto`, `node:zlib`, `node:path`, `node:os`, `node:v8` | **单文件替换**：路径用纯 JS `path` 工具；`toMD5` 用 `crypto-js`；文件读写/目录检测/`.lxmc` gzip 编解码全部转发到 Rust `invoke('fs_*')`；`triggerNodeGc` 改为空操作/调用 Rust `trim_memory` | ⭐⭐ 低 |
| **C4** | `src/renderer/utils/request.js`（347 行） | `needle`, `tunnel`, `zlib.deflateRaw` | **单文件替换底层 `request()`**：转发到 Rust `invoke('http_request', ...)` + `invoke('http_cancel', ...)`（由 Rust `reqwest` 执行，原生支持代理、gzip/deflate、HTTP/2、无 CORS 限制）。**此一处改完，全部 5 大平台 `musicSdk` + `lyricProvider` + `appleMusicArtwork` 全部打通！** | ⭐⭐ 低-中 |
| **C5** | 零散 `musicSdk` 加密与歌词解密：<br>• `src/renderer/utils/musicSdk/wy/utils/crypto.js`（54 行）<br>• `src/common/utils/lyricUtils/kg.js`（74 行）<br>• `tx` QRC 解密（原已走 IPC `handle_tx_decode_lyric`） | Node `crypto`、`zlib.inflate`、C++ `qrc_decode.node` | • `wy/utils/crypto.js`：**必须保持同步签名**！用项目已有的 `crypto-js` 实现 `aes-128-cbc/ecb` + `md5`，并用 15 行纯 JS `BigInt` 实现 1024-bit `RSA_NO_PADDING` 模幂运算 → **`wy/*.js` 调用方一行不改！**<br>• `kg.js` (`decodeKrc`) 与 `tx` (`decode_qrc`)：直接 `invoke('decode_krc')` / `invoke('decode_qrc')` 走纯 Rust 解密（彻底告别 `qrc_decode.node`）！ | ⭐⭐ 低 |
| **C6** | 音频与本地元数据/下载：<br>• `src/renderer/plugins/player/index.ts`（634 行）<br>• `src/renderer/worker/`（`music-metadata`, `downloader.js`, `node-id3`）<br>• `src/renderer/core/windowLifecycle.ts`（`webFrame.clearCache`） | `<audio>` / `AudioContext`、`music-metadata`、Node `http`/`fs`、`webFrame` | • Phase 1 保留 `<audio>` 快速跑通全功能；<br>• **Phase 2 将 `plugins/player/index.ts` 切换为 Rust 原生音频引擎 `lx-audio`（WASAPI）**，同时给 `AmllBackground.vue` 注入 Rust 30Hz 低频能量通道（省掉 WebView `AudioContext` + 解锁托盘毁窗 `15~30 MB` 后台！）；<br>• `music-metadata` / `downloader.js` / `node-id3` 统一迁至 Rust `lofty` + `reqwest` 流式下载；<br>• `windowLifecycle.ts` 去掉 `electron.webFrame` 依赖。 | ⭐⭐⭐ 中 |

> **关键发现**：全项目 `src/renderer/` 中真正需要改写桥接的不到 **10 个文件**，其余 **200+ 个 Vue 组件、Store、路由、主题、多语言、AMLL 歌词引擎全部零重写复用！**

---

## 2. 项目目录架构（`D:\lx-music-tauri2-amll-player`）

```text
D:\lx-music-tauri2-amll-player\
├── TAURI2_RUST_MIGRATION_PLAN.md   # 本迁移计划书
├── package.json                    # 移除 electron/electron-builder/better-sqlite3/needle/tunnel，加入 @tauri-apps/api & cli
├── build-config\
│   └── renderer\                   # 沿用 Webpack 5，仅将 target 改为 'web'（保留 pug/less/svg-sprite/pixi-stub）
├── src\                            # 从原项目复制的前端与公共代码
│   ├── common\                     # 替换 rendererIpc.ts / electron.ts / nodejs.ts / lyricUtils/kg.js
│   ├── lang\                       # 原样复用
│   ├── renderer\                   # 原样复用 95%+（仅适配 request.js / wy crypto / plugins/player / windowLifecycle）
│   ├── renderer-lyric\             # 桌面歌词前端（Phase 3 接入 Tauri 多窗口）
│   └── static\                     # 图标、字体、音效脉冲文件等原样复用
└── src-tauri\                      # 全新纯 Rust + Tauri 2 后端（彻底取代原 src/main/）
    ├── Cargo.toml
    ├── tauri.conf.json             # 窗口配置、WebView2 参数、Bundle 打包配置
    ├── capabilities\               # Tauri 2 细粒度权限声明
    └── src\
        ├── main.rs                 # 应用入口
        ├── lib.rs                  # Tauri Builder、状态管理、命令注册
        ├── ipc_router.rs           # 统一分发原 ipcNames.ts 全部 channel（无缝对接旧前端）
        ├── storage\                # SQLite v3 (rusqlite bundled) + config_v2.json + DATA_KEYS
        ├── http_bridge.rs          # reqwest 连接池代理客户端 + 取消令牌（服务前端 request.js）
        ├── lyric_decode.rs         # 纯 Rust KRC / QRC(3DES+zlib) / KW 歌词解密器
        ├── user_api\               # 嵌入式 QuickJS (rquickjs) 自定义音源沙箱（100% 兼容 userApi v2.0.0）
        ├── audio\                  # Phase 2: 无锁原生音频引擎 (symphonia + rubato + cpal/WASAPI + EQ + 低频能量)
        ├── queue.rs                # Phase 2: Rust 后台播放队列（WebView 销毁后独立切歌与预取下一首 URL）
        ├── download.rs             # Phase 3: Rust 流式下载管理 + lofty 标签/封面/歌词内嵌
        ├── platform\               # Windows 托盘 / 全局热键 / SMTC / Win11 圆角阴影 / 单实例锁
        └── windows.rs              # 主窗创建/托盘销毁与秒开恢复 + 桌面歌词独立透明窗管理
```

---

## 3. 三阶段精确实施路线图

> **执行纪律**：严格按 **Phase 1 → Phase 2 → Phase 3** 顺序执行；每完成一个阶段必须跑通编译与实测验收门槛，确认无回归后再推进下一阶段。

---

### 第一阶段（Phase 1）：Tauri 2 壳子 + 核心 Rust 后端 + 前端无痛启动（先跑通全界面与自定义音源）

**阶段目标**：完成从 Electron 到 Tauri 2 的基础设施切换——前端所有页面、歌单、搜索、自定义音源、AMLL 120Hz 歌词页在 **Tauri 2 + WebView2** 中完整跑起来并可正常播歌（本阶段可暂留前端 `<audio>` 快速验证链路，Phase 2 切换至 Rust 原生音频引擎）。

#### 1.1 初始化 `D:\lx-music-tauri2-amll-player` 与前端构建切换
1. 从 `D:\lx-music-desktop-2.12.2-amll-player` 复制 `src/common`、`src/lang`、`src/renderer`、`src/renderer-lyric`、`src/static`、`build-config/renderer`、`build-config/vue-loader.config.js`、`build-config/utils.js`、`tsconfig.json`、`.eslintrc*` 到 `D:\lx-music-tauri2-amll-player`。
2. 清理 `package.json`：
   - **移除**所有 Electron 与 Node 原生依赖：`electron`, `electron-builder`, `electron-updater`, `electron-log`, `better-sqlite3`, `needle`, `tunnel`, `undici`, `ws`, `bufferutil`, `utf-8-validate`, `font-list`, `music-metadata`, `node-id3`, `node-loader`。
   - **新增**：`@tauri-apps/api` (`^2`), `@tauri-apps/cli` (`^2`), `@tauri-apps/plugin-opener`, `@tauri-apps/plugin-clipboard-manager`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-global-shortcut`, `@tauri-apps/plugin-single-instance`, `buffer`（供旧版 `musicSdk` 代码兼容 `Buffer.from`）。
3. 改造 `build-config/renderer/webpack.config.base.js`：
   - 将 `target: 'electron-renderer'` 改为 **`target: 'web'`**；
   - 删除 `output.library: { type: 'commonjs2' }`；
   - 通过 `webpack.ProvidePlugin({ Buffer: ['buffer', 'Buffer'] })` 注入轻量 `Buffer` 全局兼容；
   - 保留 `pixi-stub.js` 别名、`pug`、`less`、`svg-sprite-loader` 与 `vue-loader` 配置不变；
   - 将 `webpack.config.dev.js` 输出端口设为 `http://localhost:9180` 对接 `tauri.conf.json` 的 `devUrl`，生产构建输出至 `dist-renderer/` 对接 `frontendDist`。
4. 更新 `src/renderer/index.html`：
   - 默认添加 `html.disableTransparent` 与 `win32` class（非透明实色窗口，解锁 Windows 120Hz DirectFlip），启动时由 `main.ts` 异步从 Rust `get_init_state` 拉取初始 `theme` / `os` / `dark` 注入 CSS 变量。

#### 1.2 前端 5 大集中桥接文件改造
1. **`src/common/rendererIpc.ts`**：
   - 将 `rendererInvoke(name, params)` 映射至 `invoke('lx_ipc_invoke', { channel: name, payload: params ?? null })`；
   - 将 `rendererSend(name, params)` 映射至 `invoke('lx_ipc_send', { channel: name, payload: params ?? null })`；
   - 将 `rendererOn(name, listener)` / `rendererOnce` / `rendererOff` 映射至 `@tauri-apps/api/event` 的 `listen(name, e => listener({ event: e, params: e.payload }))`，内部用 `Map<string, Map<Function, UnlistenFn>>` 精准管理解绑，防止监听器泄漏。
   - **特别检查**：若发现某处调用了同步 `rendererSendSync`（Electron 遗留），将其改为异步或从初始化缓存读取（Tauri 2 仅支持异步 IPC）。
2. **`src/common/utils/electron.ts`**：
   - `openUrl` → `@tauri-apps/plugin-opener` `openUrl`；
   - `clipboardWriteText` / `clipboardReadText` → `@tauri-apps/plugin-clipboard-manager`；
   - `openDirInExplorer` → `invoke('show_item_in_folder', { path: dir })`（Rust 调用 `explorer.exe /select,"..."`）。
3. **`src/common/utils/nodejs.ts`**：
   - `joinPath` / `extname` / `basename` / `dirname` 改为纯 JS 跨平台路径函数；
   - `toMD5` 改为 `CryptoJS.MD5(str).toString()`；
   - `checkPath` / `checkAndCreateDir` / `getFileStats` / `createDir` / `removeFile` / `readFile` / `saveStrToFile` / `copyFile` / `moveFile` / `saveLxConfigFile` / `readLxConfigFile` / `gzipData` / `gunzipData` 全部转发到 Rust `fs_*` 命令；
   - `triggerNodeGc` 改为 `void invoke('trim_backend_memory').catch(() => {})`。
4. **`src/renderer/utils/request.js`**：
   - 替换 `needle` + `tunnel` + `zlib.deflateRaw`：
     - 每次请求分配递增 `reqId`，调用 `invoke('http_request', { reqId, url, method, headers, body, form, timeout, proxy })`；
     - `cancelHttp` 调用 `invoke('http_cancel', { reqId })` 触发 Rust 侧 `CancellationToken` 中止请求；
     - 返回结构 100% 保持原 `needle` 兼容格式 `{ statusCode, statusMessage, headers, raw, body }`（自动尝试 `JSON.parse`），确保所有 `musicSdk` 零改动跑通！
5. **加密与歌词解密**：
   - `src/renderer/utils/musicSdk/wy/utils/crypto.js`：用 `crypto-js` 替代 Node `createCipheriv`/`createDecipheriv`/`createHash`，用纯 JS `BigInt` 模幂函数实现 1024-bit `RSA_NO_PADDING`（公钥模数 `n` 与指数 `e = 0x10001` 常量内置，**保持 `weapi / linuxapi / eapi / eapiDecrypt` 100% 同步返回**）；
   - `src/common/utils/lyricUtils/kg.js`：`decodeKrc(data)` 直接 `return invoke('decode_krc', { data })`；
   - 检查全仓库是否还有残余 `require('fs'|'crypto'|'path'|'zlib'|'electron')` 引用并逐一清零（`webpack build` 时 `target: 'web'` 会自动把任何漏网的 Node 模块报成编译错误，天然形成 100% 静态校验！）。

#### 1.3 Rust 核心后端实现（`src-tauri/src/`）
1. **`storage/`（100% 兼容原版 `lx.data.db` v3 与 `config_v2.json`）**：
   - `rusqlite` (`features = ["bundled"]`) 兼容全部 9 张表（精确表结构参考 `D:\lx-music-desktop-2.12.2-amll-player\src\main\worker\dbService\tables.ts`）：`db_info`, `my_list`, `my_list_music_info`, `my_list_music_info_order`, `music_info_other_source`, `lyric`, `music_url`, `download_list`, `dislike_list`；
   - 启用 `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -4000;`；
   - 实现 `ipcNames.ts` 中全部 `player_list_*`, `winMain_*lyric*`, `winMain_*music_url*`, `winMain_*other_source*`, `winMain_get_data / save_data`, `common_get_app_setting / set_app_setting` 指令。
2. **`http_bridge.rs`**：
   - 全局单例 `reqwest::Client`（`rustls-tls`, HTTP/2, 自动 gzip/deflate/brotli 解压，支持动态代理与按 `reqId` 取消）。
3. **`lyric_decode.rs`**：
   - 纯 Rust 实现 `decode_krc`（XOR 16 字节固定密钥 `[0x40,0x47,0x61,0x77,0x5e,0x32,0x74,0x47,0x51,0x36,0x31,0x2d,0xce,0xd2,0x6e,0x69]` + `flate2` zlib + `[language:...]` 翻译/音译提取）；
   - 纯 Rust 实现 `decode_qrc`（QQ 音乐 QRC 标准 3DES 解密 + zlib inflate，对接原 `winMain_handle_tx_decode_lyric`）；
   - 纯 Rust 实现 `decode_kw_lyric`（对接原 `winMain_handle_kw_decode_lyric`）。
4. **`user_api/` —— 嵌入式 QuickJS (`rquickjs`) 自定义音源沙箱（取代 40MB 独立渲染进程！）**：
   - **重要避坑**：`rquickjs` 在 Windows MSVC 下**不要启用 `bindgen` feature**（使用内置预生成绑定，无需安装 LLVM）。
   - 完整实现 `D:\lx-music-desktop-2.12.2-amll-player\src\main\modules\userApi\renderer\preload.js` 暴露的 `globalThis.lx` v2.0.0 全套接口：`EVENT_NAMES`, `version: '2.0.0'`, `env: 'desktop'`, `currentScriptInfo`, `on('request', fn)`, `send('inited'|'updateAlert', data)`, `request(url, opts, cb)`（桥接 Rust `reqwest`）, `utils.crypto.{aesEncrypt, rsaEncrypt, randomBytes, md5}`, `utils.buffer.{from, bufToString}`, `utils.zlib.{inflate, deflate}` + 全局轻量 `Buffer` polyfill；
   - 设内存硬上限 `16 MB` + 请求闲置 30s 自动 `run_gc()`，常态仅 **`3~5 MB`**；
   - 对接 `import_user_api / set_user_api / remove_user_api / get_user_api_list / request_user_api / request_user_api_cancel`。
5. **`tauri.conf.json` 与 WebView2 低内存调优**：
   - `transparent: false`、`decorations: false`（由前端自定义标题栏 + Win11 原生圆角/阴影）；
   - Windows WebView2 `additionalBrowserArguments` 精简非必要后台功能：
     ```text
     --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,TranslateUI --disk-cache-size=52428800 --enable-gpu-rasterization
     ```
     （注意：**严禁加 `--enable-zero-copy`**，之前实测在双显卡笔记本会导致 GPU 私有提交暴涨 200MB！）

#### 阶段 1 验收标准
- `npm run build:renderer`（`target: 'web'`）0 Error 编译通过，无任何残余 Node 模块报错；
- `cargo tauri build`（Release）成功产出可运行程序与 `< 18 MB` 安装包；
- 打开 `dev-data/lx.data.db` 正常展示用户所有歌单、在线搜索、导入并运行现有 `.js` 自定义音源获取播放链接、打开 AMLL 歌词页 120Hz 正常显示逐字歌词 + 中文翻译 + 流体背景 + 动态封面；
- 此时（尚未上 Rust 音频与托盘毁窗）前台主界面内存已可观察到显著下降（较 Electron 少 ~80~120 MB）。

---

### 第二阶段（Phase 2）：Rust 原生音频引擎 + 托盘销毁 WebView2 架构（攻克 `< 30 MB` 后台 & `< 150 MB` 前台核心！）

**阶段目标**：将音频播放、队列控制与后台播放能力彻底下沉到 Rust，**彻底消除 WebView2 的 `AudioService` / `AudioContext` 占用**，并实现 **最小化/关到托盘后完全销毁 WebView2 窗口（后台 `15~30 MB` 不断歌）**！

#### 2.1 `src-tauri/src/audio/` —— 无锁 Rust 原生音频引擎
1. **流式解码管线（3 线程零锁架构）**：
   - **网络流式缓冲层（Tokio）**：支持本地文件与 HTTP/HTTPS 音频流（`reqwest` Range 分片滑窗缓冲，前置上限 **`2 MB`**，随播随释，断流自动带 `Range` 重连，绝不把 40MB FLAC 整首读进内存）；
   - **解码与 DSP 线程**：`symphonia` 解码 MP3/FLAC/AAC/M4A/OGG/WAV/ALAC + `rubato` 高质量重采样 + **10 段 Peaking Biquad 均衡器**（精确复用原 `plugins/player/index.ts` 的 10 个频点 `31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 Hz`, `Q = 1.4`）+ **30Hz 低频能量提取**（与 `AmllBackground.vue` 相同逻辑：256 点 FFT 取低频加权归一化到 `0..0.12`，写入 `AtomicU32`）；
   - **WASAPI 实时输出回调（`cpal`）**：无锁读 `ringbuf` PCM，零分配、平滑增益淡入淡出防切歌爆音，实时累加 `samples_played` 输出亚毫秒级精准播放时钟 `position_ms`。
2. **Rust 侧音频控制命令**：
   - `audio_load(url_or_path, headers)`、`audio_play()`、`audio_pause()`、`audio_stop()`、`audio_seek(sec)`、`audio_set_volume(vol)`、`audio_set_mute(bool)`、`audio_set_rate(rate)`、`audio_set_eq(gains)`、`audio_set_device(device_id, exclusive_mode)`、`audio_get_snapshot()`；
   - 仅当主窗口存在时，通过轻量事件按 `250ms` 推送播放进度与状态变更（`playing/pause/ended/error/buffering`），仅当 `PlayDetail` 展开时以 `30Hz` 推送单个 `f32` 低频音量给 `AmllBackground.vue`。

#### 2.2 前端播放适配层无缝对接（保持所有上层组件零改动）
1. **改造 `src/renderer/plugins/player/index.ts`**：
   - 保持所有对外导出函数签名（`createAudio`, `setResource`, `setPlay`, `setPause`, `setStop`, `getCurrentTime`, `setCurrentTime`, `getDuration`, `setVolume`, `setMute`, `setPlaybackRate`, `onPlaying`, `onPause`, `onEnded`, `onError`, `onTimeupdate`, `setBiquadFilter` 等）**100% 不变**；
   - 底层改为转发至 Rust `audio_*` 命令 + 本地高精度时钟微插值（每 250ms 用 Rust 硬件采样时钟校偏，供 `AmllLyricPlayer.vue` 120Hz rAF 顺滑读取）；
   - **WebView2 内不再创建 `new Audio()` 与 `new AudioContext()`**，直接砍掉 Chromium 侧 `AudioService` 与音频解码器内存（再省 `~20~35 MB` 前台内存！）。
2. **改造 `src/renderer/components/layout/PlayDetail/AmllBackground.vue`**：
   - 不再依赖 Web Audio `getAnalyser()`，改为在 `PlayDetail` 可见且播放中时订阅 Rust 推送的 30Hz `low_freq_volume` 事件，直接喂给 `background.setLowFreqVolume(smoothedVolume)`（且切歌/隐身时立刻取消订阅，零后台开销）。

#### 2.3 `src-tauri/src/queue.rs` + `windows.rs` —— 后台自主切歌与“托盘销毁 WebView2”机制
这是达成 **后台 `< 30 MB` 且不断歌** 的核心架构：
1. **Rust 维护轻量播放队列镜像（`PlayQueueState`）**：
   - 前端每次选歌/改列表/改播放模式（列表循环/随机/单曲循环/顺序）时，将轻量队列元数据（仅 `{ id, name, singer, source, meta, picUrl }`）同步到 Rust；
   - 当主窗口存在时，正常同步驱动前后状态；
   - **当主窗口最小化或关闭到托盘时**：
     - 延迟 5 秒后（防用户误触立刻恢复），Rust 调用 **`main_window.destroy()`** 彻底关闭并释放整个 WebView2 进程树（renderer + GPU + network utility 全部归零！）；
     - 同步调用 `storage.shrink_memory()` 与 `user_api.run_gc()`；
     - **后台播放不断链**：歌曲播完触发 `AudioEvent::Ended` → Rust `queue.rs` 自动按播放模式算出下一首 → 先查 `music_url` 缓存，未命中则直接调用 Rust 内的 `user_api`（QuickJS）获取播放 URL → 交给 `lx-audio` 无缝开播 → 同步更新 **Windows SMTC**（曲名/歌手/封面）与系统托盘提示！
   - **当用户点击托盘图标 / 任务栏 / 全局快捷键唤起窗口时**：
     - Rust 在 `~0.3~0.5s` 内重新创建主 WebView2 窗口；
     - 前端启动初始化时调用 `invoke('player_get_full_state')` 直接接管当前正在播放的歌曲、精确进度、队列位置与歌词状态，**音乐一毫秒都不中断**！

#### 2.4 Windows 后台系统集成（`src-tauri/src/platform/`）
- **系统托盘**（Tauri 2 内置 `tray-icon`）：左键唤起/隐藏，右键菜单（显示窗口、播放/暂停、上一首、下一首、退出）；
- **Windows SMTC**（`souvlaki` 或 `windows` crate）：支持 Win11 媒体控制中心、键盘多媒体键与蓝牙耳机切歌；
- **全局快捷键**（`tauri-plugin-global-shortcut`）：映射原 `hotKey` 配置；
- **单实例锁**（`tauri-plugin-single-instance`）：重复打开 exe 时自动唤醒已有实例窗口或处理 `lxmusic://` deeplink。

#### 阶段 2 验收标准（关键性能大考）
- **后台内存实测（Release 版，最小化到托盘 10 秒后，任务管理器检查整个进程树）**：
  - 所有 `msedgewebview2.exe` 子进程已完全消失；
  - Rust 主进程私有工作集 **`15 ~ 30 MB`（严格 `< 50 MB`）**；
  - 后台连续自动切歌 3 首（含需要重新调 QuickJS 自定义音源获取 URL 的曲目）、系统媒体键暂停/下一首、全局快捷键均 100% 正常，内存不膨胀。
- **托盘唤醒恢复验收**：
  - 点击托盘 `< 0.6s` 恢复主窗口，歌名/进度条/AMLL 歌词立刻无缝对齐当前播放位置，声音零卡顿零中断。
- **前台内存与 120Hz 帧率验收（Release 版，关闭 DevTools）**：
  - 前台主界面（2000 首歌单）：总进程树工作集 **`<= 135 MB`（严格 `< 150 MB`）**；
  - 前台 AMLL 歌词页（静态封面 + 流体背景 + 逐字歌词）：总进程树工作集 **`<= 150 MB`**，**FPS `118~120` / 1% LOW `>= 105`**；
  - 前台 AMLL 歌词页（含高清 HLS 动态封面）：总进程树工作集尽量控制在 **`<= 165 MB`**（并核查关闭动态封面后内存立刻回落），**1% LOW `>= 100`**。

---

### 第三阶段（Phase 3）：全功能补齐、深度内存压榨与正式版发布

**阶段目标**：补齐原 Electron 版剩余外围功能（桌面歌词、下载、本地扫描、高级设置、数据迁移），并做长稳压测与安装包交付。

#### 3.1 独立透明桌面歌词窗口（`winLyric`）
- 复用原 `src/renderer-lyric` 前端（同样将 Webpack target 改为 `'web'`）；
- 通过 Tauri 2 多窗口按需创建无边框透明置顶窗口（仅当用户开启桌面歌词时创建，关闭时 `destroy()` 释放）；
- Rust 侧实现 `set_ignore_mouse_events`（鼠标穿透锁定）、位置/尺寸记忆与跨窗歌词进度事件广播（取代原 Electron `MessageChannel`）。

#### 3.2 Rust 原生下载管理与本地音乐元数据（替代原 `renderer/worker`）
- **`src-tauri/src/download.rs`**：用 Rust `reqwest` 流式分片下载取代原 Node `downloader.js`，并发限流（默认 3 路）、断点续传、实时推送进度并写入 `download_list` 表；
- **本地音乐扫描与标签内嵌**：用纯 Rust **`lofty`** crate 取代 `music-metadata` 与 `node-id3`（扫描本地文件夹、读取/写入 FLAC/MP3/M4A 封面与歌词标签，速度提升 5~10 倍且零内存暴涨）。

#### 3.3 生态功能补齐与细节打磨
- 补齐字体列表获取（Rust 调 Windows `DirectWrite` / `font-kit` 枚举系统字体名列表，取代 `font-list` 包，对接 `common_get_system_fonts`）；
- 补齐系统主题跟随（深/浅色自动切换与 Win11 窗口圆角/背景色同步）、歌词偏移编辑写回、自定义封面源、导入原版 `%AppData%\lx-music-desktop\LxDatas\` 一键迁移引导；
- 补齐设置页新增开关：**WASAPI 独占模式**、**最小化到托盘后销毁界面以极致省内存**（默认开启）。

#### 3.4 极致前台压榨与长稳防泄漏压测
- 针对 WebView2 前台歌词页做最终内存审计（对照 150 MB 目标）：
  - 核查动态封面 `AppleMusicCover.vue` 在 WebView2 中 `capLevelToPlayerSize: true` 与最大分辨率限制（如不超过显示尺寸 2 倍，避免拉取超清 2K 流把 WebView2 GPU 缓冲撑大 40MB）；
  - 核查 `AmllLyricPlayer.vue` 离开歌词页时是否彻底 `dispose()`，切换歌单页时封面缩略图 LRU 是否生效；
  - 连续播放/切歌 **30 首** + 反复开关歌词页 **15 次** + 反复托盘销毁/唤醒 **10 次**，验证内存曲线平稳回归基线无泄漏。

#### 3.5 Release 安装包与便携版构建
- `src-tauri/Cargo.toml` 启用 `[profile.release] lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `opt-level = 3`；
- `cargo tauri build` 输出 NSIS 安装包（`x64-setup.exe`）与免安装便携版，总安装包体积 **`< 18 MB`**。

---

## 4. 给执行 AI 的 6 条关键避坑提醒

1. **绝不要把 Webpack 5 强行改成 Vite**：沿用原项目 Webpack 5 仅切 `target: 'web'`，可以 100% 零摩擦保留全部 Pug 模板、Less CSS Modules、SVG Sprite 和 Vue 3 组件，省下至少 3 天无意义排障。
2. **网易云 `wy/utils/crypto.js` 保持同步函数**：用 `crypto-js` + 15 行 `BigInt` 模幂实现 `RSA_NO_PADDING`，绝不要把它改成 `async`（否则会连锁破坏 `wy/*.js` 十几个调用点）。
3. **`rquickjs` 在 Windows MSVC 下禁止开启 `bindgen`**：使用 crate 内置预生成绑定，确保只需 MSVC `cl.exe` 即可编过，不依赖 LLVM/libclang。
4. **严禁给 WebView2 传入 `--enable-zero-copy`**：在 Intel + NVIDIA 混合显卡笔记本上会导致 GPU 进程私有提交暴涨 200+ MB；同时保持 `transparent: false` 确保 120Hz DirectFlip 硬件独立翻转不抖动。
5. **托盘销毁窗口后，注意避免向已销毁窗口发事件导致日志刷屏/错误**：Rust 推送进度和 30Hz 低频能量前先检查 `app.get_webview_window("main").is_some()`，窗口销毁后音频线程零 IPC 零事件发送。
6. **每完成一个 Phase 必须输出实测数据**：执行 AI 在每个阶段结束时必须给出 ① 编译与测试通过记录；② Release 模式下关闭 DevTools 的任务管理器**全进程树内存总和（前台主页 / 前台歌词页 / 后台托盘）**；③ 120Hz `FpsMonitor` 实测 `FPS` 与 `LOW FPS`。
