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
  version: '3.0.0',
  prevVersion: '2.2.0',
  date: '2026-12-31',
  title: 'v3.0.0 版本更新内容',
  subtitle: 'AutoMix 智能无感混音引擎 3.0（节拍/调性/人声感知规划、专业级 DSP 融合与跨交接独立尾音）',
  changes: [
    {
      title: 'AutoMix 智能无缝混音引擎（Auto / DJ / Smooth）',
      desc: '新增本地多声道有界音频分析（BPM、拍点、Camelot 调性、10 Hz 绝对能量包络与结尾形态分类）及智能混音规划器，支持自动对拍低频交换、滤波扫频、空间混响/回声与平滑能量淡化，并默认跳过同专辑连续曲目以保护概念专辑连贯性。',
    },
    {
      title: '更长更自然的乐句融合与跨交接独立尾音',
      desc: '重塑五套 DSP 融合曲线，消除低频塌陷与中频空洞，延长上一首歌的干声共存与自然保尾，新增独立 FX 跨 MixEnd 尾音通道让混响/回声余韵自然叠在新歌上衰减，并采用 dB 域平滑曲线释放电平匹配与 signalsmith-stretch 变速平滑回正。',
    },
    {
      title: '歌词人声避让与异步实时计划修订',
      desc: '精准解析 TTML、逐字 LXLRC 与带 [offset:] 的 LRC 人声区间，自动避让双人声冲突；下一首网络歌词延迟到达时实时通过 IPC 修订预加载计划，分析迟到或冲突过大时自动重规划或优雅回退 Gapless。',
    },
    {
      title: '实时音频回调零锁零分配与全链路竞态加固',
      desc: '重构边界与事件 SPSC 消费通道确保硬件音频回调零阻塞锁与零堆分配，完善取消预加载、暂停意图、非连续 epoch 换曲、窗口托盘唤醒倍速恢复及实时 ReplayGain 联动重标定；自动化测试扩充至 Rust 303 项 + 前端 180 项。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
