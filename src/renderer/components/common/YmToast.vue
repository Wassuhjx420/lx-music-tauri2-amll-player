<template>
  <Teleport to="body">
    <div :class="$style.anchor" aria-live="polite" aria-atomic="true">
      <transition
        :enter-active-class="$style.enterActive"
        :enter-from-class="$style.hidden"
        :leave-active-class="$style.leaveActive"
        :leave-to-class="$style.hidden"
      >
        <div
          v-if="toastState.visible && toastState.message"
          :key="toastState.seq"
          :class="$style.pill"
          role="status"
        >
          {{ toastState.message }}
        </div>
      </transition>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { toastState } from '@renderer/utils/toast'
</script>

<style lang="less" module>
.anchor {
  position: fixed;
  left: 50%;
  bottom: 92px;
  transform: translate3d(-50%, 0, 0);
  z-index: 9400;
  pointer-events: none;
  display: flex;
  justify-content: center;
  max-width: min(420px, calc(100vw - 48px));
}

.pill {
  padding: 9px 18px;
  border-radius: 999px;
  background-color: #242429;
  color: #f7f7f8;
  border: 1px solid rgba(255, 255, 255, 0.1);
  box-shadow: 0 10px 28px rgba(0, 0, 0, 0.28), 0 2px 6px rgba(0, 0, 0, 0.14);
  font-size: 13px;
  font-weight: 600;
  line-height: 1.3;
  letter-spacing: -0.005em;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  user-select: none;
  will-change: transform, opacity;

  :global(html.theme-dark) & {
    background-color: #2e2e33;
    border-color: rgba(255, 255, 255, 0.08);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }
}

.enterActive {
  transition:
    opacity var(--motion-dur-fast-xs, 160ms) var(--motion-ease-out-cubic, cubic-bezier(0.33, 1, 0.68, 1)),
    transform var(--motion-dur-fast, 220ms) var(--motion-spring-08, cubic-bezier(0.22, 1, 0.36, 1));
}

.leaveActive {
  transition:
    opacity var(--motion-dur-quick, 150ms) var(--motion-ease-exit, cubic-bezier(0.4, 0, 1, 1)),
    transform var(--motion-dur-quick, 150ms) var(--motion-ease-exit, cubic-bezier(0.4, 0, 1, 1));
}

.hidden {
  opacity: 0;
  transform: translate3d(0, 8px, 0);
}

:global(html.disableAnimation) {
  .enterActive,
  .leaveActive {
    transition: none;
  }
}
</style>
