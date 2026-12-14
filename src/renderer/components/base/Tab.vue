<template>
  <div ref="containerRef" :class="[$style.tabWrapper, $style[align]]">
    <ul :class="[$style.list, $style[align]]" role="tablist">
      <!-- 流体滑动胶囊高亮块 -->
      <div
        v-show="pillVisible"
        :class="$style.slidingPill"
        :style="pillStyle"
      />
      <li
        v-for="(item, index) in list"
        :key="item[itemKey]"
        :ref="el => setItemRef(el, index, item[itemKey])"
        :class="[$style.listItem, {[$style.active]: modelValue == item[itemKey]}]"
        tabindex="-1"
        role="tab"
        :aria-label="item[itemLabel]"
        ignore-tip
        :aria-selected="modelValue == item[itemKey]"
        @click="handleToggle(item[itemKey])"
      >
        <span :class="$style.label">{{ item[itemLabel] }}</span>
      </li>
    </ul>
  </div>
</template>

<script>
import { ref, watch, nextTick, onMounted, onBeforeUnmount, computed } from '@common/utils/vueTools'

export default {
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
    const containerRef = ref(null)
    const itemRefs = new Map()
    const pillLeft = ref(0)
    const pillWidth = ref(0)
    const pillVisible = ref(false)

    const setItemRef = (el, index, id) => {
      const key = String(id)
      if (el) {
        itemRefs.set(key, el)
      } else {
        itemRefs.delete(key)
      }
    }

    const updatePillPosition = () => {
      void nextTick(() => {
        const activeKey = String(props.modelValue)
        const activeEl = itemRefs.get(activeKey)
        if (activeEl && containerRef.value) {
          const listRect = activeEl.parentElement.getBoundingClientRect()
          const itemRect = activeEl.getBoundingClientRect()
          pillLeft.value = itemRect.left - listRect.left
          pillWidth.value = itemRect.width
          pillVisible.value = true
        } else {
          pillVisible.value = false
        }
      })
    }

    watch(() => props.modelValue, () => {
      updatePillPosition()
    })

    watch(() => props.list, () => {
      updatePillPosition()
    }, { deep: true })

    let resizeRafId = null
    const handleResize = () => {
      if (resizeRafId != null) return
      resizeRafId = requestAnimationFrame(() => {
        resizeRafId = null
        updatePillPosition()
      })
    }

    onMounted(() => {
      updatePillPosition()
      window.addEventListener('resize', handleResize, { passive: true })
    })

    onBeforeUnmount(() => {
      window.removeEventListener('resize', handleResize)
      if (resizeRafId != null) {
        cancelAnimationFrame(resizeRafId)
        resizeRafId = null
      }
      itemRefs.clear()
    })

    const pillStyle = computed(() => {
      return {
        transform: `translateX(${pillLeft.value}px)`,
        width: `${pillWidth.value}px`,
      }
    })

    const handleToggle = id => {
      if (id == props.modelValue) return
      emit('update:modelValue', id)
      emit('change', id)
    }

    return {
      containerRef,
      setItemRef,
      pillStyle,
      pillVisible,
      handleToggle,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.tabWrapper {
  position: relative;
  width: 100%;
  display: flex;

  &.left {
    justify-content: flex-start;
  }
  &.center {
    justify-content: center;
  }
  &.right {
    justify-content: flex-end;
  }
}

.list {
  position: relative;
  display: inline-flex;
  flex-flow: row nowrap;
  font-size: 13px;
  gap: 8px;
  padding: 4px;
  align-items: center;
  box-sizing: border-box;
}

// 流体滑动胶囊高亮块
.slidingPill {
  position: absolute;
  top: 50%;
  left: 0;
  margin-top: -14px;
  height: 28px;
  border-radius: @radius-pill;
  background-color: var(--color-primary-alpha-800);
  box-shadow: inset 0 0.5px 0 0 rgba(255, 255, 255, 0.25), 0 2px 6px -1px rgba(0, 0, 0, 0.06);
  pointer-events: none;
  z-index: 0;
  transition: transform @spring-smooth, width @spring-smooth, opacity @transition-fast;
  will-change: transform, width;
}

.listItem {
  position: relative;
  z-index: 1;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 5px 14px;
  border-radius: @radius-pill;
  cursor: pointer;
  color: var(--color-font-label);
  font-weight: 500;
  letter-spacing: -0.005em;
  user-select: none;
  transition: color @spring-snappy, transform @spring-press;

  &:hover {
    color: var(--color-font);
  }

  &:active {
    transform: scale(0.94);
  }

  &.active {
    color: var(--color-primary);
    cursor: default;
    font-weight: 600;

    &:active {
      transform: none;
    }
  }
}

.label {
  display: block;
  white-space: nowrap;
}
</style>
