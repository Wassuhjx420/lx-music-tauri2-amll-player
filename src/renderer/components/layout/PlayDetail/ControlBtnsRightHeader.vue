<template>
  <div :data-tauri-drag-region="isFullscreen ? null : 'deep'" data-tauri-drag-dblclick="true" :class="$style.header">
    <div data-tauri-drag-region="false" :class="$style.controBtn" @pointerdown.passive="handleControlPress">
      <!-- Hide Detail -->
      <button
        type="button"
        :class="[$style.btn, $style.hide]"
        :aria-label="$t('player__hide_detail_tip')"
        @click="hide"
      >
        <svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
          <path d="M2 4L6 8L10 4" />
        </svg>
      </button>

      <!-- Pin / Topmost -->
      <button
        type="button"
        :class="[$style.btn, $style.pin, { [$style.active]: isTopmost }]"
        :aria-label="isTopmost ? $t('topmost_cancel') : $t('topmost')"
        @click="toggleTop"
      >
        <svg width="11" height="11" viewBox="0 0 24 24" :fill="isTopmost ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="2.2" stroke-linecap="round">
          <rect x="5" y="3" width="14" height="4.5" rx="2" />
          <line x1="12" y1="7.5" x2="12" y2="21" stroke-width="2.8" />
        </svg>
      </button>

      <!-- Fullscreen -->
      <button
        type="button"
        :class="[$style.btn, $style.fullscreen]"
        :aria-label="isFullscreen ? $t('fullscreen_exit') : $t('fullscreen_enter')"
        @click="toggleFull"
      >
        <svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round">
          <path d="M1 4V1H4" />
          <path d="M8 1H11V4" />
          <path d="M11 8V11H8" />
          <path d="M4 11H1V8" />
        </svg>
      </button>

      <!-- Minimize -->
      <button
        type="button"
        :class="[$style.btn, $style.min]"
        :aria-label="$t('min')"
        @click="min"
      >
        <svg width="10" height="1" viewBox="0 0 10 1">
          <rect width="10" height="1" fill="currentColor" />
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
        <svg v-if="!isMax" width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1">
          <rect x="0.5" y="0.5" width="9" height="9" rx="1" />
        </svg>
        <svg v-else width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" stroke-width="1">
          <rect x="2" y="0.5" width="7.5" height="7.5" rx="1" />
          <rect x="0.5" y="2" width="7.5" height="7.5" rx="1" fill="var(--color-content-background, #fff)" />
        </svg>
      </button>

      <!-- Close -->
      <button
        type="button"
        :class="[$style.btn, $style.close]"
        :aria-label="$t('close')"
        @click="close"
      >
        <svg width="10" height="10" viewBox="0 0 10 10" stroke="currentColor" stroke-width="1.2">
          <line x1="1" y1="1" x2="9" y2="9" />
          <line x1="9" y1="1" x2="1" y2="9" />
        </svg>
      </button>
    </div>
  </div>
</template>

<script setup>
import { onMounted, onBeforeUnmount, ref } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import { pauseHeavyRenderTemporarily } from '@renderer/core/windowLifecycle'
import { setShowPlayerDetail } from '@renderer/store/player/action'
import { closeWindow, maxWindow, minWindow, setFullScreen, toggleTopmost, getTopmostState, isWindowMaximized, onWindowMaximizedChange } from '@renderer/utils/ipc'

const isTopmost = ref(false)
const isMax = ref(false)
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

const hide = () => {
  pauseHeavyRenderTemporarily(180)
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
  window.app_event.on('topmostChange', onTopmostChange)
})

onBeforeUnmount(() => {
  if (removeWindowMaximizedListener) {
    removeWindowMaximizedListener()
    removeWindowMaximizedListener = null
  }
  window.app_event.off('topmostChange', onTopmostChange)
})

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.header {
  position: relative;
  flex: 0 0 @height-toolbar;
  width: 100%;
  align-self: flex-start;

  .controBtn {
    position: absolute;
    top: 0;
    right: 0;
    display: flex;
    height: 32px;

    .btn {
      display: flex;
      align-items: center;
      justify-content: center;
      position: relative;
      width: 46px;
      height: 32px;
      background: none;
      border: none;
      outline: none;
      padding: 0;
      cursor: pointer;
      color: var(--color-font-label);
      transition: background-color 70ms ease-out, color 70ms ease-out, opacity 70ms ease-out, transform @spring-press;

      svg {
        pointer-events: none;
      }

      &:hover:not(.disabled) {
        &:not(.close) {
          background-color: rgba(255, 255, 255, .14);
          color: #ffffff;
        }
        &.close {
          background-color: #e81123;
          color: #fff;
        }
      }

      &:active:not(.disabled) {
        transform: scale(0.92);
        &:not(.close) {
          background-color: rgba(255, 255, 255, .24);
        }
        &.close {
          background-color: #c42b1c;
        }
      }

      &.active {
        color: var(--color-primary);
        background-color: var(--color-primary-alpha-900);
      }

      &.disabled {
        opacity: 0.3;
        pointer-events: none;
        cursor: not-allowed;
      }
    }
  }
}
</style>
