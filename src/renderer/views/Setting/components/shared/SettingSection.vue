<template>
  <section :id="id" :class="$style.section">
    <header v-if="title || $slots.header || $slots.actions" :class="$style.header">
      <div :class="$style.titleWrap">
        <h3 v-if="title" :class="$style.title">{{ title }}</h3>
        <span
          v-if="tip"
          :class="$style.tipIcon"
          :aria-label="tip"
        >
          <HelpCircle :size="14" :stroke-width="2" aria-hidden="true" />
        </span>
        <slot name="header" />
      </div>
      <div v-if="$slots.actions" :class="$style.actions">
        <slot name="actions" />
      </div>
    </header>
    <p v-if="description" :class="$style.description">{{ description }}</p>
    <div :class="[$style.card, { [$style.padded]: padded }]">
      <slot />
    </div>
  </section>
</template>

<script setup lang="ts">
import { HelpCircle } from '@lucide/vue'

withDefaults(defineProps<{
  id?: string
  title?: string
  description?: string
  tip?: string
  padded?: boolean
}>(), {
  id: undefined,
  title: undefined,
  description: undefined,
  tip: undefined,
  padded: false,
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.section {
  display: flex;
  flex-direction: column;
  margin-bottom: 18px;

  &:last-child {
    margin-bottom: 0;
  }
}

.header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 14px;
  padding: 0 4px 7px;
}

.titleWrap {
  flex: 1 1 260px;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.title {
  margin: 0;
  font-size: 15.5px;
  font-weight: 700;
  letter-spacing: -0.015em;
  color: var(--ym-ink);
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

.actions {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.description {
  margin: 0 4px 8px;
  font-size: 12px;
  line-height: 1.5;
  color: var(--color-font-label);
}

.card {
  border-radius: 18px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  box-shadow: none;
  overflow: hidden;

  &.padded {
    padding: 16px 18px;
  }
}
</style>
