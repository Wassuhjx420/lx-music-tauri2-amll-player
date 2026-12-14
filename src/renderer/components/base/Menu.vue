<template>
  <teleport to="#root">
    <ul ref="dom_menu" :class="$style.list" :style="menuStyles" role="toolbar" :aria-hidden="!modelValue">
      <li
        v-for="item in menus"
        v-show="!item.hide && (item.action == 'download' ? appSetting['download.enable'] : true)"
        :key="item.action"
        :class="$style.listItem"
        role="tab"
        tabindex="0"
        :aria-label="item[itemName]"
        ignore-tip
        :disabled="item.disabled ? true : null"
        @click="menuClick(item)"
      >
        {{ item[itemName] }}
      </li>
    </ul>
  </teleport>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import useMenuLocation from '@renderer/utils/compositions/useMenuLocation'
import { appSetting } from '@renderer/store/setting'

export default {
  name: 'MenuToolBar',
  props: {
    modelValue: {
      type: Boolean,
      required: true,
    },
    xy: {
      type: Object,
      required: true,
    },
    menus: {
      type: Array,
      default() {
        return []
      },
    },
    itemName: {
      type: String,
      default: 'name',
    },
  },
  emits: ['update:modelValue', 'menu-click'],
  setup(props, { emit }) {
    const visible = computed(() => props.modelValue)
    const location = computed(() => props.xy)

    const onHide = () => {
      emit('update:modelValue', false)
      menuClick(null)
    }

    const { dom_menu, menuStyles } = useMenuLocation({
      visible,
      location,
      onHide,
    })

    const menuClick = (item) => {
      if (item?.disabled) return
      emit('menu-click', item)
    }

    return {
      dom_menu,
      menuStyles,
      menuClick,
      appSetting,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.list {
  font-size: 13px;
  position: absolute;
  opacity: 0;
  transform: scale(0.92);
  transform-origin: 0 0 0;
  transition: transform @spring-snappy, opacity @transition-fast;
  border-radius: @radius-md;
  background-color: var(--color-content-background);
  .mixin-glass-thick();
  .mixin-specular-border();
  box-shadow: @shadow-popover;
  z-index: 1000;
  overflow: hidden;
  padding: 4px;
  box-sizing: border-box;
}

.listItem {
  cursor: pointer;
  min-width: 108px;
  line-height: 20px;
  padding: 6px 12px;
  text-align: left;
  outline: none;
  transition: background-color @transition-fast, transform @spring-press;
  box-sizing: border-box;
  border-radius: @radius-xs;
  margin: 1px 0;
  color: var(--color-font);
  user-select: none;
  .mixin-ellipsis-1();

  &:hover {
    background-color: var(--color-primary-background-hover);
  }

  &:active {
    background-color: var(--color-primary-background-active);
    transform: scale(0.97);
  }

  &[disabled] {
    cursor: default;
    opacity: .4;
    transform: none !important;
    &:hover {
      background: none !important;
    }
  }
}
</style>
