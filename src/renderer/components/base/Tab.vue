<template>
  <TabsRoot
    :model-value="internalValue"
    :class="[$style.tabWrapper, $style[align]]"
    @update:model-value="handleToggle"
  >
    <TabsList ref="listRef" :class="[$style.list, $style[align], { [$style.single]: normalizedList.length <= 1 }]">
      <!-- 流体滑动胶囊高亮块 -->
      <div
        v-show="pillVisible && normalizedList.length > 1"
        :class="[$style.slidingPill, { [$style.pillAnimate]: pillAnimate }]"
        :style="pillStyle"
      />
      <TabsTrigger
        v-for="(item, index) in normalizedList"
        :key="item.encodedKey"
        :ref="el => setItemRef(el, index, item.encodedKey)"
        :value="item.encodedKey"
        :class="[$style.listItem, { [$style.active]: item.rawValue == modelValue }]"
        :aria-label="item.label"
        ignore-tip
      >
        <span :class="$style.label">{{ item.label }}</span>
      </TabsTrigger>
    </TabsList>
  </TabsRoot>
</template>

<script>
import { ref, watch, nextTick, onMounted, onBeforeUnmount, computed } from '@common/utils/vueTools'
import { TabsList, TabsRoot, TabsTrigger } from 'radix-vue'

const EMPTY_KEY = '__LX_EMPTY__'
const encodeKey = val => {
  if (val === '' || val == null) return EMPTY_KEY
  return `${typeof val}:${String(val)}`
}

export default {
  components: {
    TabsRoot,
    TabsList,
    TabsTrigger,
  },
  props: {
    list: {
      type: Array,
      default() {
        return []
      },
    },
    align: {
      type: String,
      default: 'left',
    },
    itemKey: {
      type: String,
      default: 'id',
    },
    itemLabel: {
      type: String,
      default: 'label',
    },
    modelValue: {
      type: [String, Number],
      default: '',
    },
  },
  emits: ['update:modelValue', 'change'],
  setup(props, { emit }) {
    const listRef = ref(null)
    const itemRefs = new Map()
    const pillLeft = ref(0)
    const pillWidth = ref(0)
    const pillVisible = ref(false)
    const pillAnimate = ref(false)
    let resizeObserver = null
    let animateRafId = null

    const normalizedList = computed(() => {
      return props.list.map(item => {
        const rawValue = item[props.itemKey]
        return {
          raw: item,
          rawValue,
          encodedKey: encodeKey(rawValue),
          label: item[props.itemLabel],
        }
      })
    })

    const internalValue = computed(() => encodeKey(props.modelValue))

    const setItemRef = (el, _index, encodedKey) => {
      const domEl = el?.$el ?? el
      if (domEl instanceof HTMLElement) {
        itemRefs.set(encodedKey, domEl)
      } else {
        itemRefs.delete(encodedKey)
      }
    }

    const updatePillPosition = (animate = false) => {
      void nextTick(() => {
        const activeEl = itemRefs.get(internalValue.value)
        const listEl = listRef.value?.$el ?? listRef.value
        if (!activeEl || !listEl) {
          pillVisible.value = false
          pillAnimate.value = false
          return
        }

        const nextLeft = activeEl.offsetLeft
        const nextWidth = activeEl.offsetWidth

        if (!animate || !pillVisible.value) {
          // Snap geometry synchronously without animation on first paint / resize
          pillAnimate.value = false
          pillLeft.value = nextLeft
          pillWidth.value = nextWidth
          pillVisible.value = true
          void listEl.offsetWidth
          return
        }

        pillAnimate.value = true
        if (animateRafId != null) cancelAnimationFrame(animateRafId)
        animateRafId = requestAnimationFrame(() => {
          animateRafId = null
          pillLeft.value = nextLeft
          pillWidth.value = nextWidth
        })
      })
    }

    watch(() => props.modelValue, () => {
      updatePillPosition(true)
    })

    watch(() => props.list, () => {
      updatePillPosition(false)
    }, { deep: true })

    let resizeRafId = null
    const handleResize = () => {
      if (resizeRafId != null) return
      resizeRafId = requestAnimationFrame(() => {
        resizeRafId = null
        updatePillPosition(false)
      })
    }

    onMounted(() => {
      updatePillPosition(false)
      window.addEventListener('resize', handleResize, { passive: true })
      const listEl = listRef.value?.$el ?? listRef.value
      if (typeof ResizeObserver !== 'undefined' && listEl instanceof HTMLElement) {
        resizeObserver = new ResizeObserver(handleResize)
        resizeObserver.observe(listEl)
      }
      void document.fonts?.ready?.then(() => {
        updatePillPosition(false)
      })
    })

    onBeforeUnmount(() => {
      window.removeEventListener('resize', handleResize)
      resizeObserver?.disconnect()
      resizeObserver = null
      if (resizeRafId != null) {
        cancelAnimationFrame(resizeRafId)
        resizeRafId = null
      }
      if (animateRafId != null) {
        cancelAnimationFrame(animateRafId)
        animateRafId = null
      }
      itemRefs.clear()
    })

    const pillStyle = computed(() => {
      return {
        transform: `translate3d(${pillLeft.value}px, 0, 0)`,
        width: `${pillWidth.value}px`,
      }
    })

    const handleToggle = encodedKey => {
      const matched = normalizedList.value.find(item => item.encodedKey === encodedKey)
      if (!matched || matched.rawValue == props.modelValue) return
      emit('update:modelValue', matched.rawValue)
      emit('change', matched.rawValue)
    }

    return {
      listRef,
      normalizedList,
      internalValue,
      setItemRef,
      pillStyle,
      pillVisible,
      pillAnimate,
      handleToggle,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.tabWrapper {
  position: relative;
  width: auto;
  max-width: 100%;
  display: flex;

  &.left {
    justify-content: flex-start;
  }
  &.center {
    width: 100%;
    justify-content: center;
  }
  &.right {
    width: 100%;
    justify-content: flex-end;
  }
}

.list {
  position: relative;
  display: inline-flex;
  flex-flow: row nowrap;
  font-size: 12.5px;
  gap: 2px;
  padding: 2px;
  border-radius: @radius-pill;
  background-color: var(--ui-surface-muted);
  border: 1px solid var(--ui-card-border);
  align-items: center;
  box-sizing: border-box;

  &.single {
    padding: 0;
    border: none;
    background-color: transparent;

    .listItem {
      height: 30px;
      padding: 0 14px;
      background-color: var(--ui-card-bg);
      border: 1px solid var(--ui-card-border);
    }
  }
}

// 流体滑动胶囊高亮块
.slidingPill {
  position: absolute;
  top: 50%;
  left: 0;
  margin-top: -13px;
  height: 26px;
  border-radius: @radius-pill;
  background-color: var(--ym-floating);
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.08);
  pointer-events: none;
  z-index: 0;
  transition: none;
  .mixin-motion-crisp();

  &.pillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      opacity var(--motion-dur-quick) var(--motion-ease-out);
  }
}

:global(html.theme-dark) .slidingPill {
  background-color: var(--ym-raised);
  box-shadow: 0 2px 6px rgba(0, 0, 0, 0.28);
}

.listItem {
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: none;
  background: transparent;
  padding: 4px 13px;
  height: 26px;
  border-radius: @radius-pill;
  cursor: pointer;
  color: var(--color-font-label);
  font-size: inherit;
  font-weight: 600;
  letter-spacing: -0.005em;
  outline: none;
  user-select: none;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: var(--color-font);
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px var(--color-primary-alpha-700);
  }

  &.active,
  &[data-state='active'] {
    color: var(--color-primary);
    cursor: default;
    font-weight: 600;
  }
}

.label {
  display: block;
  white-space: nowrap;
}
</style>
