<template>
  <div :class="[$style.wrapper, { [$style.disabled]: disabled }]">
    <SwitchRoot
      :id="id"
      :checked="modelValue"
      :disabled="disabled"
      :aria-label="ariaLabel || label"
      :class="$style.root"
      @update:checked="handleCheckedChange"
    >
      <SwitchThumb :class="$style.thumb" />
    </SwitchRoot>
    <label v-if="label != null || $slots.default" :for="id" :class="$style.label">
      <slot>{{ label }}</slot>
    </label>
  </div>
</template>

<script setup lang="ts">
import { SwitchRoot, SwitchThumb } from 'radix-vue'

const props = withDefaults(defineProps<{
  modelValue: boolean
  id?: string
  label?: string
  ariaLabel?: string
  disabled?: boolean
}>(), {
  id: undefined,
  label: undefined,
  ariaLabel: undefined,
  disabled: false,
})

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void
  (e: 'change', value: boolean): void
}>()

const handleCheckedChange = (checked: boolean) => {
  if (props.disabled) return
  emit('update:modelValue', checked)
  emit('change', checked)
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.wrapper {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  user-select: none;

  &.disabled {
    opacity: .45;

    .root,
    .label {
      cursor: not-allowed;
    }
  }
}

.root {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 44px;
  height: 26px;
  padding: 3px;
  border: none;
  border-radius: @radius-pill;
  background-color: var(--ym-raised);
  cursor: pointer;
  outline: none;
  box-sizing: border-box;
  flex-shrink: 0;
  contain: layout style;
  transition: background-color var(--motion-dur-toggle) var(--motion-spring-20), box-shadow var(--motion-dur-fast-xs) ease;

  &:hover:not([data-disabled]) {
    background-color: var(--ym-hover);
  }

  // YesPlayMusic Toggle press stretch (20px -> 24px anchored at outer edge)
  &:active:not([data-disabled]) .thumb {
    width: 24px;
  }

  &[data-state='checked'] {
    background-color: var(--color-primary);

    &:hover:not([data-disabled]) {
      background-color: var(--color-primary-dark-100);
    }

    .thumb {
      background-color: var(--ym-accent-ink, #fff);
      transform: translate3d(18px, 0, 0);
    }

    &:active:not([data-disabled]) .thumb {
      width: 24px;
      transform: translate3d(14px, 0, 0);
    }
  }

  &:focus-visible {
    box-shadow: 0 0 0 3px var(--color-primary-alpha-700);
  }
}

.thumb {
  position: absolute;
  left: 3px;
  top: 3px;
  display: block;
  width: 20px;
  height: 20px;
  border-radius: @radius-pill;
  background-color: #fff;
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.22);
  transform: translate3d(0, 0, 0);
  transition:
    transform var(--motion-dur-toggle) var(--motion-spring-20),
    width var(--motion-dur-fast-xs) var(--motion-ease-press-down),
    background-color var(--motion-dur-toggle) var(--motion-ease-out-cubic);
  .mixin-motion-crisp();
  will-change: transform;
}

.label {
  font-size: 13px;
  line-height: 1.4;
  color: var(--color-font);
  cursor: pointer;
}
</style>
