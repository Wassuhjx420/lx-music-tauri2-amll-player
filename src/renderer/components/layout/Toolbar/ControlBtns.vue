<template>
  <base-tooltip-group placement="bottom" :offset="8">
    <div data-tauri-drag-region="false" :class="$style.control">
      <!-- Fullscreen -->
      <button
        type="button"
        :class="[$style.btn, $style.fullscreen]"
        :aria-label="isFullscreen ? $t('fullscreen_exit') : $t('fullscreen_enter')"
        @click="toggleFull"
      >
        <Minimize v-if="isFullscreen" :size="13" :stroke-width="2" aria-hidden="true" />
        <Maximize v-else :size="13" :stroke-width="2" aria-hidden="true" />
      </button>

      <!-- Minimize -->
      <button
        type="button"
        :class="[$style.btn, $style.min]"
        :aria-label="$t('min')"
        @click="minWindow"
      >
        <Minus :size="14" :stroke-width="2" aria-hidden="true" />
      </button>

      <!-- Maximize / Restore -->
      <button
        type="button"
        :class="[$style.btn, $style.max, { [$style.disabled]: isFullscreen }]"
        :disabled="isFullscreen"
        :aria-label="isMax ? $t('restore') : $t('max')"
        @click="maxWindow"
      >
        <Copy v-if="isMax" :size="12" :stroke-width="1.9" aria-hidden="true" />
        <Square v-else :size="12" :stroke-width="1.9" aria-hidden="true" />
      </button>

      <!-- Close -->
      <button
        type="button"
        :class="[$style.btn, $style.close]"
        :aria-label="$t('close')"
        @click="closeWindow"
      >
        <X :size="14" :stroke-width="2" aria-hidden="true" />
      </button>
    </div>
  </base-tooltip-group>
</template>

<script setup>
import { minWindow, maxWindow, closeWindow, setFullScreen, isWindowMaximized, onWindowMaximizedChange } from '@renderer/utils/ipc'
import { onMounted, onBeforeUnmount, ref } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import { Copy, Maximize, Minimize, Minus, Square, X } from '@lucide/vue'

const isMax = ref(false)
let removeWindowMaximizedListener = null

const checkMaximizeState = async() => {
  isMax.value = !isFullscreen.value && await isWindowMaximized()
}

const toggleFull = () => {
  const nextFullscreen = !isFullscreen.value
  isFullscreen.value = nextFullscreen
  void setFullScreen(nextFullscreen).then(res => {
    if (res !== isFullscreen.value) isFullscreen.value = res
    void checkMaximizeState()
  })
}

onMounted(() => {
  void checkMaximizeState()
  removeWindowMaximizedListener = onWindowMaximizedChange(({ params: isMaximized }) => {
    isMax.value = !isFullscreen.value && isMaximized
  })
})

onBeforeUnmount(() => {
  if (removeWindowMaximizedListener) {
    removeWindowMaximizedListener()
    removeWindowMaximizedListener = null
  }
})

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.control {
  display: flex;
  align-self: flex-start;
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
    color: var(--ym-nav-muted);
    transition: background-color 70ms ease-out, color 70ms ease-out;

    svg {
      pointer-events: none;
    }

    &:hover:not(.disabled) {
      &:not(.close) {
        background-color: var(--ym-glass-surface);
        color: var(--ym-nav-ink);
      }
      &.close {
        background-color: #c42b1c;
        color: #fff;
      }
    }

    &:active:not(.disabled) {
      &:not(.close) {
        background-color: var(--ym-glass-raised);
      }
      &.close {
        background-color: rgba(196, 43, 28, 0.9);
      }
    }

    &.disabled {
      opacity: 0.3;
      pointer-events: none;
      cursor: not-allowed;
    }
  }
}
</style>
