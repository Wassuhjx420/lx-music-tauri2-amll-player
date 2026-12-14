<template>
  <div ref="dom_btn" :class="$style.content" @click="handleShowPopup" @mouseenter="handlMsEnter" @mouseleave="handlMsLeave">
    <slot />
    <base-popup v-model:visible="visible" :btn-el="dom_btn" @mouseenter="handlMsEnter" @mouseleave="handlMsLeave">
      <slot name="content" />
    </base-popup>
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, ref } from '@common/utils/vueTools'

const visible = ref(false)
const dom_btn = ref<HTMLElement | null>(null)

let timeout: number | null = null
const clearPopupTimer = () => {
  if (timeout) {
    clearTimeout(timeout)
    timeout = null
  }
}
const handleShowPopup = (evt: MouseEvent) => {
  clearPopupTimer()
  if (visible.value) {
    evt.stopPropagation()
    visible.value = false
  } else {
    // Run right after document click bubbles so other popups still close with 0ms click delay
    timeout = setTimeout(() => {
      timeout = null
      visible.value = true
    }, 0) as unknown as number
  }
}

const handlMsEnter = () => {
  clearPopupTimer()
  if (visible.value) return
  timeout = setTimeout(() => {
    timeout = null
    visible.value = true
  }, 60) as unknown as number
}
const handlMsLeave = () => {
  clearPopupTimer()
  if (!visible.value) return
  timeout = setTimeout(() => {
    timeout = null
    visible.value = false
  }, 80) as unknown as number
}

defineExpose({
  hide() {
    visible.value = false
  },
})

onBeforeUnmount(clearPopupTimer)

</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';
.content {
  position: relative;
  display: inline-block;
}

</style>
