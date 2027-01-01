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
  version: '3.1.0',
  prevVersion: '3.0.0',
  date: '2027-01-01',
  title: 'v3.1.0 版本更新内容',
  subtitle: 'AutoMix 3.1 深度听感升级（分阶段交接、动态人声让位、和声移调桥与尾奏无接缝循环延展）',
  changes: [
    {
      title: '更精细的音乐时间特征与局部和声规划（Analyzer v7）',
      desc: '在 48 秒有界窗口内新增逐小节和声（bar_chromas）、10 Hz 鼓/低频/人声活动度曲线、原采样率多声道低频响度、乐句边界与尾奏安全器乐循环单元检测，并采用局部重叠节拍锁消除曲首/曲尾微弱速度漂移。',
    },
    {
      title: '分阶段交接曲线、2.5 kHz 动态人声让位与 B 侧空间入场',
      desc: '新增 Balanced / DrumFirst / BassLast / AmbientBed 四档交接时间轴，按活动度自动选拍换低音并补偿偏心低频能量；B 开唱时动态压低 A 的 2.5 kHz 人声区，并赋予 B 独立“远处→清晰”空间入场床（接管前收干）与低频电平校准。',
    },
    {
      title: '±1 半音保共振峰和声移调桥与 A 尾奏无接缝循环延展',
      desc: '基于 signalsmith-stretch 新增每 Deck 独立保共振峰移调，相邻半音冲突曲目自动移调入轨并在 B 人声前平滑回正；短尾奏或硬收尾曲目支持 Pre-Roll 等周期无接缝循环延展（1–2 次）与取消平滑退出拼接。',
    },
    {
      title: 'DJ 模式 Beat-Locked 节奏滚奏与全链路稳定性验证',
      desc: 'DJ 模式硬收尾高鼓密度无人声尾段新增零分配 1/2→1/4 拍节奏滚奏（严格保护前置半拍捕获区人声）；全链路保持严格 Deck 线性叠加与实时 RG 低频校准同步，Rust 单元测试扩充至 402 项全通过。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
