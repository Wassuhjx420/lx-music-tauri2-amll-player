<template>
  <button
    type="button"
    :class="[$style.btn, $style[variant], { [$style.min]: min, [$style.outline]: outline }]"
    tabindex="0"
    :disabled="disabled"
  >
    <slot />
  </button>
</template>

<script>
export default {
  props: {
    min: {
      type: Boolean,
    },
    outline: {
      type: Boolean,
      default: false,
    },
    variant: {
      type: String,
      default: 'default',
    },
    disabled: {
      type: Boolean,
      default: false,
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  border: 1px solid transparent;
  border-radius: @radius-sm;
  cursor: pointer;
  padding: 7px 15px;
  color: var(--color-button-font);
  outline: none;
  background-color: var(--color-button-background);
  font-size: 13px;
  font-weight: 500;
  letter-spacing: -0.01em;
  box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.22), 0 1px 2px rgba(0, 0, 0, 0.04);
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    border-color var(--motion-dur-fast-xs) ease,
    box-shadow var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.95);
  user-select: none;

  &[disabled] {
    opacity: .45;
    cursor: not-allowed;
    box-shadow: none;
    transform: none !important;
  }

  &.primary {
    background-color: var(--color-primary);
    color: var(--ym-accent-ink, #fff);
    box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.28), 0 2px 6px var(--color-primary-alpha-700);

    &:not([disabled]):hover {
      background-color: var(--color-primary-dark-100);
    }

    &:not([disabled]):active {
      background-color: var(--color-primary-dark-200);
    }
  }

  &.outline {
    background-color: transparent;
    border-color: var(--color-primary-alpha-600);
    box-shadow: none;
  }

  &.ghost {
    background-color: transparent;
    border-color: transparent;
    box-shadow: none;
  }

  &.danger {
    background-color: rgba(239, 68, 68, 0.12);
    border-color: rgba(239, 68, 68, 0.25);
    color: #dc2626;
    box-shadow: none;

    &:not([disabled]):hover {
      background-color: rgba(239, 68, 68, 0.2);
    }
  }

  &:not([disabled]):not(.primary):not(.danger):hover {
    background-color: var(--color-button-background-hover);
  }

  &:not([disabled]):not(.primary):not(.danger):active {
    background-color: var(--color-button-background-active);
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.1);
  }

  &:focus-visible {
    box-shadow: 0 0 0 2.5px var(--color-primary-alpha-700);
  }
}

.min {
  padding: 4px 11px;
  font-size: 12px;
  border-radius: @radius-xs;
}
</style>
