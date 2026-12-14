<template>
  <div :data-tauri-drag-region="isFullscreen ? null : 'deep'" data-tauri-drag-dblclick="true" :class="$style.header">
    <div ref="dom_btns" data-tauri-drag-region="false" :class="$style.controBtn" @pointerdown.passive="handleControlPress">
      <!-- Close -->
      <button
        type="button"
        :class="[$style.btn, $style.close]"
        :aria-label="$t('close')"
        @click="close"
      >
        <svg :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
          <use xlink:href="#icon-window-close" />
        </svg>
      </button>

      <!-- Maximize / Restore -->
      <button
        type="button"
        :class="[$style.btn, $style.max, { [$style.disabled]: isFullscreen }]"
        :disabled="isFullscreen"
        :aria-label="isMax ? $t('restore') : $t('max')"
        @click="max"
      >
        <svg v-if="!isMax" :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
          <use xlink:href="#icon-window-maximize" />
        </svg>
        <svg v-else :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
          <use xlink:href="#icon-window-restore" />
        </svg>
      </button>

      <!-- Minimize -->
      <button
        type="button"
        :class="[$style.btn, $style.min]"
        :aria-label="$t('min')"
        @click="min"
      >
        <svg :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
          <use xlink:href="#icon-window-minimize" />
        </svg>
      </button>

      <!-- Fullscreen -->
      <button
        type="button"
        :class="[$style.btn, $style.fullscreen]"
        :aria-label="isFullscreen ? $t('fullscreen_exit') : $t('fullscreen_enter')"
        @click="toggleFull"
      >
        <svg :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="100%" viewBox="0 0 24 24" space="preserve">
          <use :xlink:href="isFullscreen ? '#icon-fullscreen-exit' : '#icon-fullscreen'" />
        </svg>
      </button>

      <!-- Topmost / Pin -->
      <button
        type="button"
        :class="[$style.btn, $style.pin, { [$style.active]: isTopmost }]"
        :aria-label="isTopmost ? $t('topmost_cancel') : $t('topmost')"
        @click="toggleTop"
      >
        <svg :class="$style.controBtnIcon" width="11" height="11" viewBox="0 0 24 24" :fill="isTopmost ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="2.2" stroke-linecap="round">
          <rect x="5" y="3" width="14" height="4.5" rx="2" />
          <line x1="12" y1="7.5" x2="12" y2="21" stroke-width="2.8" />
        </svg>
      </button>

      <!-- Hide Detail -->
      <button
        type="button"
        :class="[$style.btn, $style.hide]"
        :aria-label="$t('player__hide_detail_tip')"
        @click="hide"
      >
        <svg :class="$style.controBtnIcon" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" width="80%" viewBox="0 0 30.727 30.727" space="preserve">
          <use xlink:href="#icon-window-hide" />
        </svg>
      </button>
    </div>
  </div>
</template>

<script setup>
import { ref, onMounted, onBeforeUnmount, useCssModule } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import { pauseHeavyRenderTemporarily } from '@renderer/core/windowLifecycle'
import { setShowPlayerDetail } from '@renderer/store/player/action'
import { closeWindow, maxWindow, minWindow, setFullScreen, toggleTopmost, getTopmostState, isWindowMaximized, onWindowMaximizedChange } from '@renderer/utils/ipc'

const dom_btns = ref()
const isTopmost = ref(false)
const isMax = ref(false)
const cssModule = useCssModule()
let removeWindowMaximizedListener = null

const checkMaximizeState = async() => {
  isMax.value = !isFullscreen.value && await isWindowMaximized()
}

const handleControlPress = () => {
  pauseHeavyRenderTemporarily(220)
}

const toggleTop = () => {
  pauseHeavyRenderTemporarily(180)
  const optimistic = !isTopmost.value
  isTopmost.value = optimistic
  window.app_event.topmostChange?.(optimistic)
  void toggleTopmost().then(actual => {
    if (actual !== isTopmost.value) {
      isTopmost.value = actual
      window.app_event.topmostChange?.(actual)
    }
  })
}

const toggleFull = () => {
  pauseHeavyRenderTemporarily(180)
  const nextFullscreen = !isFullscreen.value
  isFullscreen.value = nextFullscreen
  void setFullScreen(nextFullscreen).then(res => {
    if (res !== isFullscreen.value) isFullscreen.value = res
    void checkMaximizeState()
  })
}

const min = () => {
  pauseHeavyRenderTemporarily(180)
  minWindow()
}

const max = () => {
  pauseHeavyRenderTemporarily(180)
  maxWindow()
}

const close = () => {
  pauseHeavyRenderTemporarily(180)
  closeWindow()
}

const handle_focus = () => {
  if (!dom_btns.value) return
  dom_btns.value.classList.remove(cssModule.hover)
}
const handle_mouseenter = () => {
  dom_btns.value.classList.add(cssModule.hover)
}
const handle_mouseleave = () => {
  dom_btns.value.classList.remove(cssModule.hover)
}

const hide = () => {
  pauseHeavyRenderTemporarily(180)
  dom_btns.value?.classList.remove(cssModule.hover)
  setShowPlayerDetail(false)
}

const onTopmostChange = (val) => {
  isTopmost.value = val
}

onMounted(() => {
  void getTopmostState().then(isTop => {
    isTopmost.value = isTop
  })
  void checkMaximizeState()
  removeWindowMaximizedListener = onWindowMaximizedChange(({ params: isMaximized }) => {
    isMax.value = !isFullscreen.value && isMaximized
  })
  window.app_event.on('focus', handle_focus)
  window.app_event.on('topmostChange', onTopmostChange)
  dom_btns.value?.addEventListener('mouseenter', handle_mouseenter)
  dom_btns.value?.addEventListener('mouseleave', handle_mouseleave)
})

onBeforeUnmount(() => {
  if (removeWindowMaximizedListener) {
    removeWindowMaximizedListener()
    removeWindowMaximizedListener = null
  }
  window.app_event.off('focus', handle_focus)
  window.app_event.off('topmostChange', onTopmostChange)
  dom_btns.value?.removeEventListener('mouseenter', handle_mouseenter)
  dom_btns.value?.removeEventListener('mouseleave', handle_mouseleave)
})

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

@control-btn-width: @height-toolbar * .26;

.header {
  position: relative;
  flex: 0 0 @height-toolbar;
  width: 100%;

  .controBtn {
    position: absolute;
    top: 0;
    left: 0;
    display: flex;
    align-items: center;
    padding: 0 @control-btn-width;
    flex-direction: row;
    height: @height-toolbar * .7;
    transition: opacity @transition-normal;
    opacity: .5;
    &.hover {
      opacity: .8;
      .controBtnIcon {
        opacity: 1;
      }
    }

    button {
      position: relative;
      background: none;
      border: none;
      outline: none;
      padding: 1px;
      cursor: pointer;
      display: flex;
      justify-content: center;
      align-items: center;
      width: @control-btn-width;
      height: @control-btn-width;
      border-radius: 50%;
      color: var(--color-font);
      transition: transform @spring-press, opacity 70ms ease-out;

      svg {
        pointer-events: none;
      }

      &:active:not(.disabled) {
        transform: scale(0.9);
      }

      + button {
        margin-left: (@control-btn-width / 2);
      }

      &.close {
        background-color: var(--color-btn-close);
      }
      &.max {
        background-color: #e7aa36;
      }
      &.min, &.fullscreen, &.pin {
        background-color: var(--color-btn-min);
      }
      &.hide {
        background-color: var(--color-btn-hide);
      }

      &.disabled {
        opacity: 0.3;
        pointer-events: none;
        cursor: not-allowed;
      }
    }
  }

  .controBtnIcon {
    opacity: 0;
    transition: opacity 0.2s ease-in-out;
  }
}

</style>
