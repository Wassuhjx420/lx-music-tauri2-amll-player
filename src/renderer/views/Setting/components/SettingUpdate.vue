<template lang="pug">
dt#update {{ $t('setting__update') }}
dd
  .gap-top
    base-checkbox(id="setting__update_showChangeLog" :model-value="appSetting['common.showChangeLog']" :label="$t('setting__update_show_change_log')" @update:model-value="updateSetting({'common.showChangeLog': $event})")
  .gap-top
    .gap-top
      .p.small(@click="handleOpenDevTools") {{ $t('setting__update_current_label') }}{{ versionInfo.version }}
      .p.small(v-if="commit_id")
        | {{ $t('setting__update_commit_id') }}
        span.select {{ commit_id }}
      .p.small(v-if="commit_date") {{ $t('setting__update_commit_date') }}{{ commit_date }}

    .p.small.gap-top
      | {{ $t('setting__update_latest_label') }}{{ versionInfo.newVersion && versionInfo.newVersion.version != '0.0.0' ? versionInfo.newVersion.version : $t('setting__update_unknown') }}
    .p.small(v-if="downloadProgress" style="line-height: 1.5;")
      | {{ $t('setting__update_downloading') }}
      br
      | {{ $t('setting__update_progress') }}{{ downloadProgress }}
    template(v-if="versionInfo.newVersion")
      .p(v-if="versionInfo.isLatest")
        span {{ $t('setting__update_latest') }}
      .p(v-else-if="versionInfo.isUnknown")
        span {{ $t('setting__update_unknown_tip') }}
      .p(v-else-if="versionInfo.status != 'downloading'")
        span {{ $t('setting__update_new_version') }}
    .p.small(v-else-if="versionInfo.status =='checking'") {{ $t('setting__update_checking') }}
dd
  h3#update_changelog {{ appUpdateLog.title }}
  div(:class="$style.changelogCard")
    .p.small(:class="$style.subtitle") {{ appUpdateLog.subtitle }}
    div(:class="$style.changeList")
      div(v-for="(item, index) in appUpdateLog.changes" :key="index" :class="$style.changeItem")
        h4(:class="$style.itemHeader")
          span(:class="$style.itemBadge") {{ index + 1 }}
          span {{ item.title }}
        p(:class="$style.itemDesc") {{ item.desc }}
    .gap-top
      base-btn(min @click="isShowChangeLog = true") 查看更新弹窗
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { versionInfo, isShowChangeLog } from '@renderer/store'
import { dateFormat, sizeFormate } from '@common/utils/common'
import { openDevTools } from '@renderer/utils/ipc'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { appUpdateLog } from '@renderer/utils/updateLog'

export default {
  name: 'SettingUpdate',
  setup() {
    let lastClickTime = 0
    let clickNum = 0
    const commit_id = COMMIT_ID
    const commit_date = dateFormat(COMMIT_DATE)

    const t = useI18n()

    const handleOpenDevTools = () => {
      if (window.performance.now() - lastClickTime > 1000) {
        if (clickNum > 0) clickNum = 0
      } else {
        if (clickNum > 4) {
          openDevTools()
          clickNum = 0
          return
        }
      }
      clickNum++
      lastClickTime = window.performance.now()
    }

    const downloadProgress = computed(() => {
      return versionInfo.status == 'downloading'
        ? versionInfo.downloadProgress
          ? `${versionInfo.downloadProgress.percent.toFixed(2)}% - ${sizeFormate(versionInfo.downloadProgress.transferred)}/${sizeFormate(versionInfo.downloadProgress.total)} - ${sizeFormate(versionInfo.downloadProgress.bytesPerSecond)}/s`
          : t('setting__update_init')
        : ''
    })

    return {
      versionInfo,
      downloadProgress,
      handleOpenDevTools,
      appSetting,
      updateSetting,
      commit_id,
      commit_date,
      appUpdateLog,
      isShowChangeLog,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.changelogCard {
  max-width: 680px;
  background-color: var(--color-primary-light-900-alpha-200, rgba(255, 255, 255, 0.03));
  border-radius: 6px;
  padding: 16px 18px;
  border: 1px solid var(--color-primary-light-100-alpha-300, rgba(0, 0, 0, 0.08));
}

.subtitle {
  color: var(--color-font-label);
  margin-bottom: 12px;
}

.changeList {
  display: flex;
  flex-flow: column nowrap;
  gap: 12px;
}

.changeItem {
  border-left: 3px solid var(--color-primary);
  padding: 6px 12px;
  background-color: var(--color-primary-light-900-alpha-300, rgba(0, 0, 0, 0.02));
  border-radius: 0 4px 4px 0;
}

.itemHeader {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  font-weight: 600;
  color: var(--color-font);
  line-height: 1.4;
  margin-bottom: 4px;
}

.itemBadge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  font-size: 10px;
  font-weight: bold;
  background-color: var(--color-primary);
  color: var(--color-primary-font);
  line-height: 1;
  flex-shrink: 0;
}

.itemDesc {
  font-size: 12px;
  line-height: 1.6;
  color: var(--color-font);
  opacity: 0.88;
  margin: 0;
  text-align: justify;
}
</style>
