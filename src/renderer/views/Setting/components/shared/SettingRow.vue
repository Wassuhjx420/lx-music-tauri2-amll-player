<template>
  <div :class="[$style.row, { [$style.stacked]: stacked, [$style.disabled]: disabled }]">
    <div :class="$style.info">
      <div v-if="label || tip || $slots.label" :class="$style.labelLine">
        <span v-if="label" :class="$style.label">{{ label }}</span>
        <slot name="label" />
        <span
          v-if="tip"
          :class="$style.tipIcon"
          :aria-label="tip"
        >
          <HelpCircle :size="14" :stroke-width="2" aria-hidden="true" />
        </span>
      </div>
      <p v-if="description || $slots.description" :class="$style.description">
        <slot name="description">{{ description }}</slot>
      </p>
    </div>
    <div v-if="$slots.default" :class="$style.control">
      <slot />
    </div>
  </div>
</template>

<script setup lang="ts">
import { HelpCircle } from '@lucide/vue'

withDefaults(defineProps<{
  label?: string
  description?: string
  tip?: string
  stacked?: boolean
  disabled?: boolean
}>(), {
  label: undefined,
  description: undefined,
  tip: undefined,
  stacked: false,
  disabled: false,
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 16px;
  padding: 13px 18px;
  box-sizing: border-box;
  transition: background-color @transition-fast;

  + .row {
    border-top: 1px solid var(--ym-line);
  }

  &.stacked {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
    gap: 10px;

    .info {
      flex: none;
      width: 100%;
    }

    .control {
      flex: none;
      width: 100%;
      justify-content: flex-start;
    }
  }

  &.disabled {
    opacity: .5;
  }
}

.info {
  flex: 1 1 200px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.labelLine {
  display: inline-flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 6px;
}

.label {
  font-size: 13.5px;
  font-weight: 500;
  line-height: 1.45;
  overflow-wrap: break-word;
  color: var(--color-font);
}

.tipIcon {
  display: inline-flex;
  align-items: center;
  color: var(--color-font-label);
  opacity: .75;
  cursor: help;
  transition: opacity @transition-fast, color @transition-fast;

  &:hover {
    opacity: 1;
    color: var(--color-primary);
  }
}

.description {
  margin: 0;
  font-size: 12px;
  line-height: 1.45;
  color: var(--color-font-label);
  word-break: break-word;
}

.control {
  flex: 0 1 auto;
  max-width: 100%;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
}
</style>
