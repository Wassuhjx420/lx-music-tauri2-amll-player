<template>
  <div>
    <SettingSection>
      <SettingRow
        :label="$t('setting__sync_enable')"
        :tip="$t('setting__sync_tip')"
      >
        <base-switch
          id="setting_sync_enable"
          :model-value="appSetting['sync.enable']"
          @update:model-value="updateSetting({ 'sync.enable': $event })"
        />
      </SettingRow>
      <SettingRow id="sync_mode" :label="$t('setting__sync_mode')" :disabled="sync.enable">
        <base-segmented
          :model-value="appSetting['sync.mode']"
          :list="syncModes"
          :disabled="sync.enable"
          @update:model-value="updateSetting({ 'sync.mode': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SyncClient v-if="sync.mode == 'client'" />
    <SyncServer v-else />
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { sync } from '@renderer/store'
import { openUrl } from '@common/utils/electron'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import SyncServer from './SyncServer.vue'
import SyncClient from './SyncClient.vue'
import SettingSection from '../shared/SettingSection.vue'
import SettingRow from '../shared/SettingRow.vue'

export default {
  name: 'SettingSync',
  components: {
    SyncServer,
    SyncClient,
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()
    const syncModes = computed(() => [
      { id: 'server', label: t('setting__sync_mode_server') },
      { id: 'client', label: t('setting__sync_mode_client') },
    ])

    return {
      appSetting,
      updateSetting,
      sync,
      openUrl,
      syncModes,
    }
  },
}
</script>
