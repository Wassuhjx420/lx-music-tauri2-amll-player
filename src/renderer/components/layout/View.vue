<template>
  <div :class="$style.view">
    <div :class="[$style.routeHost, 'routeHost']">
      <router-view v-slot="{ Component }">
        <transition
          :enter-active-class="$style.viewEnterActive"
          :enter-from-class="$style.viewFadeHidden"
          :leave-active-class="$style.viewLeaveActive"
          :leave-to-class="$style.viewFadeHidden"
        >
          <component :is="Component" v-if="shouldRenderView" class="view-container" />
        </transition>
      </router-view>
    </div>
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
  > .routeHost {
    position: relative;
    width: 100%;
    height: 100%;
    > :global(.view-container) {
      position: absolute !important;
      left: 0;
      top: 0;
      height: 100%;
      width: 100%;
      padding-bottom: 90px;
      box-sizing: border-box;
      transform: translate3d(0, 0, 0);
    }
  }
}

.routeHost > .viewEnterActive {
  z-index: 2;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.routeHost > .viewLeaveActive {
  z-index: 1;
  pointer-events: none;
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.routeHost > .viewFadeHidden {
  opacity: 0;
}
</style>
