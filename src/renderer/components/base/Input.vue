<template>
  <input
    ref="dom_input"
    :class="[$style.input, { [$style.min]: min }]"
    :type="type"
    :placeholder="placeholder"
    :value="modelValue"
    :disabled="disabled"
    tabindex="0"
    @input="handleInput"
    @change="$emit('change', $event.target.value.trim())"
    @keyup.enter="$emit('submit', $event.target.value.trim())"
    @contextmenu="handleContextMenu"
  >
</template>

<script>
import { clipboardReadText } from '@common/utils/electron'

export default {
  props: {
    placeholder: {
      type: String,
      default: '',
    },
    disabled: {
      type: Boolean,
      default: false,
    },
    min: {
      type: Boolean,
      default: false,
    },
    modelValue: {
      type: [String, Number],
      default: '',
    },
    type: {
      type: String,
      default: 'text',
    },
    trim: {
      type: Boolean,
      default: true,
    },
    stopContentEventPropagation: {
      type: Boolean,
      default: true,
    },
    autoPaste: {
      type: Boolean,
      default: true,
    },
  },
  emits: ['update:modelValue', 'submit', 'change'],
  methods: {
    handleInput(event) {
      let value = event.target.value
      if (this.trim) {
        value = value.trim()
        event.target.value = value
      }
      this.$emit('update:modelValue', value)
    },
    focus() {
      this.$refs.dom_input.focus()
    },
    async handleContextMenu(event) {
      if (this.stopContentEventPropagation) event.stopPropagation()
      if (!this.autoPaste) return
      let dom_input = this.$refs.dom_input
      if (dom_input.selectionStart === null) return
      const start = dom_input.selectionStart
      const end = dom_input.selectionEnd
      let str = await clipboardReadText()
      str = str.trim()
      str = str.replace(/\t|\r\n|\n|\r/g, ' ')
      str = str.replace(/\s+/g, ' ')
      const text = dom_input.value
      const value = text.substring(0, start) + str + text.substring(end, text.length)
      dom_input.value = value
      this.$emit('update:modelValue', value)
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.input {
  display: inline-block;
  border: 1px solid var(--ui-card-border);
  border-radius: @radius-sm;
  padding: 6px 10px;
  color: var(--color-font);
  outline: none;
  background-color: var(--ui-surface-muted);
  font-size: 13px;
  line-height: 1.4;
  box-sizing: border-box;
  transition: border-color @spring-snappy, box-shadow @spring-snappy, background-color @transition-fast;

  &::placeholder {
    color: var(--color-font-label);
    opacity: .85;
  }

  &::-webkit-outer-spin-button,
  &::-webkit-inner-spin-button {
    -webkit-appearance: none;
    margin: 0;
  }

  &[disabled] {
    opacity: .45;
    cursor: not-allowed;
  }

  &:hover:not([disabled]) {
    border-color: var(--ui-card-border-strong);
    background-color: var(--ui-hover-surface);
  }

  &:focus-visible:not([disabled]),
  &:focus:not([disabled]) {
    background-color: var(--ui-card-bg);
    border-color: var(--color-primary);
    box-shadow: 0 0 0 3px var(--color-primary-alpha-800);
  }
}

.min {
  padding: 4px 8px;
  font-size: 12px;
  border-radius: @radius-xs;
}
</style>
