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
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
  .mixin-motion-overlay();
  border-radius: 14px;
  background-color: #ffffff;
  border: 1px solid rgba(11, 11, 13, 0.08);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.16);
  z-index: 1200;
  overflow: hidden;
  padding: 6px;
  box-sizing: border-box;

  :global(html.theme-dark) & {
    background-color: #17171a;
    border-color: rgba(255, 255, 255, 0.08);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.52);
  }
}

.listItem {
  cursor: pointer;
  min-width: 132px;
  height: 34px;
  line-height: 34px;
  padding: 0 12px;
  text-align: left;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);
  box-sizing: border-box;
  border-radius: 8px;
  margin: 1px 0;
  font-weight: 600;
  color: var(--ym-ink, var(--color-font));
  user-select: none;
  .mixin-ellipsis-1();

  &:hover {
    background-color: var(--ym-surface);
  }

  &:active {
    background-color: var(--ym-raised);
  }

  &[disabled] {
    cursor: default;
    opacity: .4;
    &:hover {
      background: none !important;
    }
  }
}
</style>
