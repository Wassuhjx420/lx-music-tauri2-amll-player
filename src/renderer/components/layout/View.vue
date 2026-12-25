<template>
  <div :class="$style.view">
    <div :class="[$style.routeHost, 'routeHost']">
      <router-view v-slot="{ Component, route }">
        <transition
          :css="!skipTransition"
          :enter-active-class="$style.viewEnterActive"
          :enter-from-class="$style.viewFadeHidden"
          :leave-active-class="$style.viewLeaveActive"
          :leave-to-class="$style.viewFadeHidden"
        >
          <component
            :is="Component"
            v-if="shouldRenderView && !routeError"
            :key="`${route.path}::${recoveryGen}`"
            class="view-container"
          />
        </transition>
      </router-view>
      <div v-if="routeError" :class="$style.routeError" role="alert">
        <div :class="$style.routeErrorTitle">页面加载失败</div>
        <p :class="$style.routeErrorMsg">{{ routeError }}</p>
        <div :class="$style.routeErrorActions">
          <button type="button" :class="$style.routeErrorBtn" @click="handleRetryRoute">重新加载当前页</button>
          <button type="button" :class="[$style.routeErrorBtn, $style.routeErrorBtnGhost]" @click="handleBackHome">返回首页</button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, nextTick, onBeforeUnmount, ref, watch } from '@common/utils/vueTools'
import { onErrorCaptured } from 'vue'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { isViewHibernated } from '@renderer/core/windowLifecycle'
import { isShowPlayerDetail } from '@renderer/store/player/state'

const deferViewUntilDetailClose = ref(false)
const routeError = ref(null)
const recoveryGen = ref(0)
const skipTransition = ref(false)

const currentRoute = useRoute()
const router = useRouter()

let lastAutoRetryRoute = ''
let skipResetTimer = null
let skipResetRaf = null

const armSkipTransition = () => {
  skipTransition.value = true
  if (skipResetTimer) {
    clearTimeout(skipResetTimer)
    skipResetTimer = null
  }
  if (skipResetRaf != null) {
    cancelAnimationFrame(skipResetRaf)
    skipResetRaf = null
  }
  // Fallback timer: guarantees transitions are re-enabled even if rAF never fires
  // (hidden window / hibernation wake).
  skipResetTimer = setTimeout(() => {
    skipResetTimer = null
    skipTransition.value = false
  }, 80)
  void nextTick(() => {
    if (skipResetRaf != null) {
      cancelAnimationFrame(skipResetRaf)
      skipResetRaf = null
    }
    skipResetRaf = requestAnimationFrame(() => {
      skipResetRaf = null
      skipTransition.value = false
      if (skipResetTimer) {
        clearTimeout(skipResetTimer)
        skipResetTimer = null
      }
    })
  })
}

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

watch(shouldRenderView, (show, prevShow) => {
  if (show && !prevShow) armSkipTransition()
})

watch(() => currentRoute.fullPath, () => {
  routeError.value = null
  lastAutoRetryRoute = ''
})

const formatRouteError = (err, fallback) => {
  if (err instanceof Error && err.message.trim()) return err.message
  const text = err == null ? '' : String(err).trim()
  return text || fallback
}

onErrorCaptured((err) => {
  console.error('[View] route error captured:', err)
  const path = currentRoute.fullPath
  if (lastAutoRetryRoute !== path) {
    // Single silent automatic recovery attempt for this route.
    lastAutoRetryRoute = path
    armSkipTransition()
    recoveryGen.value += 1
    return false
  }
  routeError.value = formatRouteError(err, 'Render error')
  return false
})

const offRouterError = router.onError((err) => {
  console.error('[View] router error:', err)
  routeError.value = formatRouteError(err, 'Route error')
})

const handleRetryRoute = () => {
  routeError.value = null
  lastAutoRetryRoute = ''
  armSkipTransition()
  recoveryGen.value += 1
}

const handleBackHome = () => {
  routeError.value = null
  lastAutoRetryRoute = ''
  armSkipTransition()
  if (currentRoute.fullPath === '/list') {
    recoveryGen.value += 1
    return
  }
  void router.replace('/list')
}

onBeforeUnmount(() => {
  if (typeof offRouterError === 'function') offRouterError()
  if (skipResetTimer) {
    clearTimeout(skipResetTimer)
    skipResetTimer = null
  }
  if (skipResetRaf != null) {
    cancelAnimationFrame(skipResetRaf)
    skipResetRaf = null
  }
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

.routeHost > .routeError {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  padding: 0 24px 90px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  color: var(--ym-ink);
}

.routeError > .routeErrorTitle {
  font-size: 20px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--ym-ink);
}

.routeError > .routeErrorMsg {
  max-width: 560px;
  margin: 12px 0 24px;
  font-size: 13px;
  line-height: 1.6;
  color: var(--ym-muted);
  word-break: break-word;
  white-space: pre-wrap;
}

.routeError > .routeErrorActions {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
}

.routeErrorActions > .routeErrorBtn {
  min-width: 132px;
  height: 38px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  background-color: var(--color-primary);
  color: #fff;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic),
    transform var(--motion-dur-quick) var(--motion-ease-out-cubic);

  &:hover {
    opacity: 0.9;
  }

  &:active {
    transform: translate3d(0, 1px, 0);
  }
}

.routeErrorActions > .routeErrorBtnGhost {
  background-color: var(--ym-glass-surface);
  color: var(--ym-ink);
}

:global(:root.disableAnimation) .routeErrorBtn,
:global(:root.disableAnimation) .routeErrorBtn:hover,
:global(:root.disableAnimation) .routeErrorBtn:active {
  transition: none;
  transform: none;
}

@media (prefers-reduced-motion: reduce) {
  .routeErrorActions > .routeErrorBtn {
    transition: none;
  }

  .routeErrorActions > .routeErrorBtn:active {
    transform: none;
  }
}
</style>
