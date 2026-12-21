<template>
  <div>
    <SettingSection id="basic_appearance" :title="$t('setting__ym_appearance')">
      <SettingRow :label="$t('setting__ym_scheme')">
        <base-segmented
          :model-value="ymColorScheme"
          :list="ymSchemeOptions"
          @update:model-value="handleYmSchemeChange"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__ym_accent')" stacked>
        <div :class="$style.swatchGrid" role="radiogroup" :aria-label="$t('setting__ym_accent')">
          <button
            v-for="sw in ymSwatchList"
            :key="sw.id"
            type="button"
            role="radio"
            :aria-checked="ymAccentId === sw.id"
            :class="[$style.swatchItem, { [$style.activeSwatch]: ymAccentId === sw.id }]"
            @click="setYmAccentId(sw.id)"
          >
            <span :class="$style.swatchCircle" :style="{ '--swatch-color': sw.color }" />
            <span :class="$style.swatchLabel">{{ sw.label }}</span>
          </button>
        </div>
      </SettingRow>
    </SettingSection>

    <SettingSection>
      <SettingRow :label="$t('setting__basic_show_animation')">
        <base-switch
          id="setting_show_animate"
          :model-value="appSetting['common.isShowAnimation']"
          @update:model-value="updateSetting({ 'common.isShowAnimation': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__basic_animation')" :disabled="!appSetting['common.isShowAnimation']">
        <base-switch
          id="setting_animate"
          :disabled="!appSetting['common.isShowAnimation']"
          :model-value="appSetting['common.randomAnimate']"
          @update:model-value="updateSetting({ 'common.randomAnimate': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__basic_show_fps_monitor')">
        <base-switch
          id="setting_show_fps_monitor"
          :model-value="appSetting['common.showFpsMonitor']"
          @update:model-value="updateSetting({ 'common.showFpsMonitor': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__basic_start_in_fullscreen')">
        <base-switch
          id="setting_start_in_fullscreen"
          :model-value="appSetting['common.startInFullscreen']"
          @update:model-value="updateSetting({ 'common.startInFullscreen': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__basic_to_tray')">
        <base-switch
          id="setting_to_tray"
          :model-value="appSetting['tray.enable']"
          @update:model-value="updateSetting({ 'tray.enable': $event })"
        />
      </SettingRow>
      <SettingRow v-if="appSetting['tray.enable']" :label="$t('setting__basic_tray_destroy_on_hide')">
        <base-switch
          id="setting_tray_destroy_on_hide"
          :model-value="appSetting['tray.destroyOnHide']"
          @update:model-value="updateSetting({ 'tray.destroyOnHide': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_timeout')" :description="timeLabel || undefined">
        <base-btn min @click="isShowPlayTimeoutModal = true">
          {{ $t('setting__play_timeout') }}{{ timeLabel ? ` (${timeLabel})` : '' }}
        </base-btn>
      </SettingRow>
    </SettingSection>

    <SettingSection id="basic_source" :title="$t('setting__basic_source')">
      <template #actions>
        <base-btn min @click="isShowUserApiModal = true">{{ $t('setting__basic_source_user_api_btn') }}</base-btn>
      </template>
      <div :class="$style.sourceList">
        <div v-for="item in apiSources" :key="item.id" :class="$style.sourceRow">
          <base-checkbox
            :id="`setting_api_source_${item.id}`"
            name="setting_api_source"
            need
            :model-value="appSetting['common.apiSource']"
            :disabled="item.disabled"
            :value="item.id"
            :aria-label="item.label"
            @update:model-value="updateSetting({ 'common.apiSource': $event })"
          >
            <span :class="$style.sourceLabel">
              {{ item.name }}
              <span v-if="item.desc" :class="$style.desc">{{ item.desc }}</span>
              <span v-if="item.statusLabel" :class="$style.status">{{ item.statusLabel }}</span>
            </span>
          </base-checkbox>
        </div>
      </div>
    </SettingSection>

    <SettingSection :title="$t('setting__basic_font')">
      <SettingRow id="basic_font_size" :label="$t('setting__basic_font_size')" stacked>
        <base-segmented
          :model-value="appSetting['common.fontSize']"
          :list="fontSizeList"
          :disabled="isFullscreen"
          @update:model-value="updateSetting({ 'common.fontSize': $event })"
        />
      </SettingRow>
      <SettingRow
        id="basic_font"
        :label="$t('setting__basic_lyric_font')"
        :description="$t('setting__basic_lyric_font_weight_desc')"
        stacked
      >
        <div :class="$style.fontSelectGroup">
          <div :class="$style.fontSelectField">
            <span :class="$style.fontFieldLabel">{{ $t('setting__basic_lyric_font_latin') }}</span>
            <base-selection
              :list="latinFontList"
              :model-value="currentLatinFont"
              item-key="id"
              item-name="label"
              @update:model-value="updateLatinFont($event)"
            />
          </div>
          <div :class="$style.fontSelectField">
            <span :class="$style.fontFieldLabel">{{ $t('setting__basic_lyric_font_cjk') }}</span>
            <base-selection
              :list="cjkFontList"
              :model-value="currentCjkFont"
              item-key="id"
              item-name="label"
              @update:model-value="updateCjkFont($event)"
            />
          </div>
        </div>
      </SettingRow>
      <SettingRow
        id="basic_font_weight"
        :label="$t('setting__basic_font_weight')"
        :description="$t('setting__basic_lyric_font_split_weight_desc')"
        stacked
      >
        <div :class="$style.fontWeightContainer">
          <div :class="$style.weightGrid">
            <div :class="$style.weightCard">
              <div :class="$style.weightCardHeader">
                <div :class="$style.weightCardTitle">
                  <span :class="$style.scriptBadge">Aa</span>
                  <span>{{ $t('setting__basic_font_weight_latin') }}</span>
                </div>
                <div :class="$style.weightCardValueGroup">
                  <button
                    v-if="currentWeightLatin != 400"
                    type="button"
                    :class="$style.resetBtn"
                    @click="resetLatinFontWeight"
                  >
                    {{ $t('setting__basic_font_weight_reset') }}
                  </button>
                  <span :class="$style.weightValue">{{ currentWeightLatin }}</span>
                </div>
              </div>
              <div :class="$style.sliderWrapper">
                <base-slider-bar
                  :class="$style.weightRadixSlider"
                  :value="currentWeightLatin"
                  :min="100"
                  :max="900"
                  :step="10"
                  @change="handleLatinWeightChange"
                />
              </div>
            </div>
            <div :class="$style.weightCard">
              <div :class="$style.weightCardHeader">
                <div :class="$style.weightCardTitle">
                  <span :class="$style.scriptBadge">中</span>
                  <span>{{ $t('setting__basic_font_weight_cjk') }}</span>
                </div>
                <div :class="$style.weightCardValueGroup">
                  <button
                    v-if="currentWeightCjk != 400"
                    type="button"
                    :class="$style.resetBtn"
                    @click="resetCjkFontWeight"
                  >
                    {{ $t('setting__basic_font_weight_reset') }}
                  </button>
                  <span :class="$style.weightValue">{{ currentWeightCjk }}</span>
                </div>
              </div>
              <div :class="$style.sliderWrapper">
                <base-slider-bar
                  :class="$style.weightRadixSlider"
                  :value="currentWeightCjk"
                  :min="100"
                  :max="900"
                  :step="10"
                  @change="handleCjkWeightChange"
                />
              </div>
            </div>
          </div>
          <div :class="$style.previewSection">
            <div :class="$style.previewLabel">{{ $t('setting__basic_font_weight_preview') }}</div>
            <div :class="$style.previewCard">
              <div :class="$style.previewTitle" :style="scriptPreviewStyles.cjk">{{ $t('setting__basic_lyric_preview_main') }}</div>
              <div :class="$style.previewMixed">
                <span
                  v-for="(seg, idx) in mixedPreviewRuns"
                  :key="idx"
                  :style="seg.isCjk ? scriptPreviewStyles.cjk : scriptPreviewStyles.latin"
                >{{ seg.text }}</span>
              </div>
              <div :class="$style.previewText" :style="scriptPreviewStyles.latin">The quick brown fox jumps over the lazy dog · 1234567890</div>
            </div>
          </div>
        </div>
      </SettingRow>
    </SettingSection>

    <SettingSection>
      <SettingRow id="basic_lang" :label="$t('setting__basic_lang')" stacked>
        <base-segmented
          :model-value="appSetting['common.langId']"
          :list="langList"
          item-key="locale"
          item-label="name"
          @update:model-value="updateSetting({ 'common.langId': $event })"
        />
      </SettingRow>
      <SettingRow id="basic_sourcename" :label="$t('setting__basic_sourcename')">
        <base-segmented
          :model-value="appSetting['common.sourceNameType']"
          :list="sourceNameTypes"
          @update:model-value="updateSetting({ 'common.sourceNameType': $event })"
        />
      </SettingRow>
      <SettingRow id="basic_control_btn_position" :label="$t('setting__basic_control_btn_position')">
        <base-segmented
          :model-value="appSetting['common.controlBtnPosition']"
          :list="controlBtnPositionList"
          item-key="id"
          item-label="name"
          @update:model-value="updateSetting({ 'common.controlBtnPosition': $event })"
        />
      </SettingRow>
      <SettingRow id="basic_playbar_progress_style" :label="$t('setting__basic_playbar_progress_style')">
        <base-segmented
          :model-value="appSetting['common.playBarProgressStyle']"
          :list="playBarProgressStyleList"
          @update:model-value="updateSetting({ 'common.playBarProgressStyle': $event })"
        />
      </SettingRow>
    </SettingSection>

    <play-timeout-modal v-model="isShowPlayTimeoutModal" />
    <user-api-modal v-model="isShowUserApiModal" />
  </div>
</template>

<script>
import { computed, ref } from '@common/utils/vueTools'
import { userApi, isFullscreen } from '@renderer/store'
import { langList, useI18n } from '@root/lang'
import {
  getFontDisplayLabel,
  getScriptFontStyles,
  loadSystemFontFamilies,
  normalizeFontWeight,
  resolveEffectiveLyricSettings,
  splitLyricFontRuns,
  systemFontFamilies,
} from '@renderer/utils/lyricFont'
import apiSourceInfo from '@renderer/utils/musicSdk/api-source-info'
import { useTimeout } from '@renderer/core/player/timeoutStop'

import PlayTimeoutModal from './PlayTimeoutModal.vue'
import UserApiModal from './UserApiModal.vue'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'
import { appSetting, updateSetting } from '@renderer/store/setting'
import {
  YM_SWATCHES,
  ymColorScheme,
  ymAccentId,
  resolveYmIsDark,
  setYmColorScheme,
  setYmAccentId,
} from '@renderer/utils/ymTheme'

export default {
  name: 'SettingBasic',
  components: {
    PlayTimeoutModal,
    UserApiModal,
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()

    const isShowPlayTimeoutModal = ref(false)
    const { timeLabel } = useTimeout()

    const isShowUserApiModal = ref(false)
    const getApiStatus = () => {
      let status
      if (userApi.status) status = t('setting__basic_source_status_success')
      else if (userApi.message == 'initing') status = t('setting__basic_source_status_initing')
      else status = `${t('setting__basic_source_status_failed')}`

      return status
    }
    const apiSources = computed(() => {
      return [
        ...apiSourceInfo.map(api => ({
          id: api.id,
          name: api.name,
          label: api.name,
          disabled: api.disabled,
        })),
        ...userApi.list.map(api => ({
          id: api.id,
          name: api.name,
          label: `${api.name}${api.id == appSetting['common.apiSource'] ? `[${getApiStatus()}]` : ''}`,
          desc: [/^\d/.test(api.version) ? `v${api.version}` : api.version].filter(Boolean).join(', '),
          statusLabel: api.id == appSetting['common.apiSource'] ? `[${getApiStatus()}]` : '',
          status: api.status,
          message: api.message,
          disabled: false,
        })),
      ]
    })

    const sourceNameTypes = computed(() => {
      return [
        { id: 'real', label: t('setting__basic_sourcename_real') },
        { id: 'alias', label: t('setting__basic_sourcename_alias') },
      ]
    })


    const controlBtnPositionList = computed(() => {
      return [
        { id: 'left', name: t('setting__basic_control_btn_position_left') },
        { id: 'right', name: t('setting__basic_control_btn_position_right') },
      ]
    })

    const playBarProgressStyleList = computed(() => {
      return [
        { id: 'mini', label: t('setting__basic_playbar_progress_style_mini') },
        { id: 'middle', label: t('setting__basic_playbar_progress_style_middle') },
        { id: 'full', label: t('setting__basic_playbar_progress_style_full') },
      ]
    })

    void loadSystemFontFamilies()

    const defaultFontOption = computed(() => ({
      id: '',
      label: t('setting__desktop_lyric_font_default'),
    }))

    const resolvedLyricPrefs = computed(() =>
      resolveEffectiveLyricSettings(appSetting, systemFontFamilies.value),
    )

    const currentLatinFont = computed(() => resolvedLyricPrefs.value.fontLatin)
    const currentCjkFont = computed(() => resolvedLyricPrefs.value.fontCjk)

    const latinFontList = computed(() => {
      const langId = appSetting['common.langId']
      const items = systemFontFamilies.value
        .filter(item => item.supportsLatin && !item.supportsCjk)
        .map(item => ({ id: item.family, label: getFontDisplayLabel(item, langId) }))
      if (currentLatinFont.value && !items.some(item => item.id === currentLatinFont.value)) {
        const matched = systemFontFamilies.value.find(item => item.family === currentLatinFont.value)
        items.unshift({
          id: currentLatinFont.value,
          label: matched ? getFontDisplayLabel(matched, langId) : currentLatinFont.value,
        })
      }
      return [defaultFontOption.value, ...items]
    })

    const cjkFontList = computed(() => {
      const langId = appSetting['common.langId']
      const items = systemFontFamilies.value
        .filter(item => item.supportsCjk)
        .map(item => ({ id: item.family, label: getFontDisplayLabel(item, langId) }))
      if (currentCjkFont.value && !items.some(item => item.id === currentCjkFont.value)) {
        const matched = systemFontFamilies.value.find(item => item.family === currentCjkFont.value)
        items.unshift({
          id: currentCjkFont.value,
          label: matched ? getFontDisplayLabel(matched, langId) : currentCjkFont.value,
        })
      }
      return [defaultFontOption.value, ...items]
    })

    const buildLegacyFontString = (latin, cjk) => {
      const parts = []
      if (latin) parts.push(latin)
      if (cjk) parts.push(cjk)
      return parts.join(', ')
    }

    const updateLatinFont = font => {
      const nextLatin = typeof font === 'string' ? font : ''
      updateSetting({
        'common.fontLatin': nextLatin,
        'common.font': buildLegacyFontString(nextLatin, currentCjkFont.value),
      })
    }

    const updateCjkFont = font => {
      const nextCjk = typeof font === 'string' ? font : ''
      updateSetting({
        'common.fontCjk': nextCjk,
        'common.font': buildLegacyFontString(currentLatinFont.value, nextCjk),
      })
    }

    const fontSizeList = computed(() => {
      return [
        { id: 14, label: t('setting__basic_font_size_14px') },
        { id: 15, label: t('setting__basic_font_size_15px') },
        { id: 16, label: t('setting__basic_font_size_16px') },
        { id: 17, label: t('setting__basic_font_size_17px') },
        { id: 18, label: t('setting__basic_font_size_18px') },
        { id: 19, label: t('setting__basic_font_size_19px') },
      ]
    })

    const currentWeightLatin = computed(() => resolvedLyricPrefs.value.weightLatin)
    const currentWeightCjk = computed(() => resolvedLyricPrefs.value.weightCjk)

    const handleLatinWeightChange = val => {
      updateSetting({ 'common.fontWeightLatin': normalizeFontWeight(val, 400) })
    }

    const handleCjkWeightChange = val => {
      updateSetting({ 'common.fontWeightCjk': normalizeFontWeight(val, 400) })
    }

    const resetLatinFontWeight = () => {
      updateSetting({ 'common.fontWeightLatin': 400 })
    }

    const resetCjkFontWeight = () => {
      updateSetting({ 'common.fontWeightCjk': 400 })
    }

    const ymSchemeOptions = computed(() => [
      { id: 'dark', label: t('setting__ym_scheme_dark') },
      { id: 'light', label: t('setting__ym_scheme_light') },
      { id: 'auto', label: t('setting__ym_scheme_auto') },
    ])

    const isYmDark = computed(() => resolveYmIsDark(ymColorScheme.value))

    const ymSwatchList = computed(() => {
      const dark = isYmDark.value
      const lang = appSetting['common.langId']
      return YM_SWATCHES.map(sw => {
        const [r, g, b] = dark ? sw.darkRgb : sw.lightRgb
        const label = lang === 'en-us' ? sw.nameEn : lang === 'zh-tw' ? sw.nameTw : sw.nameZh
        return {
          id: sw.id,
          label,
          color: `rgb(${r}, ${g}, ${b})`,
        }
      })
    })

    const handleYmSchemeChange = (scheme) => {
      setYmColorScheme(scheme)
    }

    const scriptPreviewStyles = computed(() =>
      getScriptFontStyles(appSetting, systemFontFamilies.value),
    )
    const mixedPreviewRuns = computed(() =>
      splitLyricFontRuns(t('setting__basic_lyric_preview_mixed')),
    )

    return {
      appSetting,
      updateSetting,
      latinFontList,
      cjkFontList,
      currentLatinFont,
      currentCjkFont,
      updateLatinFont,
      updateCjkFont,
      currentWeightLatin,
      currentWeightCjk,
      handleLatinWeightChange,
      handleCjkWeightChange,
      resetLatinFontWeight,
      resetCjkFontWeight,
      scriptPreviewStyles,
      mixedPreviewRuns,
      isShowPlayTimeoutModal,
      timeLabel,
      apiSources,
      isShowUserApiModal,
      langList,
      sourceNameTypes,
      controlBtnPositionList,
      playBarProgressStyleList,
      isFullscreen,
      fontSizeList,
      ymColorScheme,
      ymAccentId,
      ymSchemeOptions,
      ymSwatchList,
      handleYmSchemeChange,
      setYmAccentId,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.sourceList {
  display: flex;
  flex-direction: column;
}

.sourceRow {
  padding: 10px 16px;

  + .sourceRow {
    border-top: 1px solid var(--ym-line);
  }
}

.fontSelectGroup {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
  gap: 12px;
  --selection-width: 100%;
}

.fontSelectField {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.fontFieldLabel {
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
}

.weightRadixSlider {
  width: 100%;
}

.sourceLabel {
  flex: auto;
  margin-left: 5px;
  line-height: 1.5;
  cursor: pointer;

  .desc {
    color: var(--color-500);
    font-size: 12px;
    margin-left: 5px;
  }

  .status {
    margin-left: 5px;
  }
}

.fontWeightContainer {
  margin-top: 6px;
  max-width: 100%;
}

.weightGrid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(250px, 1fr));
  gap: 12px;
}

.weightCard {
  background: var(--ym-glass-surface);
  border: 1px solid var(--ym-line);
  border-radius: 12px;
  padding: 14px 18px;
  box-sizing: border-box;
  transition: border-color 0.2s ease, background-color 0.2s ease;
}

.weightCardHeader {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}

.weightCardTitle {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--color-font);
}

.scriptBadge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 24px;
  height: 22px;
  padding: 0 5px;
  border-radius: 6px;
  background-color: var(--ym-glass-raised);
  font-size: 12px;
  font-weight: 700;
  color: var(--color-font);
  opacity: 0.9;
}

.weightCardValueGroup {
  display: flex;
  align-items: center;
  gap: 10px;
}

.resetBtn {
  background: transparent;
  border: none;
  cursor: pointer;
  color: var(--color-primary);
  font-size: 12px;
  padding: 2px 6px;
  border-radius: 4px;
  transition: background-color 0.2s;
  &:hover {
    background-color: var(--color-primary-alpha-800);
  }
}

.weightValue {
  font-size: 16px;
  font-weight: bold;
  color: var(--color-primary);
  min-width: 32px;
  text-align: right;
}

.sliderWrapper {
  width: 100%;
  display: flex;
  align-items: center;
  padding: 4px 0;
}

.weightSlider {
  -webkit-appearance: none;
  appearance: none;
  width: 100%;
  height: 8px;
  border-radius: 999px;
  background: linear-gradient(
    to right,
    var(--color-primary) 0%,
    var(--color-primary) var(--progress, 0%),
    rgba(150, 150, 150, 0.28) var(--progress, 0%),
    rgba(150, 150, 150, 0.28) 100%
  );
  outline: none;
  cursor: pointer;
  margin: 0;

  &::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #ffffff;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.3);
    cursor: pointer;
    transition: box-shadow 0.1s ease;
  }

  &::-webkit-slider-thumb:active {
    box-shadow: 0 4px 10px rgba(0, 0, 0, 0.45);
  }
}

.previewSection {
  margin-top: 14px;
}

.previewLabel {
  font-size: 13px;
  color: var(--color-font);
  opacity: 0.65;
  margin-bottom: 8px;
}

.previewCard {
  background: var(--ym-glass-surface);
  border: 1px solid var(--ym-line);
  border-radius: 12px;
  padding: 16px 20px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 4px;
  transition: background-color var(--motion-dur-fast-xs) ease, border-color var(--motion-dur-fast-xs) ease;
}

.previewTitle {
  font-size: 16.5px;
  line-height: 1.4;
  color: var(--color-font);
}

.previewMixed {
  font-size: 14.5px;
  line-height: 1.45;
  color: var(--color-font);
  opacity: 0.92;
  margin-top: 2px;
}

.previewText {
  font-size: 14px;
  line-height: 1.5;
  color: var(--color-font);
  opacity: 0.88;
  margin-top: 4px;
}

.swatchGrid {
  display: flex;
  flex-wrap: wrap;
  gap: 10px 14px;
  padding-top: 2px;
}

.swatchItem {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  border: 1px solid var(--ym-line);
  background-color: var(--ym-glass-surface);
  border-radius: 9999px;
  padding: 6px 12px 6px 7px;
  cursor: pointer;
  color: var(--ym-muted);
  transition: border-color @transition-fast, background-color @transition-fast, color @transition-fast;

  &:hover {
    color: var(--ym-ink);
    border-color: var(--ym-line-strong);
  }

  &.activeSwatch {
    color: var(--ym-ink);
    font-weight: 600;
    border-color: var(--color-primary);
    background-color: var(--color-primary-alpha-900);

    .swatchCircle {
      box-shadow: 0 0 0 2px var(--ym-surface), 0 0 0 4px var(--swatch-color);
    }
  }
}

.swatchCircle {
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background-color: var(--swatch-color);
  flex: none;
  transition: box-shadow @transition-fast;
}

.swatchLabel {
  font-size: 12.5px;
  line-height: 1;
}

</style>
