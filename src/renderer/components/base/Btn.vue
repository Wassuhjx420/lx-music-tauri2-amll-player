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
  border-radius: 10px;
  cursor: pointer;
  padding: 7px 15px;
  color: var(--color-button-font);
  outline: none;
  background-color: var(--color-button-background);
  font-size: 13px;
  font-weight: 600;
  letter-spacing: -0.01em;
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    border-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    opacity var(--motion-dur-fast-xs) ease;
  user-select: none;

  &[disabled] {
    opacity: .42;
    cursor: not-allowed;
  }

  &.primary {
    background-color: var(--color-primary);
    color: var(--ym-accent-ink, #fff);

    &:not([disabled]):hover {
      background-color: var(--color-primary-dark-100);
    }

    &:not([disabled]):active {
      background-color: var(--color-primary-dark-200);
    }
  }

  &.outline {
    background-color: transparent;
    border-color: var(--ym-line-strong, var(--color-primary-alpha-600));
  }

  &.ghost {
    background-color: transparent;
    border-color: transparent;
  }

  &.danger {
    background-color: rgba(239, 68, 68, 0.12);
    border-color: rgba(239, 68, 68, 0.25);
    color: #ef4444;

    &:not([disabled]):hover {
      background-color: rgba(239, 68, 68, 0.2);
    }
  }

  &:not([disabled]):not(.primary):not(.danger):hover {
    background-color: var(--color-button-background-hover);
  }

  &:not([disabled]):not(.primary):not(.danger):active {
    background-color: var(--color-button-background-active);
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px var(--ym-line-strong, var(--color-primary-alpha-700));
  }
}

.min {
  padding: 4px 11px;
  font-size: 12px;
  border-radius: @radius-xs;
}
</style>
