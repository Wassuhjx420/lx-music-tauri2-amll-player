<template>
  <div ref="switchRef" :class="$style.modeSwitch" role="tablist" :aria-label="$t('list__view_mode')">
    <div
      v-show="pillReady"
      :class="[$style.slidingPill, { [$style.pillAnimate]: pillAnimate }]"
      :style="pillStyle"
      aria-hidden="true"
    />
    <button
      type="button"
      role="tab"
      data-indicator-key="list"
      :aria-selected="modelValue === 'list'"
      :class="[$style.modeBtn, { [$style.activeMode]: modelValue === 'list' }]"
      @click="emit('update:modelValue', 'list')"
    >
      <List :size="14" :stroke-width="2" aria-hidden="true" />
      <span>{{ $t('list__mode_list') }}</span>
    </button>
    <button
      type="button"
      role="tab"
      data-indicator-key="shelf"
      :aria-selected="modelValue === 'shelf'"
      :class="[$style.modeBtn, { [$style.activeMode]: modelValue === 'shelf' }]"
      @click="emit('update:modelValue', 'shelf')"
    >
      <Library :size="14" :stroke-width="2" aria-hidden="true" />
      <span>{{ $t('list__mode_shelf') }}</span>
    </button>
    <button
      type="button"
      role="tab"
      data-indicator-key="coverflow"
      :aria-selected="modelValue === 'coverflow'"
      :class="[$style.modeBtn, { [$style.activeMode]: modelValue === 'coverflow' }]"
      @click="emit('update:modelValue', 'coverflow')"
    >
      <Layers :size="14" :stroke-width="2" aria-hidden="true" />
      <span>CoverFlow</span>
    </button>
  </div>
</template>

<script setup lang="ts">
import type { PropType } from 'vue'
import { ref } from '@common/utils/vueTools'
import { Layers, Library, List } from '@lucide/vue'
import type { LibraryViewMode } from '@renderer/utils/libraryRecords'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'

const props = defineProps({
  modelValue: {
    type: String as PropType<LibraryViewMode>,
    required: true,
  },
})

const emit = defineEmits<(e: 'update:modelValue', mode: LibraryViewMode) => void>()

const switchRef = ref<HTMLElement | null>(null)
const {
  pillVisible: pillReady,
  pillAnimate,
  pillStyle,
} = useSlidingIndicator(switchRef, () => props.modelValue, {
  mode: 'pill',
  persistKey: 'ym-library-view-mode',
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.modeSwitch {
  position: relative;
  flex: none;
  display: inline-flex;
  align-items: center;
  padding: 3px;
  border-radius: @radius-pill;
  background-color: var(--ym-glass-surface);
  gap: 2px;
}

.slidingPill {
  position: absolute;
  top: 3px;
  left: 0;
  height: 28px;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  pointer-events: none;
  z-index: 0;
  transition: none;
  .mixin-motion-crisp();

  &.pillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.modeBtn {
  position: relative;
  z-index: 1;
  border: none;
  background: transparent;
  height: 28px;
  padding: 0 11px;
  border-radius: @radius-pill;
  color: var(--ym-muted);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
  cursor: pointer;
  outline: none;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  svg {
    will-change: transform;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
    transition: transform var(--motion-dur-micro) var(--motion-ease-press);
  }

  &:hover {
    color: var(--ym-ink);
  }

  &:active svg {
    transform: translate3d(0, 0, 0) scale3d(0.9, 0.9, 1);
  }

  &.activeMode {
    color: var(--ym-cta-ink);
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px var(--color-primary-alpha-700);
  }
}

:global(:root.disableAnimation) .modeBtn svg {
  transition: none !important;
  transform: none !important;
}

@media (prefers-reduced-motion: reduce) {
  .modeBtn svg {
    transition: none !important;
    transform: none !important;
  }
}
</style>
