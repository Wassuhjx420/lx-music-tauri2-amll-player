<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__open_api_enable')">
        <base-switch
          id="setting_open_api_enable"
          :model-value="appSetting['openAPI.enable']"
          @update:model-value="updateSetting({ 'openAPI.enable': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__open_api_bind_lan')">
        <base-switch
          id="setting_open_api_bind_lan"
          :model-value="appSetting['openAPI.bindLan']"
          @update:model-value="updateSetting({ 'openAPI.bindLan': $event })"
        />
      </SettingRow>
      <SettingRow
        :label="$t('setting__open_api_address')"
        :description="openAPI.message || undefined"
      >
        <span class="select" :class="$style.address">{{ openAPI.address || '-' }}</span>
      </SettingRow>
      <SettingRow :label="$t('setting__open_api_port')">
        <base-input
          :class="$style.portInput"
          :model-value="appSetting['openAPI.port']"
          type="number"
          :placeholder="$t('setting__open_api_port_tip')"
          @update:model-value="setPort"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection>
      <SettingRow :label="$t('setting__open_api_tip')">
        <base-btn
          min
          outline
          aria-label="https://lyswhut.github.io/lx-music-doc/desktop/faq/open-api"
          @click="openUrl('https://lyswhut.github.io/lx-music-doc/desktop/open-api')"
        >
          {{ $t('setting__open_api_tip_link') }}
        </base-btn>
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { openAPI } from '@renderer/store'
import { openUrl } from '@common/utils/electron'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { debounce } from '@common/utils'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingOpenAPI',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const setPort = debounce(port => {
      updateSetting({ 'openAPI.port': port.trim() })
    }, 500)

    return {
      appSetting,
      updateSetting,
      openAPI,
      openUrl,
      setPort,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.portInput {
  width: 140px;

  &[disabled] {
    opacity: .8 !important;
  }
}

.address {
  font-size: 13px;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}
</style>
