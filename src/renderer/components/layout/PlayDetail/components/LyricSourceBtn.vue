<template>
  <button
    :class="$style.btn"
    :disabled="!playMusicInfo.musicInfo"
    :aria-label="$t('lyric_source__title')"
    @click="openLyricSourceModal"
  >
    <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="95%" viewBox="0 0 24 24" space="preserve">
      <use xlink:href="#icon-text"></use>
    </svg>
  </button>
</template>

<script>
import { playMusicInfo } from '@renderer/store/player/state'
import { openLyricSourceModal } from '@renderer/utils/sourceModal'

export default {
  setup() {
    return {
      playMusicInfo,
      openLyricSourceModal,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btn {
  width: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  padding: 0;
  background: transparent;
  color: var(--color-font);
  opacity: .5;
  cursor: pointer;
  transition: opacity @transition-normal;

  svg { filter: drop-shadow(0 0 1px rgba(0, 0, 0, .2)); }
  &:hover { opacity: .9; }
  &:disabled { cursor: default; opacity: .22; }
}
</style>
