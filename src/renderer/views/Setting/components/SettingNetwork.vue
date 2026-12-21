<template>
  <div>
    <SettingSection id="network_proxy_title" :title="$t('setting__network_proxy_title')">
      <SettingRow :label="$t('setting__is_enable')">
        <base-switch
          id="setting_network_proxy_enable"
          :model-value="appSetting['network.proxy.enable']"
          @update:model-value="updateSetting({ 'network.proxy.enable': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__network_proxy_host')">
        <base-input
          :class="$style.proxyInput"
          :model-value="appSetting['network.proxy.host']"
          :placeholder="proxy.envProxy ? proxy.envProxy.host : $t('setting__network_proxy_host')"
          @update:model-value="setHost"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__network_proxy_port')">
        <base-input
          :class="$style.proxyInput"
          :model-value="appSetting['network.proxy.port']"
          :placeholder="proxy.envProxy ? proxy.envProxy.port : $t('setting__network_proxy_port')"
          @update:model-value="setPort"
        />
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { onBeforeUnmount } from '@common/utils/vueTools'
import { proxy } from '@renderer/store'
import { debounce } from '@common/utils'
import { appSetting, updateSetting } from '@renderer/store/setting'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingNetwork',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const setHost = debounce(host => {
      updateSetting({ 'network.proxy.host': host.trim() })
    }, 500)
    const setPort = debounce(port => {
      updateSetting({ 'network.proxy.port': port.trim() })
    }, 500)

    onBeforeUnmount(() => {
      if (appSetting['network.proxy.enable'] && !appSetting['network.proxy.host']) proxy.enable = false
    })

    return {
      appSetting,
      updateSetting,
      setHost,
      setPort,
      proxy,
    }
  },
}
</script>

<style lang="less" module>
.proxyInput {
  width: 220px;
}
</style>
