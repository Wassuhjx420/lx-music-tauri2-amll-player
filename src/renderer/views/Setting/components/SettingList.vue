<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__list_action_btn')">
        <base-switch
          id="setting_list_actionButtonsVisible_enable"
          :model-value="appSetting['list.actionButtonsVisible']"
          @update:model-value="updateSetting({ 'list.actionButtonsVisible': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__list_source')">
        <base-switch
          id="setting_list_showSource_enable"
          :model-value="appSetting['list.isShowSource']"
          @update:model-value="updateSetting({ 'list.isShowSource': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__list_album_pic')">
        <base-switch
          id="setting_list_showAlbumPic_enable"
          :model-value="appSetting['list.isShowAlbumPic']"
          @update:model-value="updateSetting({ 'list.isShowAlbumPic': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__list_scroll')">
        <base-switch
          id="setting_list_scroll_enable"
          :model-value="appSetting['list.isSaveScrollLocation']"
          @update:model-value="updateSetting({ 'list.isSaveScrollLocation': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__list_click_action')">
        <base-switch
          id="setting_list_clickAction_enable"
          :model-value="appSetting['list.isClickPlayList']"
          @update:model-value="updateSetting({ 'list.isClickPlayList': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection :title="$t('setting__list_add_music_location_type')">
      <SettingRow :label="$t('setting__list_add_music_location_type')">
        <base-segmented
          :model-value="appSetting['list.addMusicLocationType']"
          :list="locationOptions"
          @update:model-value="updateSetting({ 'list.addMusicLocationType': $event })"
        />
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingList',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()

    const locationOptions = computed(() => [
      { id: 'top', label: t('setting__list_add_music_location_type_top') },
      { id: 'bottom', label: t('setting__list_add_music_location_type_bottom') },
    ])

    return {
      appSetting,
      updateSetting,
      locationOptions,
    }
  },
}
</script>
