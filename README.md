# lx-music-tauri2-amll-player

基于 **Tauri 2 + Rust 原生后端 + Vue 3 / AMLL 120Hz 前端（YesPlayMusic v3.0 视觉与动效重构）** 的 Windows 桌面音乐播放器。

## 核心特性
- **原生 Rust 后端（`src-tauri/`）**：
  - 无锁流式音频引擎（`symphonia` + Windows Media Foundation 回退 + `rubato` 重采样 + 10 段 EQ / 变速 + CPAL WASAPI 共享/独占输出 + 分片预取代理）
  - 嵌入式 QuickJS（`rquickjs`）自定义音源沙箱与 SQLite v3 存储兼容
  - 原生流式下载器（`download.rs`）与 `lofty` 本地音频元数据/标签/封面处理（`local_meta.rs`）
  - 托盘销毁 WebView2 后台极低内存播放、Windows SMTC、任务栏缩略图控制按钮、全局热键与系统主题跟随
- **前端与 AMLL 120Hz 歌词体验（`src/renderer/`）**：
  - YesPlayMusic v3.0 风格界面与四分类音乐库（歌曲 / 专辑 / 歌单 / 艺人，支持列表 / 唱片架 / CoverFlow 三视图）
  - AMLL `0.7.2` 逐字歌词引擎 + 滑动窗口性能补丁（`amllPerfPatch.ts`）+ 动态流体 / 钛金属流沙 / 静态三模式背景 + Apple Music HLS 动态封面

## 开发启动
```powershell
npm install
npm run dev
```

- 日常修改全部在 `npm run dev` 的 `LX Music [Dev Preview]` 窗口验证（支持 Webpack HMR）。
- 非明确要求打包时，不要执行 `npm run build` / `npx tauri build`。

## 开发者与 AI 文档入口
- 协作准则与校验命令：[AGENTS.md](./AGENTS.md)
- 当前进度与待办：[docs/CURRENT_STATE.md](./docs/CURRENT_STATE.md)
- 前后端模块地图：[docs/ARCHITECTURE.md](./docs/ARCHITECTURE.md)
- 专项避坑指南：[docs/PITFALLS.md](./docs/PITFALLS.md)
