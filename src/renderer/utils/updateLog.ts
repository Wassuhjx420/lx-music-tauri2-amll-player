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
  version: '2.2.0',
  prevVersion: '2.1.0',
  date: '2026-12-29',
  title: 'v2.2.0 版本更新内容',
  subtitle: 'Rust 音频引擎 2.0（无缝播放、ReplayGain 响度均衡、本地目录实时增量监控）与全仓稳定性加固',
  changes: [
    {
      title: '真正无缝播放（Gapless Playback）',
      desc: '音频引擎新增曲尾预解码与采样级无缝衔接，曲目边界零停顿零重启；支持热拔出输出设备自动退避重建、切输出采样率无缝回溯播放位置不丢缓冲，以及完整覆盖变速变调的 WSOLA 速率区间。',
    },
    {
      title: 'ReplayGain 响度均衡与透明软限幅',
      desc: '基于 lofty 自动读取 Vorbis/FLAC/ID3/MP4/APE 的 ReplayGain 与 Opus R128 标签，支持关闭/单曲/专辑模式与 ±6 dB 预增益调节，并内置 0.98 软拐点防削波限幅与平滑增益过渡。',
    },
    {
      title: '本地音乐库实时监控与 SQLite 增量索引',
      desc: '接入 Rust notify 目录实时监听与 SQLite 增量索引，按文件修改时间与体积跳过未变曲目，支持 600ms 批量防抖与启动离线对账；可在播放设置页直接管理监控目录与一键增量扫描。',
    },
    {
      title: '歌词、下载器与跨源元数据稳定性全面修复',
      desc: '修复切歌时歌词源选择与偏移防抖串写、TTML 逐段翻译提取中断与罗马音残留、删单条下载误停其余任务、跨音质断点续传冲突、封面 MIME 魔数嗅探及元数据单飞去重与 3 分钟负缓存；自动化测试扩充至 Rust 146 项 + 前端 45 项。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
