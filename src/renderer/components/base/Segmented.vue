<template>
  <RadioGroupRoot
    ref="rootRef"
    :model-value="internalValue"
    :disabled="disabled"
    :aria-label="ariaLabel"
    :class="[$style.root, { [$style.disabled]: disabled, [$style.wrap]: wrap, [$style.hasPill]: pillReady }]"
    @update:model-value="handleValueChange"
  >
    <div
      v-show="pillReady"
      :class="[$style.slidingThumb, { [$style.thumbAnimate]: pillAnimate }]"
      :style="pillStyle"
      aria-hidden="true"
    />
    <RadioGroupItem
      v-for="item in normalizedList"
      :key="item.encodedKey"
      :data-seg-key="item.encodedKey"
      :value="item.encodedKey"
      :disabled="disabled || item.disabled"
      :class="$style.item"
    >
      <span :class="$style.label">{{ item.label }}</span>
    </RadioGroupItem>
  </RadioGroupRoot>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { RadioGroupItem, RadioGroupRoot } from 'radix-vue'

type PrimitiveVal = string | number

interface SegmentedItem {
  raw: unknown
  value: PrimitiveVal
  encodedKey: string
  label: string
  disabled?: boolean
}

const EMPTY_KEY = '__LX_EMPTY__'

const encodeKey = (val: PrimitiveVal | undefined | null): string => {
  if (val === '' || val == null) return EMPTY_KEY
  return `${typeof val}:${String(val)}`
}

type ListOption = Record<string, unknown> | PrimitiveVal

const props = withDefaults(defineProps<{
  modelValue: PrimitiveVal
  list: ListOption[]
  itemKey?: string
  itemLabel?: string
  disabled?: boolean
  wrap?: boolean
  ariaLabel?: string
}>(), {
  itemKey: 'id',
  itemLabel: 'label',
  disabled: false,
  wrap: true,
  ariaLabel: undefined,
})

const emit = defineEmits<{
  (e: 'update:modelValue', value: PrimitiveVal): void
  (e: 'change', value: PrimitiveVal): void
}>()

const rootRef = ref<{ $el?: HTMLElement } | HTMLElement | null>(null)
const pillLeft = ref(0)
const pillTop = ref(0)
const pillWidth = ref(0)
const pillHeight = ref(0)
const pillReady = ref(false)
const pillAnimate = ref(false)

let resizeObserver: ResizeObserver | null = null
let resizeRafId: number | null = null
let animateRafId: number | null = null

const normalizedList = computed<SegmentedItem[]>(() => {
  return props.list.map((item: ListOption) => {
    if (item !== null && typeof item === 'object') {
      const value = item[props.itemKey] as PrimitiveVal
      const label = String(item[props.itemLabel] ?? value ?? '')
      return {
        raw: item,
        value,
        encodedKey: encodeKey(value),
        label,
        disabled: Boolean(item.disabled),
      }
    }
    return {
      raw: item,
      value: item,
      encodedKey: encodeKey(item),
      label: String(item),
      disabled: false,
    }
  })
})

const internalValue = computed(() => encodeKey(props.modelValue))

const syncThumb = (animate: boolean) => {
  void nextTick(() => {
    const rootEl = (rootRef.value as { $el?: HTMLElement } | null)?.$el ?? rootRef.value
    if (!(rootEl instanceof HTMLElement)) {
      pillReady.value = false
      pillAnimate.value = false
      return
    }
    const items = Array.from(rootEl.querySelectorAll<HTMLElement>('[data-seg-key]'))
    const activeEl = items.find(el => el.dataset.segKey === internalValue.value)
    if (!activeEl) {
      pillReady.value = false
      pillAnimate.value = false
      return
    }
    const nextLeft = activeEl.offsetLeft
    const nextTop = activeEl.offsetTop
    const nextWidth = activeEl.offsetWidth
    const nextHeight = activeEl.offsetHeight
    const sameRow = Math.abs(pillTop.value - nextTop) < 2

    if (!animate || !pillReady.value || !sameRow) {
      pillAnimate.value = false
      pillLeft.value = nextLeft
      pillTop.value = nextTop
      pillWidth.value = nextWidth
      pillHeight.value = nextHeight
      pillReady.value = true
      void rootEl.offsetWidth
      return
    }

    pillAnimate.value = true
    if (animateRafId != null) cancelAnimationFrame(animateRafId)
    animateRafId = requestAnimationFrame(() => {
      animateRafId = null
      pillLeft.value = nextLeft
      pillTop.value = nextTop
      pillWidth.value = nextWidth
      pillHeight.value = nextHeight
    })
  })
}

const handleResize = () => {
  if (resizeRafId != null) return
  resizeRafId = requestAnimationFrame(() => {
    resizeRafId = null
    syncThumb(false)
  })
}

watch(() => props.modelValue, () => {
  syncThumb(true)
})

watch(() => props.list, () => {
  syncThumb(false)
}, { deep: true })

onMounted(() => {
  syncThumb(false)
  window.addEventListener('resize', handleResize, { passive: true })
  const rootEl = (rootRef.value as { $el?: HTMLElement } | null)?.$el ?? rootRef.value
  if (typeof ResizeObserver !== 'undefined' && rootEl instanceof HTMLElement) {
    resizeObserver = new ResizeObserver(handleResize)
    resizeObserver.observe(rootEl)
  }
  void document.fonts?.ready?.then(() => {
    syncThumb(false)
  })
})

onBeforeUnmount(() => {
  window.removeEventListener('resize', handleResize)
  resizeObserver?.disconnect()
  resizeObserver = null
  if (resizeRafId != null) cancelAnimationFrame(resizeRafId)
  if (animateRafId != null) cancelAnimationFrame(animateRafId)
})

const pillStyle = computed(() => ({
  transform: `translate3d(${pillLeft.value}px, ${pillTop.value}px, 0)`,
  width: `${pillWidth.value}px`,
  height: `${pillHeight.value}px`,
}))

const handleValueChange = (encoded: string) => {
  const matched = normalizedList.value.find(item => item.encodedKey === encoded)
  if (!matched) return
  if (matched.value === props.modelValue) return
  emit('update:modelValue', matched.value)
  emit('change', matched.value)
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.root {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 3px;
  border-radius: @radius-sm;
  background-color: var(--ui-surface-muted);
  border: 1px solid var(--ui-card-border);
  box-sizing: border-box;
  max-width: 100%;

  &.wrap {
    flex-wrap: wrap;
  }

  &.disabled {
    opacity: .5;
    pointer-events: none;
  }
}

.slidingThumb {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-xs;
  background-color: var(--ui-card-bg);
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.09);
  pointer-events: none;
  z-index: 0;
  contain: layout style;
  transition: none;
  .mixin-motion-crisp();

  &.thumbAnimate {
    transition:
      transform var(--motion-dur-seg) var(--motion-spring-12),
      width var(--motion-dur-seg) var(--motion-spring-12);
  }
}

.item {
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  padding: 4px 11px;
  min-height: 26px;
  border-radius: @radius-xs;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--color-font-label);
  cursor: pointer;
  outline: none;
  user-select: none;
  transition:
    background-color var(--motion-dur-fast-xs) ease,
    color var(--motion-dur-fast-xs) ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();
  .mixin-press-active(0.95);

  &:hover:not([data-disabled]):not([data-state='checked']) {
    color: var(--color-font);
    background-color: var(--ui-hover-surface);
  }

  &[data-state='checked'] {
    color: var(--color-primary);
    background-color: var(--ui-card-bg);
    box-shadow: 0 1px 3px rgba(0, 0, 0, 0.09);
  }

  .root.hasPill &[data-state='checked'] {
    background-color: transparent;
    box-shadow: none;
  }

  &[data-disabled] {
    opacity: .45;
    cursor: not-allowed;
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px var(--color-primary-alpha-600);
  }
}

.label {
  white-space: nowrap;
  line-height: 1.3;
}
</style>
