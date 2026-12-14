<template>
  <material-popup-btn :class="$style.btnContent">
    <button
      type="button"
      :class="[$style.btn, { [$style.active]: fontSize != DEFAULT_FONT_SIZE }]"
      :aria-label="$t('lyric_menu__lrc_size', { size: fontSize })"
      @wheel.prevent="handleWheel"
    >
      <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
        <use xlink:href="#icon-font-increase" />
      </svg>
    </button>
    <template #content>
      <div :class="$style.setting">
        <div :class="$style.info">
          <span>{{ $t('lyric_menu__lrc_size', { size: fontSize }) }}</span>
          <button
            type="button"
            :class="$style.resetBtn"
            :disabled="fontSize == DEFAULT_FONT_SIZE"
            :aria-label="$t('lyric_menu__size_reset')"
            @click.stop="resetFontSize"
          >{{ $t('lyric_menu__size_reset') }}</button>
        </div>
        <div :class="$style.control">
          <button
            type="button"
            :class="$style.stepBtn"
            :disabled="fontSize <= MIN_FONT_SIZE"
            :aria-label="$t('lyric_menu__size_dec')"
            @click.stop="fontSizeDown"
          >
            <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24" space="preserve">
              <use xlink:href="#icon-font-decrease" />
            </svg>
          </button>
          <base-slider-bar
            :class="$style.slider"
            :value="fontSize"
            :min="MIN_FONT_SIZE"
            :max="MAX_FONT_SIZE"
            :step="FONT_SIZE_STEP"
            @change="handleFontSizeChange"
          />
          <button
            type="button"
            :class="$style.stepBtn"
            :disabled="fontSize >= MAX_FONT_SIZE"
            :aria-label="$t('lyric_menu__size_add')"
            @click.stop="fontSizeUp"
          >
            <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24" space="preserve">
              <use xlink:href="#icon-font-increase" />
            </svg>
          </button>
        </div>
      </div>
    </template>
  </material-popup-btn>
</template>

<script setup>
import { computed } from '@common/utils/vueTools'
import { appSetting, setPlayDetailLyricFont } from '@renderer/store/setting'

const MIN_FONT_SIZE = 70
const MAX_FONT_SIZE = 200
const DEFAULT_FONT_SIZE = 100
const FONT_SIZE_STEP = 5

const fontSize = computed(() => appSetting['playDetail.style.fontSize'])

const clampFontSize = value => Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, Math.round(value)))

const handleFontSizeChange = value => {
  setPlayDetailLyricFont(clampFontSize(value))
}

const fontSizeUp = () => {
  handleFontSizeChange(fontSize.value + FONT_SIZE_STEP)
}

const fontSizeDown = () => {
  handleFontSizeChange(fontSize.value - FONT_SIZE_STEP)
}

const resetFontSize = () => {
  setPlayDetailLyricFont(DEFAULT_FONT_SIZE)
}

const handleWheel = event => {
  handleFontSizeChange(fontSize.value + (event.deltaY < 0 ? FONT_SIZE_STEP : -FONT_SIZE_STEP))
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btnContent {
  flex: none;
  height: 100%;
}

.btn,
.stepBtn {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  color: var(--color-font);
  background-color: transparent;
  cursor: pointer;
}

.btn {
  width: 24px;
  height: 100%;
  transition: color @transition-normal, opacity @transition-normal;
  opacity: .58;

  svg {
    width: 100%;
    height: 100%;
  }

  &:hover {
    opacity: .9;
  }

  &:active {
    opacity: 1;
  }

  &.active {
    color: var(--color-primary);
    opacity: .85;
  }
}

.setting {
  display: flex;
  flex-flow: column nowrap;
  gap: 10px;
  width: 250px;
  padding: 3px 4px;
}

.info {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  font-size: 13px;

  span {
    line-height: 1.2;
    white-space: nowrap;
  }
}

.resetBtn {
  flex: none;
  padding: 2px 4px;
  border: none;
  color: var(--color-font-label);
  background-color: transparent;
  cursor: pointer;
  transition: color @transition-fast, opacity @transition-fast;

  &:hover {
    color: var(--color-font);
  }

  &[disabled] {
    cursor: default;
    opacity: .35;
  }
}

.control {
  display: flex;
  align-items: center;
  gap: 8px;
}

.stepBtn {
  flex: none;
  width: 24px;
  height: 24px;
  opacity: .62;
  transition: color @transition-fast, opacity @transition-fast, background-color @transition-fast;

  svg {
    width: 18px;
    height: 18px;
  }

  &:hover {
    opacity: 1;
    background-color: var(--color-primary-alpha-100);
  }

  &:active {
    background-color: var(--color-primary-alpha-200);
  }

  &[disabled] {
    cursor: default;
    opacity: .25;
    background-color: transparent;
  }
}

.slider {
  flex: 1 1 auto;
  width: auto;
  min-width: 0;
}
</style>
