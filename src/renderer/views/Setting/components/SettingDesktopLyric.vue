<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__desktop_lyric_enable')">
        <base-switch
          id="setting_desktop_lyric_enable"
          :model-value="appSetting['desktopLyric.enable']"
          @update:model-value="updateSetting({ 'desktopLyric.enable': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_lock')">
        <base-switch
          id="setting_desktop_lyric_lock"
          :model-value="appSetting['desktopLyric.isLock']"
          @update:model-value="updateSetting({ 'desktopLyric.isLock': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_fullscreen_hide')">
        <base-switch
          id="setting_desktop_lyric_fullscreen_hide"
          :model-value="appSetting['desktopLyric.fullscreenHide']"
          @update:model-value="updateSetting({ 'desktopLyric.fullscreenHide': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_pause_hide')">
        <base-switch
          id="setting_desktop_lyric_pause_hide"
          :model-value="appSetting['desktopLyric.pauseHide']"
          @update:model-value="updateSetting({ 'desktopLyric.pauseHide': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_audio_visualization')">
        <base-switch
          id="setting_desktop_lyric_audio_visualization"
          :model-value="appSetting['desktopLyric.audioVisualization']"
          @update:model-value="updateSetting({ 'desktopLyric.audioVisualization': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_delay_scroll')">
        <base-switch
          id="setting_desktop_lyric_delayScroll"
          :model-value="appSetting['desktopLyric.isDelayScroll']"
          @update:model-value="updateSetting({ 'desktopLyric.isDelayScroll': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_always_on_top')">
        <base-switch
          id="setting_desktop_lyric_alwaysOnTop"
          :model-value="appSetting['desktopLyric.isAlwaysOnTop']"
          @update:model-value="updateSetting({ 'desktopLyric.isAlwaysOnTop': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_show_taskbar')" :tip="$t('setting__desktop_lyric_show_taskbar_tip')">
        <base-switch
          id="setting_desktop_lyric_showTaskbar"
          :model-value="appSetting['desktopLyric.isShowTaskbar']"
          @update:model-value="updateSetting({ 'desktopLyric.isShowTaskbar': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_always_on_top_loop')" :tip="$t('setting__desktop_lyric_always_on_top_loop_tip')">
        <base-switch
          id="setting_desktop_lyric_alwaysOnTopLoop"
          :model-value="appSetting['desktopLyric.isAlwaysOnTopLoop']"
          @update:model-value="updateSetting({ 'desktopLyric.isAlwaysOnTopLoop': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_lock_screen')">
        <base-switch
          id="setting_desktop_lyric_lockScreen"
          :model-value="appSetting['desktopLyric.isLockScreen']"
          @update:model-value="updateSetting({ 'desktopLyric.isLockScreen': $event })"
        />
      </SettingRow>
      <SettingRow v-if="!isLinux" :label="$t('setting__desktop_lyric_hover_hide')" :tip="$t('setting__desktop_lyric_hover_hide_tip')">
        <base-switch
          id="setting_desktop_lyric_hoverHide"
          :model-value="appSetting['desktopLyric.isHoverHide']"
          @update:model-value="updateSetting({ 'desktopLyric.isHoverHide': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_ellipsis')">
        <base-switch
          id="setting_desktop_lyric_ellipsis"
          :model-value="appSetting['desktopLyric.style.ellipsis']"
          @update:model-value="updateSetting({ 'desktopLyric.style.ellipsis': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('desktop_lyric__lrc_active_zoom_on')">
        <base-switch
          id="setting_desktop_lyric_zoom"
          :model-value="appSetting['desktopLyric.style.isZoomActiveLrc']"
          @update:model-value="updateSetting({ 'desktopLyric.style.isZoomActiveLrc': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection id="setting__desktop_lyric_font_weight" :title="$t('setting__desktop_lyric_font_weight')">
      <SettingRow :label="$t('setting__desktop_lyric_font_weight_font')">
        <base-switch
          id="setting_setting__desktop_lyric_font_weight_font"
          :model-value="appSetting['desktopLyric.style.isFontWeightFont']"
          @update:model-value="updateSetting({ 'desktopLyric.style.isFontWeightFont': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_font_weight_line')">
        <base-switch
          id="setting_setting__desktop_lyric_font_weight_line"
          :model-value="appSetting['desktopLyric.style.isFontWeightLine']"
          @update:model-value="updateSetting({ 'desktopLyric.style.isFontWeightLine': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__desktop_lyric_font_weight_extended')">
        <base-switch
          id="setting_setting__desktop_lyric_font_weight_extended"
          :model-value="appSetting['desktopLyric.style.isFontWeightExtended']"
          @update:model-value="updateSetting({ 'desktopLyric.style.isFontWeightExtended': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection>
      <SettingRow id="desktop_lyric_direction" :label="$t('setting__desktop_lyric_direction')">
        <base-segmented
          :model-value="appSetting['desktopLyric.direction']"
          :list="directionOptions"
          @update:model-value="updateSetting({ 'desktopLyric.direction': $event })"
        />
      </SettingRow>
      <SettingRow id="desktop_lyric_scroll_align" :label="$t('setting__desktop_lyric_scroll_align')">
        <base-segmented
          :model-value="appSetting['desktopLyric.scrollAlign']"
          :list="scrollAlignOptions"
          @update:model-value="updateSetting({ 'desktopLyric.scrollAlign': $event })"
        />
      </SettingRow>
      <SettingRow id="desktop_lyric_align" :label="$t('setting__desktop_lyric_align')">
        <base-segmented
          :model-value="appSetting['desktopLyric.style.align']"
          :list="alignOptions"
          @update:model-value="updateSetting({ 'desktopLyric.style.align': $event })"
        />
      </SettingRow>
      <SettingRow id="desktop_lyric_line_gap" :label="$t('setting__desktop_lyric_line_gap', { num: appSetting['desktopLyric.style.lineGap'] })">
        <div :class="$style.btnGroup">
          <base-btn min @click="changeLineGap(-1)">{{ $t('setting__desktop_lyric_line_gap_dec') }}</base-btn>
          <base-btn min @click="changeLineGap(1)">{{ $t('setting__desktop_lyric_line_gap_add') }}</base-btn>
        </div>
      </SettingRow>
      <SettingRow id="desktop_lyric_font" :label="$t('setting__desktop_lyric_font')">
        <base-selection
          :list="fontList"
          :model-value="appSetting['desktopLyric.style.font']"
          item-key="id"
          item-name="label"
          @update:model-value="updateSetting({ 'desktopLyric.style.font': $event })"
        />
      </SettingRow>
      <SettingRow id="desktop_lyric_reset" :label="$t('setting__desktop_lyric_reset')">
        <base-btn min @click="resetWindowSetting">{{ $t('setting__desktop_lyric_reset_window') }}</base-btn>
      </SettingRow>
    </SettingSection>

    <SettingSection id="desktop_lyric_color" :title="$t('setting__desktop_lyric_color')" padded>
      <template #actions>
        <base-btn min @click="resetColor">{{ $t('setting__desktop_lyric_color_reset') }}</base-btn>
      </template>
      <div :class="$style.groupContent">
        <div :class="$style.item">
          <div ref="lyric_unplay_color_ref" :class="$style.color" />
          <div :class="$style.label">{{ $t('setting__desktop_lyric_unplay_color') }}</div>
        </div>
        <div :class="$style.item">
          <div ref="lyric_played_color_ref" :class="$style.color" />
          <div :class="$style.label">{{ $t('setting__desktop_lyric_played_color') }}</div>
        </div>
        <div :class="$style.item">
          <div ref="lyric_shadow_color_ref" :class="$style.color" />
          <div :class="$style.label">{{ $t('setting__desktop_lyric_shadow_color') }}</div>
        </div>
      </div>
    </SettingSection>
  </div>
</template>

<script>
import { ref, computed, onMounted, onBeforeUnmount } from '@common/utils/vueTools'
import { getSystemFonts } from '@renderer/utils/ipc'
import { isLinux } from '@common/utils'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { useI18n } from '@renderer/plugins/i18n'
import { pickrTools } from '@renderer/utils/pickrTools'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

const defaultUnplayColors = [
  'rgba(255, 255, 255, 1)',
  'rgba(255, 236, 144, 1)',
  'rgba(144, 255, 206, 1)',
  'rgba(32, 255, 132, 1)',
  'rgba(255, 226, 32, 1)',
  'rgba(57, 203, 255, 1)',
  'rgba(217, 57, 255, 1)',
  'rgba(255, 57, 71, 1)',
]
const defaultPlayedColors = [
  'rgba(255, 236, 144, 1)',
  'rgba(144, 255, 206, 1)',
  'rgba(32, 255, 132, 1)',
  'rgba(255, 226, 32, 1)',
  'rgba(57, 203, 255, 1)',
  'rgba(7, 197, 86, 1)',
  'rgba(25, 181, 254, 1)',
  'rgba(217, 57, 255, 1)',
  'rgba(255, 57, 71, 1)',
]
const defaultShadowColors = [
  'rgba(0, 0, 0, 0.15)',
]

const useLyricUnplayColor = () => {
  const lyric_unplay_color_ref = ref(null)
  let tools

  const initLyricUnplayColor = (color, changed, reset) => {
    if (!lyric_unplay_color_ref.value) return
    tools = pickrTools.create(lyric_unplay_color_ref.value, color, defaultUnplayColors, changed, reset)
  }
  const destroyLyricUnplayColor = () => {
    if (!tools) return
    tools.destroy()
    tools = null
  }
  const setLyricUnplayColor = (color) => {
    tools?.setColor(color)
  }

  return {
    lyric_unplay_color_ref,
    initLyricUnplayColor,
    destroyLyricUnplayColor,
    setLyricUnplayColor,
  }
}

const useLyricPlayedColor = () => {
  const lyric_played_color_ref = ref(null)
  let tools

  const initLyricPlayedColor = (color, changed, reset) => {
    if (!lyric_played_color_ref.value) return
    tools = pickrTools.create(lyric_played_color_ref.value, color, defaultPlayedColors, changed, reset)
  }
  const destroyLyricPlayedColor = () => {
    if (!tools) return
    tools.destroy()
    tools = null
  }
  const setLyricPlayedColor = (color) => {
    tools?.setColor(color)
  }

  return {
    lyric_played_color_ref,
    initLyricPlayedColor,
    destroyLyricPlayedColor,
    setLyricPlayedColor,
  }
}

const useLyricShadowColor = () => {
  const lyric_shadow_color_ref = ref(null)
  let tools

  const initLyricShadowColor = (color, changed, reset) => {
    if (!lyric_shadow_color_ref.value) return
    tools = pickrTools.create(lyric_shadow_color_ref.value, color, defaultShadowColors, changed, reset)
  }
  const destroyLyricShadowColor = () => {
    if (!tools) return
    tools.destroy()
    tools = null
  }
  const setLyricShadowColor = (color) => {
    tools?.setColor(color)
  }

  return {
    lyric_shadow_color_ref,
    initLyricShadowColor,
    destroyLyricShadowColor,
    setLyricShadowColor,
  }
}

const useLyricColor = () => {
  const { lyric_unplay_color_ref, initLyricUnplayColor, destroyLyricUnplayColor, setLyricUnplayColor } = useLyricUnplayColor()
  const { lyric_played_color_ref, initLyricPlayedColor, destroyLyricPlayedColor, setLyricPlayedColor } = useLyricPlayedColor()
  const { lyric_shadow_color_ref, initLyricShadowColor, destroyLyricShadowColor, setLyricShadowColor } = useLyricShadowColor()

  const initColors = () => {
    initLyricUnplayColor(appSetting['desktopLyric.style.lyricUnplayColor'], (color) => {
      updateSetting({ 'desktopLyric.style.lyricUnplayColor': color })
    })
    initLyricPlayedColor(appSetting['desktopLyric.style.lyricPlayedColor'], (color) => {
      updateSetting({ 'desktopLyric.style.lyricPlayedColor': color })
    })
    initLyricShadowColor(appSetting['desktopLyric.style.lyricShadowColor'], (color) => {
      updateSetting({ 'desktopLyric.style.lyricShadowColor': color })
    })
  }

  const destroyColors = () => {
    destroyLyricUnplayColor()
    destroyLyricPlayedColor()
    destroyLyricShadowColor()
  }

  const resetColor = () => {
    const defaultSetting = {
      'desktopLyric.style.lyricUnplayColor': 'rgba(255, 255, 255, 1)',
      'desktopLyric.style.lyricPlayedColor': 'rgba(7, 197, 86, 1)',
      'desktopLyric.style.lyricShadowColor': 'rgba(0, 0, 0, 0.18)',
    }
    updateSetting(defaultSetting)
    setLyricUnplayColor(defaultSetting['desktopLyric.style.lyricUnplayColor'])
    setLyricPlayedColor(defaultSetting['desktopLyric.style.lyricPlayedColor'])
    setLyricShadowColor(defaultSetting['desktopLyric.style.lyricShadowColor'])
  }

  onMounted(() => {
    initColors()
  })
  onBeforeUnmount(() => {
    destroyColors()
  })

  return {
    lyric_unplay_color_ref,
    lyric_played_color_ref,
    lyric_shadow_color_ref,
    resetColor,
  }
}

export default {
  name: 'SettingDesktopLyric',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()
    const directionOptions = computed(() => [
      { id: 'horizontal', label: t('setting__desktop_lyric_direction_horizontal') },
      { id: 'vertical', label: t('setting__desktop_lyric_direction_vertical') },
    ])
    const scrollAlignOptions = computed(() => [
      { id: 'top', label: t('setting__desktop_lyric_scroll_align_top') },
      { id: 'center', label: t('setting__desktop_lyric_scroll_align_center') },
    ])
    const alignOptions = computed(() => [
      { id: 'left', label: t('setting__desktop_lyric_align_left') },
      { id: 'center', label: t('setting__desktop_lyric_align_center') },
      { id: 'right', label: t('setting__desktop_lyric_align_right') },
    ])

    const changeLineGap = (step) => {
      let gap = appSetting['desktopLyric.style.lineGap'] + step
      updateSetting({ 'desktopLyric.style.lineGap': Math.min(Math.max(gap, 0), 25) })
    }

    const {
      lyric_unplay_color_ref,
      lyric_played_color_ref,
      lyric_shadow_color_ref,
      resetColor,
    } = useLyricColor()

    const systemFontList = ref([])
    const fontList = computed(() => {
      return [{ id: '', label: t('setting__desktop_lyric_font_default') }, ...systemFontList.value]
    })
    void getSystemFonts().then(fonts => {
      systemFontList.value = fonts.map(f => ({ id: f, label: f.replace(/(^"|"$)/g, '') }))
    })

    const resetWindowSetting = () => {
      updateSetting({
        'desktopLyric.width': 450,
        'desktopLyric.height': 300,
        'desktopLyric.x': null,
        'desktopLyric.y': null,
      })
    }

    return {
      appSetting,
      updateSetting,
      changeLineGap,
      lyric_unplay_color_ref,
      lyric_played_color_ref,
      lyric_shadow_color_ref,
      resetColor,
      resetWindowSetting,

      fontList,
      isLinux,
      directionOptions,
      scrollAlignOptions,
      alignOptions,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btnGroup {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.groupContent {
  display: flex;
  flex-flow: row wrap;
}
.item {
  padding-right: 40px;
  width: 70px;
  display: flex;
  flex-flow: column nowrap;
  align-items: center;
}
.color {
  width: 80%;
  aspect-ratio: 1 / 1;
  background-color: var(--pcr-color);
  border-radius: @radius-border;
  cursor: pointer;
  transition: @transition-fast !important;
  transition-property: background-color, opacity !important;
  box-shadow: 0 0 3px var(--color-primary-light-100-alpha-300);
  &:hover {
    opacity: .7;
  }
}
.label {
  .mixin-ellipsis-2();
  padding-top: 10px;
  text-align: center;
  line-height: 1.1;
}

</style>
