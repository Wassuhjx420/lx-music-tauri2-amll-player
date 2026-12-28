<template>
  <button
    :class="$style.btn"
    :disabled="!playMusicInfo.musicInfo"
    :aria-label="$t('cover_picker__title')"
    @click="openCoverSourceModal"
  >
    <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="85%" viewBox="0 0 425.2 425.2" space="preserve">
      <use xlink:href="#icon-album"></use>
    </svg>
  </button>
</template>

<script>
import { playMusicInfo } from '@renderer/store/player/state'
import { openCoverSourceModal } from '@renderer/utils/sourceModal'

export default {
  setup() {
    return {
      playMusicInfo,
      openCoverSourceModal,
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
