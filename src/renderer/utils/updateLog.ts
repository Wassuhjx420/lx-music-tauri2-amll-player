export interface UpdateChangeItem {
  title: string
  desc: string
}

export interface VersionUpdateLog {
  version: string
  prevVersion: string
  date: string
  title: string
  subtitle: string
  changes: UpdateChangeItem[]
}

export const appUpdateLog: VersionUpdateLog = {
  version: '1.2.2',
  prevVersion: '1.2.1',
  date: '2026-12-02',
  title: 'v1.2.2 版本更新内容',
  subtitle: '距离上一个版本（v1.2.1）的主要变动',
  changes: [
    {
      title: '后台播放极简休眠与零卡顿分层唤醒',
      desc: '最小化或隐藏至托盘 5 秒后自动卸载主内容路由树、关闭残余浮层与帧率浮窗并深度清理图片纹理与代理连接缓存，仅保留音频播放、切歌、热键与桌面/状态栏歌词核心管线；重新打开窗口时轻量外壳第 0 帧瞬时渲染、次帧顺滑恢复页面（详情页遮挡态延迟至退出后再重建）。',
    },
    {
      title: '曲库、歌词与音频管线深度内存优化',
      desc: 'Worker 侧歌单引入单席 LRU 缓存并联动内存收缩释放，渲染进程按生命周期裁剪非活跃歌单缓存；未修改的曲目去除冗余原始歌词双份驻留并移除切歌后台多源自动预取（完整保留用户手动选源与编辑过的歌词修改）；WebAudio DSP 处理图改为按需懒初始化，主进程将 sync 与 openApi 拆分为按需动态分包并在启动 12 秒后执行一次内存收缩。',
    },
    {
      title: '全屏切换报错与播放详情页交互修复',
      desc: '彻底修复窗口最大化状态下切换全屏并退出时触发的 ResizeObserver 循环未捕获报错；修复播放详情页控制按钮无法点击与英文歌词行被遮挡的问题；同时优化打开歌词详情页与切歌响应，减小切歌卡顿。',
    },
    {
      title: '交互细节与图标统一',
      desc: '完全去除列表/卡片等悬浮交互动画；统一后台托盘图标与桌面快捷方式图标样式一致。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
