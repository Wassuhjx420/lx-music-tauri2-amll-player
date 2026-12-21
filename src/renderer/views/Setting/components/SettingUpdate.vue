<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__update_show_change_log')">
        <base-switch
          id="setting__update_showChangeLog"
          :model-value="appSetting['common.showChangeLog']"
          @update:model-value="updateSetting({ 'common.showChangeLog': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__update_current_label')">
        <span :class="$style.metaText" @click="handleOpenDevTools">{{ versionInfo.version }}</span>
      </SettingRow>
      <SettingRow v-if="commit_id" :label="$t('setting__update_commit_id')">
        <span class="select" :class="$style.metaText">{{ commit_id }}</span>
      </SettingRow>
      <SettingRow v-if="commit_date" :label="$t('setting__update_commit_date')">
        <span :class="$style.metaText">{{ commit_date }}</span>
      </SettingRow>
      <SettingRow :label="$t('setting__update_latest_label')">
        <span :class="$style.metaText">
          {{ versionInfo.newVersion && versionInfo.newVersion.version != '0.0.0' ? versionInfo.newVersion.version : $t('setting__update_unknown') }}
        </span>
      </SettingRow>
      <SettingRow v-if="downloadProgress" :label="$t('setting__update_downloading')" :description="downloadProgress" />
      <SettingRow v-if="versionInfo.newVersion" :label="statusLabel" />
      <SettingRow v-else-if="versionInfo.status == 'checking'" :label="$t('setting__update_checking')" />
    </SettingSection>

    <SettingSection id="update_changelog" :title="appUpdateLog.title" padded>
      <template #actions>
        <base-btn min @click="isShowChangeLog = true">查看更新弹窗</base-btn>
      </template>
      <div :class="$style.changelogCard">
        <div :class="$style.subtitle">{{ appUpdateLog.subtitle }}</div>
        <div :class="$style.changeList">
          <div v-for="(item, index) in appUpdateLog.changes" :key="index" :class="$style.changeItem">
            <h4 :class="$style.itemHeader">
              <span :class="$style.itemBadge">{{ index + 1 }}</span>
              <span>{{ item.title }}</span>
            </h4>
            <p :class="$style.itemDesc">{{ item.desc }}</p>
          </div>
        </div>
      </div>
    </SettingSection>
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { versionInfo, isShowChangeLog } from '@renderer/store'
import { dateFormat, sizeFormate } from '@common/utils/common'
import { openDevTools } from '@renderer/utils/ipc'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { appUpdateLog } from '@renderer/utils/updateLog'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingUpdate',
  components: {
    SettingSection,
    SettingRow,
  },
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

    const statusLabel = computed(() => {
      if (!versionInfo.newVersion) return ''
      if (versionInfo.isLatest) return t('setting__update_latest')
      if (versionInfo.isUnknown) return t('setting__update_unknown_tip')
      if (versionInfo.status != 'downloading') return t('setting__update_new_version')
      return ''
    })

    return {
      versionInfo,
      downloadProgress,
      statusLabel,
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

.metaText {
  font-size: 13px;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}

.changelogCard {
  max-width: 100%;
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
