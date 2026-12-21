<template>
  <div id="container" class="view-container">
    <div
      v-for="slot in ambientSlots"
      :key="slot.id"
      :class="['ym-ambient-backdrop', { active: slot.active, swapping: isAmbientSwapping }]"
      :style="slot.dark || slot.light ? { '--ym-ambient-dark': slot.dark, '--ym-ambient-light': slot.light } : undefined"
      aria-hidden="true"
    />
    <layout-aside id="left" :class="{ mainOccluded: isPlayerDetailCovered }" />
    <div id="right" :class="{ mainOccluded: isPlayerDetailCovered }">
      <layout-toolbar id="toolbar" />
      <layout-view id="view" />
      <layout-play-bar id="player" />
    </div>
    <layout-icons />
    <layout-change-log-modal />
    <layout-sync-mode-modal />
    <layout-sync-auth-code-modal />
    <layout-play-detail />
    <common-play-list-panel />
    <YmToast />
    <FpsMonitor v-if="appSetting['common.showFpsMonitor'] && isWindowVisible && !isPlayerDetailCovered" />
  </div>
</template>

<script setup>
import { onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { isWindowMaximized as checkIsMaximized, onWindowMaximizedChange } from '@renderer/utils/ipc'
import { appSetting } from '@renderer/store/setting'
import { isPlayerDetailCovered } from '@renderer/store/player/state'
import { isWindowVisible } from '@renderer/core/windowLifecycle'
import { pageAmbientTone } from '@renderer/utils/coverTone'
import FpsMonitor from '@renderer/components/common/FpsMonitor.vue'
import YmToast from '@renderer/components/common/YmToast.vue'
// import BubbleCursor from '@common/utils/effects/cursor-effects/bubbleCursor'
// import '@common/utils/effects/snow.min'
import useApp from '@renderer/core/useApp'

useApp()

const ambientSlots = reactive([
  { id: 0, dark: '', light: '', active: false },
  { id: 1, dark: '', light: '', active: false },
])
const isAmbientSwapping = ref(false)
let activeSlotIndex = 0
let swapRafId = 0
let ambientSwapTimer = 0

const clearAmbientSwapTimer = () => {
  if (ambientSwapTimer) {
    window.clearTimeout(ambientSwapTimer)
    ambientSwapTimer = 0
  }
}

const startAmbientSwapping = () => {
  clearAmbientSwapTimer()
  isAmbientSwapping.value = true
  ambientSwapTimer = window.setTimeout(() => {
    ambientSwapTimer = 0
    isAmbientSwapping.value = false
  }, 650)
}

const cancelAmbientSwap = () => {
  if (swapRafId) {
    window.cancelAnimationFrame(swapRafId)
    swapRafId = 0
  }
}

watch(pageAmbientTone, (tone) => {
  cancelAmbientSwap()
  if (!tone) {
    // Keep gradients in place so layers fade out smoothly to transparent
    ambientSlots[0].active = false
    ambientSlots[1].active = false
    return
  }
  const current = ambientSlots[activeSlotIndex]
  if (current.active && current.dark === tone.deepGradient && current.light === tone.deepLightGradient) {
    current.active = true
    return
  }
  const nextIdx = current.active ? (activeSlotIndex === 0 ? 1 : 0) : activeSlotIndex
  startAmbientSwapping()
  ambientSlots[nextIdx].dark = tone.deepGradient
  ambientSlots[nextIdx].light = tone.deepLightGradient
  ambientSlots[nextIdx].active = false
  swapRafId = window.requestAnimationFrame(() => {
    swapRafId = 0
    ambientSlots[nextIdx].active = true
    ambientSlots[nextIdx === 0 ? 1 : 0].active = false
    activeSlotIndex = nextIdx
  })
}, { immediate: true })

const updateWindowMaximized = (isMaximized) => {
  document.documentElement.classList.toggle('windowMaximized', isMaximized)
}

const syncWindowMaximized = () => {
  void checkIsMaximized().then(updateWindowMaximized)
}

let removeWindowMaximizedListener = null

onMounted(() => {
  document.getElementById('root').style.display = 'block'
  syncWindowMaximized()
  removeWindowMaximizedListener = onWindowMaximizedChange(({ params: isMaximized }) => {
    updateWindowMaximized(isMaximized)
  })

  // const styles = getComputedStyle(document.documentElement)
  // window.lxData.bubbleCursor = new BubbleCursor({
  //   fillStyle: styles.getPropertyValue('--color-primary-alpha-900'),
  //   strokeStyle: styles.getPropertyValue('--color-primary-alpha-700'),
  // })
})

onBeforeUnmount(() => {
  cancelAmbientSwap()
  clearAmbientSwapTimer()
  if (removeWindowMaximizedListener) {
    removeWindowMaximizedListener()
    removeWindowMaximizedListener = null
  }
})

</script>


<style lang="less">
@import './assets/styles/index.less';
@import './assets/styles/layout.less';

html {
  height: 100vh;
}
html, body {
  // overflow: hidden;
  box-sizing: border-box;
}

body {
  user-select: none;
  height: 100%;
}
#root {
  height: 100%;
  position: relative;
  overflow: hidden;
  color: var(--color-font);
  background: var(--background-image) var(--background-image-position) no-repeat;
  background-size: var(--background-image-size);
  transition: background-color @transition-normal;
  background-color: var(--color-content-background);
  box-sizing: border-box;
}

.disableAnimation * {
  transition: none !important;
  animation: none !important;
}

.transparent {
  background: transparent;
  padding: @shadow-app;
  // #waiting-mask {
  //   border-radius: @radius-border;
  //   left: @shadow-app;
  //   right: @shadow-app;
  //   top: @shadow-app;
  //   bottom: @shadow-app;
  // }
  #body {
    border-radius: @radius-border;
  }
  #root {
    box-shadow: 0 0 @shadow-app rgba(0, 0, 0, 0.5);
    border-radius: @radius-border;
  }
  // #container {
    // border-radius: @radius-border;
    // background-color: transparent;
  // }
}
.windowMaximized.transparent,
.fullscreen.transparent {
  padding: 0;

  #body, #root, #right {
    border-radius: 0;
  }
  #root {
    box-shadow: none;
  }
}
.disableTransparent {
  background-color: var(--color-content-background);

  #right {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }

  // #view { // 偏移5px距离解决非透明模式下右侧滚动条无法拖动的问题
  //   margin-right: 5Px;
  // }
}
.fullscreen {
  background-color: var(--color-content-background);

  #right {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }
}

#container {
  position: relative;
  display: flex;
  height: 100%;
  background-color: var(--ym-ground);
  transition: background-color @transition-normal;
}

html.theme-has-bg #container {
  background-color: var(--color-main-background);
}

.ym-ambient-backdrop {
  position: absolute;
  inset: 0;
  pointer-events: none;
  z-index: 0;
  opacity: 0;
  background: var(--ym-ambient-light, transparent);
  transition: opacity 580ms cubic-bezier(0.22, 1, 0.36, 1);

  &.swapping {
    will-change: opacity;
  }

  &.active {
    opacity: 1;
  }
}

html.theme-dark .ym-ambient-backdrop {
  background: var(--ym-ambient-dark, transparent);
}

html.theme-has-bg .ym-ambient-backdrop {
  display: none;
}

#left {
  position: relative;
  z-index: 10;
  flex: none;
  width: @width-app-left;
}
#right {
  position: relative;
  z-index: 1;
  flex: auto;
  min-width: 0;
  display: flex;
  flex-flow: column nowrap;
  transition: background-color @transition-normal;
  background-color: transparent;
  overflow: hidden;
}
#toolbar {
  position: relative;
  z-index: 15;
  flex: none;
}
#player {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 14;
  pointer-events: none;
}
#view {
  position: relative;
  flex: auto;
  min-height: 0;
  z-index: 1;
}

.mainOccluded {
  content-visibility: hidden;
  pointer-events: none;
}
#root.show-modal > .view-container {
  opacity: .9;
  transition: opacity @transition-normal;
}
#view.show-modal > .view-container {
  opacity: .2;
  transition: opacity @transition-normal;
}

</style>
