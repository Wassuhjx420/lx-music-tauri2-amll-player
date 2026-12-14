<template>
  <button
    :class="[$style.btn, {[$style.min]: min}, {[$style.outline]: outline}]"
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
  border: none;
  border-radius: @radius-sm;
  cursor: pointer;
  padding: 8px 16px;
  color: var(--color-button-font);
  outline: none;
  background-color: var(--color-button-background);
  font-size: 13.5px;
  font-weight: 500;
  letter-spacing: -0.01em;
  box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.22), 0 1px 2px rgba(0, 0, 0, 0.04);
  transition: transform @spring-snappy, background-color @transition-fast, box-shadow @transition-fast;
  user-select: none;

  &[disabled] {
    opacity: .45;
    cursor: not-allowed;
    box-shadow: none;
    transform: none !important;
  }

  &.outline {
    background-color: transparent;
    border: 1px solid var(--color-primary-alpha-600);
    box-shadow: none;
  }

  &:not([disabled]):hover {
    background-color: var(--color-button-background-hover);
  }

  &:not([disabled]):active {
    background-color: var(--color-button-background-active);
    transform: scale(0.96);
    transition-duration: 80ms;
    box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.1);
  }
}

.min {
  padding: 4px 10px;
  font-size: 12px;
  border-radius: @radius-xs;
}
</style>
