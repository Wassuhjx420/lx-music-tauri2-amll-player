<template>
  <SliderRoot
    ref="rootRef"
    :model-value="[currentValue]"
    :min="min"
    :max="max"
    :step="step"
    :disabled="disabled"
    :class="[$style.sliderContent, { [$style.disabled]: disabled, [$style.dragging]: dragging }, className]"
    @update:model-value="handleValueChange"
  >
    <SliderTrack :class="$style.slider">
      <SliderRange :class="$style.sliderRange" />
    </SliderTrack>
    <SliderThumb :class="$style.sliderThumb">
      <span :class="$style.thumbVisual" />
    </SliderThumb>
  </SliderRoot>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from '@common/utils/vueTools'
import { SliderRange, SliderRoot, SliderThumb, SliderTrack } from 'radix-vue'
import { bindDrag } from '@renderer/utils/springMotion'

const props = withDefaults(defineProps<{
  className?: string
  value?: number
  modelValue?: number
  min: number
  max: number
  step?: number
  disabled?: boolean
}>(), {
  className: '',
  value: undefined,
  modelValue: undefined,
  step: 1,
  disabled: false,
})

const emit = defineEmits<{
  (e: 'change', value: number): void
  (e: 'update:modelValue', value: number): void
}>()

const rootRef = ref<{ $el?: HTMLElement } | HTMLElement | null>(null)
const dragging = ref(false)
let disposeDrag: (() => void) | null = null

const currentValue = computed(() => {
  const val = props.modelValue ?? props.value ?? props.min
  if (val < props.min) return props.min
  if (val > props.max) return props.max
  return val
})

const handleValueChange = (values: number[] | undefined) => {
  if (props.disabled || !values || values.length === 0) return
  const next = Number(values[0].toFixed(10))
  emit('update:modelValue', next)
  emit('change', next)
}

onMounted(() => {
  const el = (rootRef.value as { $el?: HTMLElement } | null)?.$el ?? rootRef.value
  if (!(el instanceof HTMLElement)) return
  disposeDrag = bindDrag(el, {
    native: true,
    axis: 'x',
    focusOnStart: false,
    enabled: () => !props.disabled,
    start() {
      dragging.value = true
    },
    end() {
      dragging.value = false
    },
  })
})

onBeforeUnmount(() => {
  disposeDrag?.()
  disposeDrag = null
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.sliderContent {
  flex: none;
  position: relative;
  width: 100px;
  height: 20px;
  display: flex;
  align-items: center;
  user-select: none;
  touch-action: none;
  cursor: pointer;
  opacity: .85;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);

  &:hover,
  &:focus-within,
  &.dragging {
    opacity: 1;

    .slider {
      transform: scaleY(1.45);
    }

    .thumbVisual {
      transform: scale(1);
      opacity: 1;
    }
  }

  &.dragging {
    cursor: grabbing;

    .thumbVisual {
      transform: scale(1.22);
      box-shadow: 0 0 0 4px var(--color-primary-alpha-800), 0 2px 6px rgba(0, 0, 0, 0.28);
    }
  }

  &.disabled {
    opacity: .35;
    cursor: not-allowed;

    .sliderThumb {
      cursor: not-allowed;
    }
  }
}

.slider {
  position: relative;
  flex-grow: 1;
  height: 4px;
  border-radius: @radius-pill;
  overflow: hidden;
  transform-origin: center center;
  background-color: var(--color-primary-alpha-700);
  transition: transform var(--motion-dur-fast) var(--motion-ease-out), background-color var(--motion-dur-fast) var(--motion-ease-out);
}

.sliderRange {
  position: absolute;
  height: 100%;
  border-radius: @radius-pill;
  background-color: var(--color-button-font);
}

.sliderThumb {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  outline: none;
  cursor: grab;

  &:hover .thumbVisual {
    transform: scale(1.12);
  }

  &:focus-visible .thumbVisual {
    transform: scale(1.12);
    box-shadow: 0 0 0 3px var(--color-primary-alpha-700), 0 1px 4px rgba(0, 0, 0, 0.25);
  }
}

.thumbVisual {
  display: block;
  width: 12px;
  height: 12px;
  border-radius: @radius-pill;
  background-color: #fff;
  border: 1.5px solid var(--color-primary);
  box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25);
  opacity: .9;
  transform: scale(0.84);
  .mixin-motion-crisp();
  transition:
    transform var(--motion-dur-press) var(--motion-spring-30),
    opacity var(--motion-dur-quick) var(--motion-ease-out);
}
</style>
