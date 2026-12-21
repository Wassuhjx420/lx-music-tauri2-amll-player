<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__search_hot')">
        <base-switch
          id="setting_search_showHot_enable"
          :model-value="appSetting['search.isShowHotSearch']"
          @update:model-value="updateSetting({ 'search.isShowHotSearch': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__search_history')">
        <base-switch
          id="setting_search_showHistory_enable"
          :model-value="appSetting['search.isShowHistorySearch']"
          @update:model-value="updateSetting({ 'search.isShowHistorySearch': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__search_focus_search_box')">
        <base-switch
          id="setting_search_focusSearchBox_enable"
          :model-value="appSetting['search.isFocusSearchBox']"
          @update:model-value="updateSetting({ 'search.isFocusSearchBox': $event })"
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
  name: 'SettingSearch',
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
