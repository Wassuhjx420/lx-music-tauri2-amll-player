# lx-music-tauri2-amll-player

基于 **Tauri 2 + Rust 后端 + 复用现有 Vue 3 / AMLL 120Hz 前端** 的独立优化分支项目，与原 Electron 版本彻底隔离。

## 核心目标
- **100% 保留原有视觉与动效**：直接复用 Vue 3 全部界面、AMLL 120Hz 歌词引擎（含 `amllPerfPatch.ts` 滑动窗口优化）、流体背景与高清动态封面，零 UI 重写
- **后台托盘听歌 `< 50 MB`（目标 `15 ~ 30 MB`）**：Rust 原生音频引擎（WASAPI）+ QuickJS 自定义音源 + 最小化销毁 WebView2 窗口，后台不断歌、自动切歌、SMTC/热键完整可用
- **前台内存压至 `< 150 MB` 区间**：去除 Electron Node 主进程、`userApi` 独立隐藏浏览器进程与 WebView AudioService
- **极致体量**：Release 安装包目标 `< 18 MB`（原 Electron ~103 MB）

## 当前进度（WIP · Phase 1–2 已就绪，Phase 3 开发中）
- **已完成**：
  - Tauri 2 + WebView2 宿主壳子及前端桥接（IPC / HTTP / 加解密 / SQLite 存储兼容）
  - 嵌入式 QuickJS（`rquickjs`）自定义音源沙箱
  - Rust 原生流式音频引擎（`symphonia` + Windows Media Foundation 回退 + `rubato` 重采样 + 10 段 EQ / 变速不变调 / CPAL WASAPI 输出 + 分片预取代理）
  - AMLL 歌词详情页（静态/动态流体背景、动态封面、点击歌词跳转、右键菜单等）与托盘/SMTC/热键联动
- **待完成（Phase 3）**：
  - Rust 原生流式下载器（`download.rs`）与 `lofty` 音频标签/封面/歌词内嵌（当前下载入口仍处于 Phase 3 占位状态）
  - 独立透明桌面歌词窗口（`winLyric`）
  - 局域网同步 / OpenAPI / 缓存清理等外围能力收尾，以及最终 Release 内存与体积验收

## 开发预览与启动
```bash
npm install
npm run dev
```

## 开发与预览规范（强制）
- **日常修改只在 Dev 预览页验证**：在项目根目录运行 `npm run dev`，所有界面、样式、逻辑与性能修改直接在 `LX Music [Dev Preview]` 预览窗口中实时调试生效（支持 Webpack HMR 热更新）。
- **禁止每次修改都打包安装包**：日常迭代**严禁运行 `npm run build` / `tauri build`**；**仅当用户明确下达打包安装包指令时**，才执行安装包构建命令。

## 三阶段完整实施计划
请直接阅读并按 [TAURI2_RUST_MIGRATION_PLAN.md](./TAURI2_RUST_MIGRATION_PLAN.md) 分阶段推进。
