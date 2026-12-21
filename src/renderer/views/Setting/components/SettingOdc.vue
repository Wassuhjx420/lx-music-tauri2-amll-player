<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__odc_clear_search_input')">
        <base-switch
          id="setting_odc_isAutoClearSearchInput"
          :model-value="appSetting['odc.isAutoClearSearchInput']"
          @update:model-value="updateSetting({ 'odc.isAutoClearSearchInput': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__odc_clear_search_list')">
        <base-switch
          id="setting_odc_isAutoClearSearchList"
          :model-value="appSetting['odc.isAutoClearSearchList']"
          @update:model-value="updateSetting({ 'odc.isAutoClearSearchList': $event })"
        />
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { appSetting, updateSetting } from '@renderer/store/setting'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingOdc',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    return {
      appSetting,
      updateSetting,
    }
  },
}
</script>
