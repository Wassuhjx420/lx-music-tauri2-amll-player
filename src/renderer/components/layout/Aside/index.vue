<template>
  <aside
    :data-tauri-drag-region="isFullscreen ? null : 'deep'"
    :class="[$style.aside, { [$style.fullscreen]: isFullscreen }]"
  >
    <ControlBtns v-if="appSetting['common.controlBtnPosition'] == 'left'" />
    <div v-else :class="$style.topSpacer" :data-tauri-drag-region="isFullscreen ? null : 'deep'" />

    <div :data-tauri-drag-region="isFullscreen ? null : 'deep'" :class="$style.brandWrap">
      <router-link to="/songList/list" :class="$style.brandMark" aria-label="LX Music" ignore-tip>
        <Music2 :size="20" :stroke-width="2.2" aria-hidden="true" />
      </router-link>
    </div>

    <NavBar data-tauri-drag-dblclick="false" />
  </aside>
</template>

<script setup>
import { Music2 } from '@lucide/vue'
import { isFullscreen } from '@renderer/store'
import { appSetting } from '@renderer/store/setting'

import ControlBtns from './ControlBtns.vue'
import NavBar from './NavBar.vue'
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.aside {
  width: @width-app-left;
  height: 100%;
  user-select: none;
  display: flex;
  flex-flow: column nowrap;
  align-items: center;
  box-sizing: border-box;
  background: transparent;
  overflow: visible;

  &.fullscreen {
    .topSpacer {
      height: 22px;
    }
  }
}

.topSpacer {
  flex: none;
  height: 36px;
  width: 100%;
}

.brandWrap {
  flex: none;
  padding: 6px 0 28px;
  display: flex;
  justify-content: center;
  width: 100%;
}

.brandMark {
  width: 40px;
  height: 40px;
  border-radius: 14px;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--ym-rail-mark-bg);
  color: var(--ym-rail-mark-fg);
  text-decoration: none;
  box-shadow: 0 4px 12px rgba(0, 0, 0, 0.14);
  transition: opacity @transition-fast;

  &:hover {
    opacity: 0.92;
  }
}
</style>
