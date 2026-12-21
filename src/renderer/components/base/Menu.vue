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
  transform: scale(var(--motion-scale-popover));
  transform-origin: 0% 0%;
  transition:
    transform var(--motion-dur-quick) var(--motion-ease-exit),
    opacity var(--motion-dur-quick) var(--motion-ease-exit);
  .mixin-motion-overlay();
  border-radius: @radius-lg;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  z-index: 1000;
  overflow: hidden;
  padding: 5px;
  box-sizing: border-box;
}

.listItem {
  cursor: pointer;
  min-width: 120px;
  line-height: 20px;
  padding: 6px 12px;
  text-align: left;
  outline: none;
  transition: background-color @transition-fast, color @transition-fast;
  box-sizing: border-box;
  border-radius: @radius-sm;
  margin: 1px 0;
  color: var(--color-font);
  user-select: none;
  .mixin-ellipsis-1();

  &:hover {
    background-color: var(--ui-hover-surface);
    color: var(--color-primary);
  }

  &:active {
    background-color: var(--ui-active-surface);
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
