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
  version: '2.1.0',
  prevVersion: '2.0.1',
  date: '2026-12-28',
  title: 'v2.1.0 版本更新内容',
  subtitle: '120Hz 动效与抗抖动全面统一、AMLL 与 Rust 引擎深度加固、历史债务清理',
  changes: [
    {
      title: '全局 120Hz 动效手感与抗抖动统一',
      desc: '修复侧边栏导航、歌单/专辑/歌手封面在缩放还原瞬间的位移抖动，对齐 YesPlayMusic 原版 220ms 舒缓按压与弹簧回弹手感；播放/暂停及循环图标升级为常驻双槽 180ms 交叉缩放淡入淡出，并清除弹窗/下拉菜单中导致文字发虚的缩放动效。',
    },
    {
      title: 'AMLL 歌词渲染与缓存稳定性修复',
      desc: '修复重叠重渲染暂停导致 120Hz 歌词循环意外停止、窗口恢复容器 0×0 卡死及纯 TTML 无时间轴空白问题；支持 lxlrc 解析失败自动回退 lrc；为头像缓存、评论缓存与元数据负缓存补充上限与深睡清理策略。',
    },
    {
      title: 'Rust 后端边界加固与自动化测试扩容',
      desc: '为音频 DSP/引擎补充非有限值与异常参数防护，扩展 HTTP 请求取消覆盖至响应体读取，优化播放队列锁粒度与时长运算防溢出；Rust 单元测试由 35 项扩充至 79 项，并新增前端纯逻辑单测。',
    },
    {
      title: '遗留模板现代化与设置项清理',
      desc: '将剩余 10 个旧 Pug 模板全部等价迁移为标准 HTML 模板，彻底清理未引用的旧设置/主题/桌面歌词死代码与无效开关，并接通搜索页自动聚焦设置。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
