<template>
  <header
    :data-tauri-drag-region="isFullscreen ? null : 'deep'"
    :class="[$style.toolbar, { [$style.fullscreen]: isFullscreen }]"
  >
    <div data-tauri-drag-region="false" :class="$style.leftNav">
      <button
        type="button"
        :class="$style.circleBtn"
        :disabled="!canGoBack"
        :aria-label="$t('back')"
        @click="goBack"
      >
        <ChevronLeft :size="18" :stroke-width="2" aria-hidden="true" />
      </button>
    </div>

    <div :data-tauri-drag-region="isFullscreen ? null : 'deep'" :class="$style.dragFiller" />

    <ControlBtns />
  </header>
</template>

<script setup>
import { computed } from '@common/utils/vueTools'
import { ChevronLeft } from '@lucide/vue'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { isFullscreen } from '@renderer/store'
import ControlBtns from './ControlBtns.vue'

const DETAIL_FALLBACK_MAP = {
  '/songList/detail': '/songList/list',
  '/album/detail': '/search',
  '/singer/detail': '/search',
  '/playlist/detail': '/list?tab=playlists',
}

const route = useRoute()
const router = useRouter()

const canGoBack = computed(() => {
  return Boolean(route.fullPath) && (Boolean(window.history.state?.back) || Boolean(DETAIL_FALLBACK_MAP[route.path]))
})

const goBack = () => {
  if (window.history.state?.back != null) {
    router.back()
    return
  }
  const fallbackPath = DETAIL_FALLBACK_MAP[route.path]
  if (fallbackPath) {
    void router.replace(fallbackPath)
  }
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.toolbar {
  display: flex;
  height: @height-toolbar;
  align-items: flex-start;
  justify-content: space-between;
  padding: 0;
  background: transparent;
  box-sizing: border-box;
  z-index: 15;
}

.leftNav {
  flex: none;
  padding: 14px 0 0 24px;
  display: flex;
  align-items: center;
  gap: 8px;
}

.circleBtn {
  width: 34px;
  height: 34px;
  border: none;
  border-radius: 50%;
  background-color: var(--ym-glass-surface);
  color: var(--ym-nav-ink);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  outline: none;
  padding: 0;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color 160ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover:not(:disabled) {
    background-color: var(--ym-glass-raised);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, var(--motion-ease-press-down);
  }

  &:disabled {
    opacity: 0.35;
    cursor: default;
  }

  svg {
    display: block;
    pointer-events: none;
  }
}

.dragFiller {
  flex: 1 1 auto;
  height: 100%;
  min-width: 60px;
}
</style>
