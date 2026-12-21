<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__play_detail_font_zoom')">
        <base-switch
          id="setting_play_detail_font_zoom_enable"
          :model-value="appSetting['playDetail.isZoomActiveLrc']"
          @update:model-value="updateSetting({ 'playDetail.isZoomActiveLrc': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_detail_lyric_delay_scroll')">
        <base-switch
          id="setting_play_detail_lyric_delayScroll"
          :model-value="appSetting['playDetail.isDelayScroll']"
          @update:model-value="updateSetting({ 'playDetail.isDelayScroll': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_detail_lyric_progress')">
        <base-switch
          id="setting_play_detail_lyric_progress_enable"
          :model-value="appSetting['playDetail.isShowLyricProgressSetting']"
          @update:model-value="updateSetting({ 'playDetail.isShowLyricProgressSetting': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection :title="$t('setting__play_detail_align')">
      <SettingRow :label="$t('setting__play_detail_align')">
        <base-segmented
          :model-value="appSetting['playDetail.style.align']"
          :list="alignOptions"
          @update:model-value="updateSetting({ 'playDetail.style.align': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_detail_bg_mode')">
        <base-segmented
          :model-value="appSetting['playDetail.bgMode']"
          :list="bgModeOptions"
          @update:model-value="updateSetting({ 'playDetail.bgMode': $event })"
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
  name: 'SettingPlayDetail',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()

    const alignOptions = computed(() => [
      { id: 'left', label: t('setting__play_detail_align_left') },
      { id: 'center', label: t('setting__play_detail_align_center') },
      { id: 'right', label: t('setting__play_detail_align_right') },
    ])

    const bgModeOptions = computed(() => [
      { id: 'dynamic', label: t('setting__play_detail_bg_mode_dynamic') },
      { id: 'titanium', label: t('setting__play_detail_bg_mode_titanium') },
      { id: 'static', label: t('setting__play_detail_bg_mode_static') },
    ])

    return {
      appSetting,
      updateSetting,
      alignOptions,
      bgModeOptions,
    }
  },
}
</script>
