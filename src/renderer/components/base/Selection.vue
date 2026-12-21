<template>
  <div class="content" :class="$style.select">
    <SelectRoot
      :model-value="internalValue"
      :disabled="disabled"
      @update:model-value="handleValueChange"
    >
      <SelectTrigger
        class="label-content"
        :class="$style.label"
        :aria-label="label || undefined"
      >
        <span class="label" :class="$style.valueText">
          <SelectValue :placeholder="placeholder">{{ label }}</SelectValue>
        </span>
        <span class="icon" :class="$style.icon">
          <ChevronDown :size="14" :stroke-width="2" aria-hidden="true" />
        </span>
      </SelectTrigger>
      <SelectPortal to="#root">
        <SelectContent
          class="selection-list scroll"
          :class="[$style.list, contentClass]"
          position="popper"
          :side-offset="4"
          :collision-padding="8"
        >
          <SelectViewport :class="$style.viewport">
            <SelectItem
              v-for="item in normalizedList"
              :key="item.encodedKey"
              :value="item.encodedKey"
              :class="$style.listItem"
            >
              <SelectItemText :class="$style.itemText">{{ item.label }}</SelectItemText>
              <SelectItemIndicator :class="$style.itemCheck">
                <Check :size="13" :stroke-width="2.4" aria-hidden="true" />
              </SelectItemIndicator>
            </SelectItem>
          </SelectViewport>
        </SelectContent>
      </SelectPortal>
    </SelectRoot>
  </div>
</template>

<script setup lang="ts">
import { computed } from '@common/utils/vueTools'
import {
  SelectContent,
  SelectItem,
  SelectItemIndicator,
  SelectItemText,
  SelectPortal,
  SelectRoot,
  SelectTrigger,
  SelectValue,
  SelectViewport,
} from 'radix-vue'
import { Check, ChevronDown } from '@lucide/vue'

type PrimitiveVal = string | number

interface NormalizedOption {
  raw: unknown
  value: PrimitiveVal
  encodedKey: string
  label: string
}

const EMPTY_KEY = '__LX_EMPTY__'

const encodeKey = (val: PrimitiveVal | undefined | null): string => {
  if (val === '' || val == null) return EMPTY_KEY
  return `${typeof val}:${String(val)}`
}

type SelectOption = Record<string, unknown> | PrimitiveVal

const props = withDefaults(defineProps<{
  list?: SelectOption[]
  modelValue: PrimitiveVal
  itemName?: string
  itemKey?: string
  placeholder?: string
  disabled?: boolean
  contentClass?: string
}>(), {
  list: () => [],
  itemName: '',
  itemKey: '',
  placeholder: '',
  disabled: false,
  contentClass: '',
})

const emit = defineEmits<{
  (e: 'update:modelValue', value: PrimitiveVal): void
  (e: 'change', item: unknown): void
}>()

const normalizedList = computed<NormalizedOption[]>(() => {
  return props.list.map((item: SelectOption) => {
    if (item !== null && typeof item === 'object') {
      const value = (props.itemKey ? item[props.itemKey] : item) as PrimitiveVal
      const labelSource = props.itemName ? item[props.itemName] : value
      return {
        raw: item,
        value,
        encodedKey: encodeKey(value),
        label: String(labelSource ?? ''),
      }
    }
    return {
      raw: item,
      value: item,
      encodedKey: encodeKey(item),
      label: String(item),
    }
  })
})

const internalValue = computed(() => encodeKey(props.modelValue))

const label = computed(() => {
  if (props.modelValue == null) return ''
  const matched = normalizedList.value.find(item => item.encodedKey === internalValue.value)
  if (matched) return matched.label
  return !props.itemName ? String(props.modelValue) : ''
})

const handleValueChange = (encodedKey: string) => {
  const matched = normalizedList.value.find(item => item.encodedKey === encodedKey)
  if (!matched) return
  if (matched.value === props.modelValue) return
  emit('update:modelValue', matched.value)
  emit('change', matched.raw)
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

@selection-height: 30px;

.select {
  display: inline-block;
  font-size: 13px;
  position: relative;
  width: var(--selection-width, 300px);
}

.label {
  width: 100%;
  border: 1px solid var(--ui-card-border);
  background-color: var(--ui-surface-muted);
  padding: 0 10px 0 12px;
  transition: background-color @transition-fast, border-color @transition-fast, box-shadow @transition-fast;
  height: @selection-height;
  line-height: 1.5;
  box-sizing: border-box;
  color: var(--color-font);
  border-radius: @radius-sm;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: space-between;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.03);
  user-select: none;
  outline: none;
  font-size: inherit;

  .valueText {
    flex: auto;
    text-align: left;
    .mixin-ellipsis-1();
    font-weight: 500;
  }

  .icon {
    flex: none;
    margin-left: 8px;
    .mixin-motion-icon-wrap();
    line-height: 0;
    transition: transform var(--motion-dur-fast) var(--motion-ease-out);
  }

  &[data-state='open'] {
    background-color: var(--ui-card-bg);
    border-color: var(--color-primary);

    .icon {
      transform: rotate(180deg);
    }
  }

  &:hover:not([data-disabled]) {
    background-color: var(--ui-hover-surface);
    border-color: var(--ui-card-border-strong);
  }

  &:focus-visible {
    box-shadow: 0 0 0 2.5px var(--color-primary-alpha-700);
  }

  &[data-disabled] {
    opacity: .45;
    cursor: not-allowed;
  }
}

.list {
  --select-shift: -4px;
  min-width: var(--radix-select-trigger-width);
  max-width: min(360px, 85vw);
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  z-index: 1200;
  border-radius: @radius-lg;
  overflow: hidden;
  max-height: min(320px, var(--radix-select-content-available-height, 320px));
  padding: 5px;
  box-sizing: border-box;
  transform-origin: var(--radix-select-content-transform-origin);
  .mixin-motion-overlay();
  animation: select-pop-in var(--motion-dur-fast) var(--motion-ease-snappy);

  &[data-side='top'] {
    --select-shift: 4px;
  }

  &[data-state='closed'] {
    animation: select-pop-out var(--motion-dur-quick) var(--motion-ease-exit) forwards;
  }
}

.viewport {
  max-height: inherit;
  overflow-y: auto;
}

.listItem {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  cursor: pointer;
  padding: 6px 10px;
  line-height: 1.4;
  font-size: 13px;
  outline: none;
  transition: background-color @transition-fast, color @transition-fast;
  background-color: transparent;
  border-radius: @radius-xs;
  margin: 1px 0;
  box-sizing: border-box;
  color: var(--color-font);
  user-select: none;
  font-weight: 500;

  &[data-highlighted] {
    background-color: var(--ui-hover-surface);
    color: var(--ym-ink);
  }

  &[data-state='checked'] {
    background-color: var(--color-primary-alpha-900);
    color: var(--color-primary);
    font-weight: 500;

    &[data-highlighted] {
      background-color: var(--color-primary-alpha-800);
    }
  }
}

.itemText {
  flex: auto;
  .mixin-ellipsis-1();
}

.itemCheck {
  flex: none;
  display: inline-flex;
  align-items: center;
  color: var(--color-primary);
}

@keyframes select-pop-in {
  from {
    opacity: 0;
    transform: scale(var(--motion-scale-popover)) translateY(var(--select-shift, -4px));
  }
  to {
    opacity: 1;
    transform: scale(1) translateY(0);
  }
}

@keyframes select-pop-out {
  from {
    opacity: 1;
    transform: scale(1) translateY(0);
  }
  to {
    opacity: 0;
    transform: scale(var(--motion-scale-close)) translateY(var(--select-shift, -4px));
  }
}
</style>
