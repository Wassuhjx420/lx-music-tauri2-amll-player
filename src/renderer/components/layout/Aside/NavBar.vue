<template>
  <nav :class="$style.railNav" aria-label="Main navigation" ignore-tip>
    <base-tooltip-group placement="right" :offset="10">
      <ul ref="navListRef" data-tauri-drag-region="false" :class="$style.list" role="toolbar">
        <li
          v-show="navPillVisible"
          :class="[$style.navSlidingPill, { [$style.navPillAnimate]: navPillAnimate }]"
          :style="navPillStyle"
          role="presentation"
          aria-hidden="true"
        />
        <li v-for="item in menus" :key="item.to" :class="$style.navItem" role="presentation">
          <router-link
            :data-indicator-key="item.name"
            :class="[$style.btn, { [$style.active]: $route.meta.name == item.name }]"
            role="tab"
            :aria-selected="$route.meta.name == item.name"
            :aria-label="item.tips"
            ignore-tip
            :to="item.to"
          >
            <component
              :is="item.icon"
              :size="22"
              :stroke-width="$route.meta.name == item.name ? 2.15 : 1.85"
              aria-hidden="true"
            />
          </router-link>
        </li>
      </ul>

      <div data-tauri-drag-region="false" :class="$style.footer">
        <router-link
          :class="[$style.btn, { [$style.active]: $route.meta.name == 'Setting' }]"
          role="tab"
          :aria-selected="$route.meta.name == 'Setting'"
          :aria-label="$t('setting')"
          ignore-tip
          to="/setting"
        >
          <Settings
            :size="22"
            :stroke-width="$route.meta.name == 'Setting' ? 2.15 : 1.85"
            aria-hidden="true"
          />
        </router-link>

        <button
          ref="sourceBtnRef"
          type="button"
          :class="[$style.sourceBtn, { [$style.sourceBtnActive]: sourceMenuOpen }]"
          :aria-label="sourceBtnLabel"
          :aria-expanded="sourceMenuOpen"
          aria-haspopup="dialog"
          ignore-tip
          @click.stop="toggleSourceMenu"
        >
          <Music :size="18" :stroke-width="1.9" aria-hidden="true" />
          <span v-if="!isApiReady" :class="$style.sourceWarn" aria-hidden="true" />
        </button>
      </div>
    </base-tooltip-group>

    <Teleport to="body">
      <Transition
        :enter-active-class="$style.sourcePopEnterActive"
        :enter-from-class="$style.sourcePopEnterFrom"
        :leave-active-class="$style.sourcePopLeaveActive"
        :leave-to-class="$style.sourcePopLeaveTo"
      >
        <div
          v-if="sourceMenuOpen"
          ref="sourceMenuRef"
          :class="$style.sourcePopover"
          :style="sourceMenuStyle"
          role="dialog"
          :aria-label="$t('setting__basic_source')"
        >
          <div :class="$style.sourcePopHead">
            <span :class="$style.sourcePopTitle">{{ $t('setting__basic_source') }}</span>
          </div>

          <div :class="$style.sourceList" role="radiogroup" :aria-label="$t('setting__basic_source')">
            <button
              v-for="src in apiSources"
              :key="src.id"
              type="button"
              role="radio"
              :aria-checked="activeSourceId === src.id"
              :disabled="src.disabled"
              :class="[$style.sourceRow, { [$style.sourceRowActive]: activeSourceId === src.id }]"
              @click="selectApiSource(src.id)"
            >
              <span :class="$style.sourceBadge" aria-hidden="true">
                <Music :size="15" :stroke-width="1.9" aria-hidden="true" />
              </span>
              <span :class="$style.sourceName">{{ src.label }}</span>
              <Check
                v-if="activeSourceId === src.id"
                :class="$style.sourceCheck"
                :size="15"
                :stroke-width="2.1"
                aria-hidden="true"
              />
            </button>
          </div>

          <div :class="$style.sourceDivider" aria-hidden="true" />

          <div :class="$style.quickThemeRow">
            <div :class="$style.schemeSwitch" role="group" aria-label="Color scheme" ignore-tip>
              <button
                type="button"
                :class="[$style.schemeBtn, { [$style.activeScheme]: isDarkScheme }]"
                aria-label="Dark"
                @click="setYmColorScheme('dark')"
              >
                <Moon :size="13" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                type="button"
                :class="[$style.schemeBtn, { [$style.activeScheme]: !isDarkScheme }]"
                aria-label="Light"
                @click="setYmColorScheme('light')"
              >
                <Sun :size="13" :stroke-width="2" aria-hidden="true" />
              </button>
            </div>
            <div :class="$style.quickSwatches" role="radiogroup" aria-label="Accent color" ignore-tip>
              <button
                v-for="sw in swatchOptions"
                :key="sw.id"
                type="button"
                role="radio"
                :aria-checked="ymAccentId === sw.id"
                :aria-label="sw.label"
                :class="[$style.swatchDot, { [$style.activeSwatch]: ymAccentId === sw.id }]"
                :style="{ '--swatch-bg': sw.color }"
                @click="setYmAccentId(sw.id)"
              />
            </div>
          </div>

          <button type="button" :class="$style.manageRow" @click="goToSourceSetting">
            <SlidersHorizontal :size="16" :stroke-width="1.9" aria-hidden="true" />
            <span :class="$style.manageLabel">{{ $t('setting') }}</span>
          </button>
        </div>
      </Transition>
    </Teleport>
  </nav>
</template>

<script lang="ts">
import { appSetting, setApiSource } from '@renderer/store/setting'
import { userApi } from '@renderer/store'
import {
  YM_SWATCHES,
  ymColorScheme,
  ymAccentId,
  resolveYmIsDark,
  setYmColorScheme,
  setYmAccentId,
} from '@renderer/utils/ymTheme'
import apiSourceInfo from '@renderer/utils/musicSdk/api-source-info'
import { useI18n } from '@root/lang'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { computed, onBeforeUnmount, ref } from '@common/utils/vueTools'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import {
  Check,
  Compass,
  Download,
  Library,
  Moon,
  Music,
  Search,
  Settings,
  SlidersHorizontal,
  Sun,
  Trophy,
} from '@lucide/vue'

export default {
  name: 'NavBar',
  components: {
    Check,
    Moon,
    Music,
    Settings,
    SlidersHorizontal,
    Sun,
  },
  setup() {
    const t = useI18n()
    const route = useRoute()
    const router = useRouter()
    const navListRef = ref<HTMLElement | null>(null)
    const sourceBtnRef = ref<HTMLButtonElement | null>(null)
    const sourceMenuRef = ref<HTMLElement | null>(null)
    const sourceMenuOpen = ref(false)
    const sourceMenuStyle = ref<Record<string, string | number>>({
      position: 'fixed',
      left: '0px',
      bottom: '0px',
      zIndex: 1200,
    })

    const menus = computed(() => [
      {
        to: '/songList/list',
        tips: t('song_list'),
        icon: Compass,
        name: 'SongList',
        enable: true,
      },
      {
        to: '/leaderboard',
        tips: t('leaderboard'),
        icon: Trophy,
        name: 'Leaderboard',
        enable: true,
      },
      {
        to: '/list',
        tips: t('my_list'),
        icon: Library,
        name: 'List',
        enable: true,
      },
      {
        to: '/search',
        tips: t('search'),
        icon: Search,
        name: 'Search',
        enable: true,
      },
      {
        to: '/download',
        tips: t('download'),
        icon: Download,
        enable: appSetting['download.enable'],
        name: 'Download',
      },
    ].filter(m => m.enable))

    const apiSources = computed(() => {
      return [
        ...apiSourceInfo.map(api => ({
          id: api.id,
          label: api.name,
          disabled: api.disabled,
        })),
        ...userApi.list.map(api => ({
          id: api.id,
          label: api.name,
          disabled: false,
        })),
      ]
    })

    const activeSourceName = computed(() => {
      const id = appSetting['common.apiSource']
      const found = apiSources.value.find(s => s.id === id)
      return found ? found.label : id
    })

    const isApiReady = computed(() => {
      const id = appSetting['common.apiSource']
      const isBuiltin = apiSourceInfo.some(api => api.id === id)
      return isBuiltin || userApi.status
    })

    const activeSourceId = computed(() => appSetting['common.apiSource'])

    const sourceBtnLabel = computed(() => `${t('setting__basic_source')}: ${activeSourceName.value}`)

    const SOURCE_POP_WIDTH = 264
    const SOURCE_POP_GAP = 12
    const VIEWPORT_GAP = 12

    const updateSourceMenuPosition = () => {
      const btn = sourceBtnRef.value
      if (!btn) return
      const rect = btn.getBoundingClientRect()
      const vw = window.innerWidth
      const vh = window.innerHeight
      let left = rect.right + SOURCE_POP_GAP
      if (left + SOURCE_POP_WIDTH > vw - VIEWPORT_GAP) {
        left = Math.max(VIEWPORT_GAP, rect.left - SOURCE_POP_WIDTH - SOURCE_POP_GAP)
      }
      const bottom = Math.max(VIEWPORT_GAP, vh - rect.bottom)
      sourceMenuStyle.value = {
        position: 'fixed',
        left: `${Math.round(left)}px`,
        bottom: `${Math.round(bottom)}px`,
        zIndex: 1200,
      }
    }

    const unbindSourceMenuListeners = () => {
      document.removeEventListener('pointerdown', handleOutsidePointerDown, true)
      window.removeEventListener('keydown', handleKeydown)
      window.removeEventListener('resize', handleWindowResize)
    }

    const bindSourceMenuListeners = () => {
      document.addEventListener('pointerdown', handleOutsidePointerDown, true)
      window.addEventListener('keydown', handleKeydown)
      window.addEventListener('resize', handleWindowResize)
    }

    const closeSourceMenu = () => {
      sourceMenuOpen.value = false
      unbindSourceMenuListeners()
    }

    function handleOutsidePointerDown(event: PointerEvent) {
      const target = event.target
      if (!(target instanceof Node)) return
      if (sourceMenuRef.value?.contains(target)) return
      if (sourceBtnRef.value?.contains(target)) return
      closeSourceMenu()
    }

    function handleKeydown(event: KeyboardEvent) {
      if (event.key !== 'Escape') return
      closeSourceMenu()
    }

    function handleWindowResize() {
      closeSourceMenu()
    }

    const openSourceMenu = () => {
      updateSourceMenuPosition()
      sourceMenuOpen.value = true
      bindSourceMenuListeners()
    }

    const toggleSourceMenu = () => {
      if (sourceMenuOpen.value) closeSourceMenu()
      else openSourceMenu()
    }

    onBeforeUnmount(unbindSourceMenuListeners)

    const selectApiSource = (id: string) => {
      setApiSource(id)
      closeSourceMenu()
    }

    const goToSourceSetting = () => {
      closeSourceMenu()
      void router.push('/setting')
    }

    const isDarkScheme = computed(() => resolveYmIsDark(ymColorScheme.value))

    const swatchOptions = computed(() => {
      const useDark = isDarkScheme.value
      const lang = appSetting['common.langId']
      return YM_SWATCHES.map(sw => {
        const [r, g, b] = useDark ? sw.darkRgb : sw.lightRgb
        const label = lang === 'en-us' ? sw.nameEn : lang === 'zh-tw' ? sw.nameTw : sw.nameZh
        return {
          id: sw.id,
          label,
          color: `rgb(${r}, ${g}, ${b})`,
        }
      })
    })

    const activeMainMenuKey = computed(() => {
      const current = String(route.meta.name ?? '')
      return menus.value.some(m => m.name === current) ? current : ''
    })

    const {
      pillVisible: navPillVisible,
      pillAnimate: navPillAnimate,
      pillStyle: navPillStyle,
    } = useSlidingIndicator(navListRef, () => activeMainMenuKey.value, {
      mode: '2d',
      watchSource: () => menus.value.length,
    })

    return {
      appSetting,
      menus,
      navListRef,
      navPillVisible,
      navPillAnimate,
      navPillStyle,
      apiSources,
      isApiReady,
      activeSourceId,
      sourceBtnRef,
      sourceMenuRef,
      sourceMenuOpen,
      sourceMenuStyle,
      sourceBtnLabel,
      toggleSourceMenu,
      selectApiSource,
      goToSourceSetting,
      ymAccentId,
      isDarkScheme,
      swatchOptions,
      setYmColorScheme,
      setYmAccentId,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.railNav {
  flex: auto;
  min-height: 0;
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  padding-bottom: 20px;
  box-sizing: border-box;
}

.list {
  position: relative;
  display: flex;
  flex-flow: column nowrap;
  align-items: center;
  gap: 8px;
}

.navSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: 16px;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  z-index: 0;
  contain: layout style;
  transition: none;
  .mixin-motion-crisp();

  &.navPillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.navItem {
  position: relative;
  z-index: 1;
}

.btn {
  width: 48px;
  height: 48px;
  border-radius: 16px;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-nav-muted);
  background-color: transparent;
  text-decoration: none;
  cursor: pointer;
  border: none;
  outline: none;
  padding: 0;
  box-sizing: border-box;
  transition:
    background-color 160ms ease,
    color 160ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();

  &:hover {
    color: var(--ym-nav-ink);
    background-color: var(--ym-glass-surface);
  }

  .mixin-press-active(0.92);

  &.active {
    color: var(--ym-nav-ink);
  }
}

.list .btn.active {
  background-color: transparent;

  &:hover {
    background-color: transparent;
  }
}

.footer {
  margin-top: auto;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;

  .btn.active {
    background-color: var(--ym-glass-raised);
  }
}

.sourceBtn {
  position: relative;
  width: 40px;
  height: 40px;
  border-radius: 50%;
  border: 1px solid var(--ym-line);
  background-color: var(--ym-surface);
  color: var(--ym-muted);
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  padding: 0;
  outline: none;
  box-sizing: border-box;
  transition:
    background-color 160ms ease,
    border-color 160ms ease,
    color 160ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();

  &:hover {
    background-color: var(--ym-glass-raised);
    border-color: var(--ym-line-strong);
    color: var(--ym-ink);
  }

  &:focus-visible {
    outline: 2px solid var(--color-primary);
    outline-offset: 2px;
  }

  .mixin-press-active(0.94);

  &.sourceBtnActive {
    background-color: var(--ym-glass-raised);
    border-color: var(--ym-line-strong);
    color: var(--ym-ink);
    box-shadow: 0 0 0 3px var(--ym-glass-surface);
  }
}

.sourceWarn {
  position: absolute;
  top: 5px;
  right: 5px;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background-color: @amber-500;
  box-shadow: 0 0 0 1.5px var(--ym-surface);
  pointer-events: none;
}

.sourcePopEnterActive,
.sourcePopLeaveActive {
  transition:
    opacity 160ms cubic-bezier(0.22, 1, 0.36, 1),
    transform 160ms cubic-bezier(0.22, 1, 0.36, 1);
}

.sourcePopEnterFrom,
.sourcePopLeaveTo {
  opacity: 0;
  transform: translate3d(-6px, 0, 0);
}

:global(:root.disableAnimation) .sourcePopEnterActive,
:global(:root.disableAnimation) .sourcePopLeaveActive {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .sourcePopEnterActive,
  .sourcePopLeaveActive {
    transition: none;
  }
}

.sourcePopover {
  position: fixed;
  z-index: 1200;
  width: 264px;
  max-height: calc(100vh - 32px);
  box-sizing: border-box;
  padding: 10px;
  border-radius: 18px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ui-card-border);
  box-shadow: @shadow-popover;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
  will-change: opacity, transform;
}

.sourcePopHead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 4px 8px 8px;
}

.sourcePopTitle {
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.02em;
  color: var(--color-font-label);
}

.sourceList {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding-right: 2px;
  scrollbar-width: thin;
}

.sourceRow {
  width: 100%;
  border: none;
  background: transparent;
  padding: 6px 8px;
  border-radius: 12px;
  color: var(--color-font);
  font-size: 13px;
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  display: flex;
  align-items: center;
  gap: 10px;
  box-sizing: border-box;
  transition:
    background-color 140ms ease,
    color 140ms ease;

  &:hover:not(:disabled) {
    background-color: var(--ui-hover-surface);
  }

  &:focus-visible {
    outline: 2px solid var(--color-primary);
    outline-offset: -2px;
  }

  &.sourceRowActive {
    background-color: var(--ui-active-surface);
    color: var(--ym-ink);
  }

  &:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }
}

.sourceBadge {
  flex: none;
  width: 30px;
  height: 30px;
  border-radius: 10px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background-color: var(--ym-glass-surface);
  color: var(--ym-muted);
  transition:
    background-color 140ms ease,
    color 140ms ease;

  .sourceRowActive & {
    background-color: var(--ym-glass-raised);
    color: var(--color-primary);
  }
}

.sourceName {
  flex: 1;
  min-width: 0;
  .mixin-ellipsis-1();
}

.sourceCheck {
  flex: none;
  color: var(--color-primary);
}

.sourceDivider {
  flex: none;
  height: 1px;
  margin: 8px 4px;
  background-color: var(--ui-divider);
}

.quickThemeRow {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 6px 4px;
}

.schemeSwitch {
  display: inline-flex;
  align-items: center;
  padding: 2px;
  border-radius: @radius-pill;
  background-color: var(--ym-glass-surface);
  border: 1px solid var(--ym-line);
}

.schemeBtn {
  width: 24px;
  height: 22px;
  border: none;
  border-radius: @radius-pill;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  cursor: pointer;
  transition:
    background-color 140ms ease,
    color 140ms ease;

  &:hover {
    color: var(--ym-ink);
  }

  &.activeScheme {
    background-color: var(--ym-raised);
    color: var(--ym-ink);
  }
}

.quickSwatches {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.swatchDot {
  width: 15px;
  height: 15px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background-color: var(--swatch-bg);
  cursor: pointer;
  transition:
    box-shadow 140ms ease,
    transform 140ms ease;

  &:hover {
    transform: scale(1.1);
  }

  &.activeSwatch {
    box-shadow: 0 0 0 2px var(--ui-popover-bg), 0 0 0 3.5px var(--swatch-bg);
  }
}

.manageRow {
  width: 100%;
  margin-top: 4px;
  border: none;
  background: transparent;
  padding: 8px 10px;
  border-radius: 12px;
  display: flex;
  align-items: center;
  gap: 10px;
  color: var(--color-font-label);
  font-size: 12.5px;
  font-weight: 500;
  cursor: pointer;
  box-sizing: border-box;
  transition:
    background-color 140ms ease,
    color 140ms ease;

  &:hover {
    background-color: var(--ui-hover-surface);
    color: var(--ym-ink);
  }

  &:focus-visible {
    outline: 2px solid var(--color-primary);
    outline-offset: -2px;
  }
}

.manageLabel {
  flex: 1;
  min-width: 0;
  text-align: left;
}
</style>
