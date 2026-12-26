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
  version: '2.0.1',
  prevVersion: '2.0.0',
  date: '2026-12-26',
  title: 'v2.0.1 版本更新内容',
  subtitle: '歌词匹配与翻译、信息源统一、评论与音量体验优化',
  changes: [
    {
      title: '歌词优先级与跨源借翻译重构',
      desc: '改为按质量分级匹配（逐字优先于逐行，同级按源优先级），并重写跨源翻译对齐引擎（支持全局时间偏移校正与单调时间轴匹配、内联翻译识别）；关闭“自动匹配翻译”后可立即隐藏借来的翻译，不再残留。',
    },
    {
      title: '专辑、歌手与评论信息源统一',
      desc: '全局统一为网易云优先、QQ音乐兜底的单主线解析，并支持本地歌曲跳转专辑/歌手页与拉取高清头像；评论区支持顶部快捷切换来源及多版本候选回退，减少误判“暂无评论”。',
    },
    {
      title: 'QQ音乐接口与评论区体验修复',
      desc: '修复 QQ音乐搜索、歌词签名失败及最新评论不显示图片的问题，新增评论图片点击放大预览（背景柔和失焦）；修复网易云最新评论点击跳转末页加载失败的问题；全局统一“QQ音乐”命名及网易、QQ、酷狗、酷我顺序。',
    },
    {
      title: '心理声学音量曲线与界面清理',
      desc: '音频引擎切换为平方对数音量曲线（满音量无损直出，常用中低音量段调节更顺手），鼠标滚轮单格步进调为 3%；清理设置页中已失效或与新架构冲突的旧选项，并去掉播放页/评论页按钮多余白边。',
    },
  ],
}

export const appUpdateLogText = appUpdateLog.changes
  .map((c, i) => `${i + 1}. 【${c.title}】\n${c.desc}`)
  .join('\n\n')
