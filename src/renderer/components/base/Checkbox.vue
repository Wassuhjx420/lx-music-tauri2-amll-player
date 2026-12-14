<template>
  <div :class="$style.checkbox">
    <input
      :id="id" ref="dom_input" :type="need ? 'radio' : 'checkbox'" :aria-hidden="true" :checked="checked"
      :class="$style.input" :disabled="disabled" :value="value" :name="name" @input="handleInput($event.target.checked)"
    >
    <label :for="id" :class="$style.content">
      <div
        :class="[$style.container, { [$style.circle]: need }]"
        :role="need ? 'radio' : 'checkbox'"
        tabindex="0"
        :aria-label="ariaLabel || label"
        :aria-checked="checked"
        :aria-disabled="disabled"
        @keydown.enter.space.stop.prevent="handleToggle"
      >
        <svg :class="$style.icon" viewBox="0 0 16 16" fill="none" aria-hidden="true">
          <path d="M3.6 8.3L6.6 11.2L12.4 4.8" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </div>
      <slot v-if="label == null" />
      <span v-else :class="$style.label">
        {{ label }}
      </span>
    </label>
  </div>
</template>

<script>
export default {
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
  data() {
    return {
      checked: false,
    }
  },
  watch: {
    modelValue(n) {
      this.setValue(n)
    },
  },
  mounted() {
    this.setValue(this.modelValue)
  },
  methods: {
    handleInput(checked) {
      let modelValue
      if (Array.isArray(this.modelValue)) {
        modelValue = [...this.modelValue]
        if (checked) modelValue.push(this.value)
        else {
          const index = modelValue.indexOf(this.value)
          if (index > -1) modelValue.splice(index, 1)
        }
      } else {
        if (typeof this.modelValue == 'boolean') {
          modelValue = checked
        } else modelValue = checked ? this.value : ''
      }
      this.$emit('update:modelValue', modelValue)
      this.$emit('change', modelValue)
    },
    setValue(value) {
      let checked
      if (Array.isArray(value)) {
        checked = value.includes(this.value)
      } else {
        if (typeof this.modelValue == 'boolean') {
          checked = this.modelValue
        } else if (value == null) checked = this.modelValue != ''
        else checked = this.modelValue == this.value
      }
      if (this.checked == checked) return
      this.checked = checked
    },
    handleToggle(event) {
      event.lx_handled = true
      if (this.need) {
        if (this.$refs.dom_input.checked) return
        this.$refs.dom_input.checked = true
        this.handleInput(true)
      } else {
        this.$refs.dom_input.checked = !this.$refs.dom_input.checked
        this.handleInput(this.$refs.dom_input.checked)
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
}

.input {
  display: none;

  &[disabled] {
    + .content {
      opacity: .45;
      .container, .label {
        cursor: not-allowed;
      }
    }
  }

  &:checked {
    + .content {
      .container {
        background-color: var(--color-primary);
        border-color: var(--color-primary);
        box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.38), 0 1px 4px var(--color-primary-alpha-600);

        .icon {
          transform: scale(1);
          opacity: 1;
        }
      }
    }
  }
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
  border-radius: 5.5px;
  border: 1.5px solid rgba(128, 128, 128, 0.42);
  background-color: rgba(128, 128, 128, 0.06);
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: center;
  color: #fff;
  outline: none;
  box-sizing: border-box;
  transition: transform @spring-snappy, background-color @spring-snappy, border-color @spring-snappy, box-shadow @spring-snappy;

  &.circle {
    border-radius: 50%;
  }

  &:hover {
    border-color: var(--color-primary);
    background-color: var(--color-primary-alpha-900);
  }

  &:active {
    transform: scale(0.88);
    transition-duration: 80ms;
  }
}

.icon {
  width: 13px;
  height: 13px;
  transform: scale(0.45);
  opacity: 0;
  transition: transform @spring-bouncy, opacity 140ms ease;
}

.label {
  flex: auto;
  margin-left: 7px;
  line-height: 1.4;
  cursor: pointer;
  font-size: 13px;
}
</style>
