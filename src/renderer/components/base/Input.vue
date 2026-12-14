<template>
  <input
    ref="dom_input"
    :class="$style.input"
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
  border: 1px solid transparent;
  border-radius: @radius-sm;
  padding: 6px 10px;
  color: var(--color-font);
  outline: none;
  background-color: var(--color-primary-background);
  font-size: 13.5px;
  box-sizing: border-box;
  box-shadow: inset 0 1px 2px rgba(0, 0, 0, 0.04);
  transition: border-color @spring-snappy, box-shadow @spring-snappy, background-color @transition-fast;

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
    background-color: var(--color-primary-background-hover);
  }

  &:focus:not([disabled]) {
    background-color: var(--color-content-background);
    border-color: var(--color-primary);
    box-shadow: 0 0 0 3px var(--color-primary-alpha-700), inset 0 1px 1px rgba(0, 0, 0, 0.03);
  }
}

.min {
  padding: 3px 8px;
  font-size: 12px;
  border-radius: @radius-xs;
}
</style>
