<template>
  <div v-show="!isFullscreen" ref="dom_btns" data-tauri-drag-region="false" :class="$style.controlBtn">
    <button type="button" :class="[$style.btn, $style.close]" :aria-label="$t('close')" @click="closeWindow">
      <X :class="$style.controlBtniIcon" :size="9" :stroke-width="2.5" aria-hidden="true" />
    </button>
    <button type="button" :class="[$style.btn, $style.min]" :aria-label="$t('min')" @click="minWindow">
      <Minus :class="$style.controlBtniIcon" :size="9" :stroke-width="2.5" aria-hidden="true" />
    </button>
    <button
      type="button"
      :class="[$style.btn, $style.max, { [$style.disabled]: isFullscreen }]"
      :disabled="isFullscreen"
      :aria-label="isMax ? $t('restore') : $t('max')"
      @click="maxWindow"
    >
      <Minimize2 v-if="isMax" :class="$style.controlBtniIcon" :size="8" :stroke-width="2.4" aria-hidden="true" />
      <Maximize2 v-else :class="$style.controlBtniIcon" :size="8" :stroke-width="2.4" aria-hidden="true" />
    </button>
  </div>
</template>

<script setup>
import { minWindow, maxWindow, closeWindow, isWindowMaximized, onWindowMaximizedChange } from '@renderer/utils/ipc'
import { onMounted, onBeforeUnmount, ref, useCssModule } from '@common/utils/vueTools'
import { isFullscreen } from '@renderer/store'
import { Maximize2, Minimize2, Minus, X } from '@lucide/vue'

const dom_btns = ref()
const isMax = ref(false)
let removeWindowMaximizedListener = null

const cssModule = useCssModule()

const checkMaximizeState = async() => {
  isMax.value = !isFullscreen.value && await isWindowMaximized()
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

onMounted(() => {
  void checkMaximizeState()
  removeWindowMaximizedListener = onWindowMaximizedChange(({ params: isMaximized }) => {
    isMax.value = !isFullscreen.value && isMaximized
  })
  window.app_event.on('focus', handle_focus)
  dom_btns.value?.addEventListener('mouseenter', handle_mouseenter)
  dom_btns.value?.addEventListener('mouseleave', handle_mouseleave)
})
onBeforeUnmount(() => {
  if (removeWindowMaximizedListener) {
    removeWindowMaximizedListener()
    removeWindowMaximizedListener = null
  }
  window.app_event.off('focus', handle_focus)
  dom_btns.value?.removeEventListener('mouseenter', handle_mouseenter)
  dom_btns.value?.removeEventListener('mouseleave', handle_mouseleave)
})

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

@control-btn-width: @height-toolbar * .26;
@control-btn-height: 6%;
.controlBtn {
  box-sizing: border-box;
  padding: 0 10px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  height: 36px;
  opacity: .8;
  transition: opacity @transition-normal;
  &.hover {
    opacity: 1;
    .controlBtniIcon {
      opacity: 1;
    }
  }
}
.btn {
  position: relative;
  width: 13px;
  height: 13px;
  background: none;
  border: none;
  display: flex;
  align-items: center;
  justify-content: center;
  outline: none;
  padding: 0;
  cursor: pointer;
  border-radius: 50%;
  color: rgba(0, 0, 0, 0.65);

  &.min {
    background-color: var(--color-btn-min);
  }
  &.max {
    background-color: #e7aa36;
  }
  &.close {
    background-color: var(--color-btn-close);
  }

  &.disabled {
    opacity: 0.3;
    pointer-events: none;
    cursor: not-allowed;
  }
}

.controlBtniIcon {
  opacity: 0;
  transition: opacity 0.2s ease-in-out;
}

</style>
