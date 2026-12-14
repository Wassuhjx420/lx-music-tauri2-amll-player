<template>
  <div :class="$style.view">
    <router-view v-slot="{ Component }">
      <!-- <transition enter-active-class="animated-fast fadeIn" leave-active-class="animated-fast fadeOut"> -->
      <component :is="Component" v-if="shouldRenderView" class="view-container" />
      <!-- </transition> -->
    </router-view>
  </div>
</template>

<script setup>
import { computed, ref, watch } from '@common/utils/vueTools'
import { isViewHibernated } from '@renderer/core/windowLifecycle'
import { isShowPlayerDetail } from '@renderer/store/player/state'

const deferViewUntilDetailClose = ref(false)

watch(isViewHibernated, (hibernated) => {
  if (hibernated) {
    deferViewUntilDetailClose.value = isShowPlayerDetail.value
  }
})

watch(isShowPlayerDetail, (show) => {
  if (!show && deferViewUntilDetailClose.value) {
    deferViewUntilDetailClose.value = false
  }
})

const shouldRenderView = computed(() => {
  if (isViewHibernated.value) return false
  if (deferViewUntilDetailClose.value && isShowPlayerDetail.value) return false
  return true
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.view {
  position: relative;
  z-index: 1;
  > :global(.view-container) {
    position: absolute !important;
    left: 0;
    top: 0;
    height: 100%;
    width: 100%;
  }
  // background: #fff;
  // overflow: hidden;
}

</style>
