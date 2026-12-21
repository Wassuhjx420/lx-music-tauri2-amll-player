<template>
  <div v-if="need" :class="[$style.checkbox, { [$style.disabled]: disabled }]">
    <input
      :id="id"
      ref="dom_input"
      type="radio"
      :aria-hidden="true"
      :checked="checked"
      :class="$style.input"
      :disabled="disabled"
      :value="value"
      :name="name"
      @input="handleInput($event.target.checked)"
    >
    <label :for="id" :class="$style.content">
      <div
        :class="[$style.container, $style.circle, { [$style.checked]: checked }]"
        role="radio"
        tabindex="0"
        :aria-label="ariaLabel || label"
        :aria-checked="checked"
        :aria-disabled="disabled"
        @keydown.enter.space.stop.prevent="handleToggle"
      >
        <span :class="$style.radioDot" />
      </div>
      <slot v-if="label == null" />
      <span v-else :class="$style.label">
        {{ label }}
      </span>
    </label>
  </div>
  <div v-else :class="[$style.checkbox, { [$style.disabled]: disabled }]">
    <div :class="$style.content">
      <CheckboxRoot
        :id="id"
        :checked="checked"
        :disabled="disabled"
        :name="name"
        :aria-label="ariaLabel || label"
        :class="[$style.container, $style.radixBox, { [$style.checked]: checked }]"
        @update:checked="handleInput"
      >
        <CheckboxIndicator :class="$style.indicator">
          <Check :size="11" :stroke-width="2.8" aria-hidden="true" />
        </CheckboxIndicator>
      </CheckboxRoot>
      <label :for="id" :class="$style.labelWrap">
        <slot v-if="label == null" />
        <span v-else :class="$style.label">
          {{ label }}
        </span>
      </label>
    </div>
  </div>
</template>

<script>
import { CheckboxIndicator, CheckboxRoot } from 'radix-vue'
import { Check } from '@lucide/vue'

export default {
  components: {
    CheckboxRoot,
    CheckboxIndicator,
    Check,
  },
  props: {
    modelValue: {
      type: [String, Boolean, Number, Array],
      required: true,
    },
    value: {
      type: [String, Boolean, Number, Array],
      default: undefined,
    },
    id: {
      type: String,
      required: true,
    },
    name: {
      type: String,
      default: undefined,
    },
    need: {
      type: Boolean,
      default: false,
    },
    ariaLabel: {
      type: String,
      default: undefined,
    },
    label: {
      type: String,
      default: undefined,
    },
    disabled: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['update:modelValue', 'change'],
  computed: {
    checked() {
      if (Array.isArray(this.modelValue)) {
        return this.modelValue.includes(this.value)
      }
      if (typeof this.modelValue === 'boolean') {
        return this.modelValue
      }
      if (this.value == null) return this.modelValue != ''
      return this.modelValue == this.value
    },
  },
  methods: {
    handleInput(checked) {
      if (this.disabled) return
      let modelValue
      if (Array.isArray(this.modelValue)) {
        modelValue = [...this.modelValue]
        if (checked) {
          if (!modelValue.includes(this.value)) modelValue.push(this.value)
        } else {
          const index = modelValue.indexOf(this.value)
          if (index > -1) modelValue.splice(index, 1)
        }
      } else if (typeof this.modelValue === 'boolean') {
        modelValue = Boolean(checked)
      } else {
        modelValue = checked ? this.value : ''
      }
      this.$emit('update:modelValue', modelValue)
      this.$emit('change', modelValue)
    },
    handleToggle(event) {
      if (this.disabled) return
      event.lx_handled = true
      if (this.need) {
        if (this.$refs.dom_input.checked) return
        this.$refs.dom_input.checked = true
        this.handleInput(true)
      }
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.checkbox {
  display: inline-block;
  user-select: none;

  &.disabled {
    opacity: .45;

    .container,
    .label,
    .labelWrap,
    .content {
      cursor: not-allowed;
    }
  }
}

.input {
  display: none;
}

.content {
  display: inline-flex;
  align-items: center;
  cursor: pointer;
}

.container {
  flex: none;
  position: relative;
  width: 16px;
  height: 16px;
  padding: 0;
  border-radius: 5.5px;
  border: 1.5px solid rgba(128, 128, 128, 0.42);
  background-color: rgba(128, 128, 128, 0.06);
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: #fff;
  outline: none;
  box-sizing: border-box;
  transition: background-color 160ms ease, border-color 160ms ease, box-shadow 160ms ease;

  &.circle {
    border-radius: 50%;
  }

  &.checked,
  &[data-state='checked'] {
    background-color: var(--color-primary);
    border-color: var(--color-primary);
    box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.38), 0 1px 4px var(--color-primary-alpha-600);

    .radioDot {
      transform: scale(1);
      opacity: 1;
    }
  }

  &:hover:not([disabled]) {
    border-color: var(--color-primary);
    background-color: var(--color-primary-alpha-900);

    &.checked,
    &[data-state='checked'] {
      background-color: var(--color-primary-dark-100);
    }
  }

  &:focus-visible {
    box-shadow: 0 0 0 2.5px var(--color-primary-alpha-700);
  }
}

.indicator {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-accent-ink, #fff);
  line-height: 0;
}

.radioDot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background-color: var(--ym-accent-ink, #fff);
  transform: scale(0.35);
  opacity: 0;
  transition: transform 140ms ease, opacity 140ms ease;
}

.labelWrap {
  display: inline-flex;
  align-items: center;
  cursor: pointer;
}

.label {
  flex: auto;
  margin-left: 7px;
  line-height: 1.4;
  cursor: pointer;
  font-size: 13px;
}
</style>
