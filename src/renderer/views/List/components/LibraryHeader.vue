<template>
  <header :class="$style.header">
    <nav :class="$style.leftNav" role="tablist" aria-label="音乐库分类" ignore-tip>
      <button
        v-for="tab in PRIMARY_TABS"
        :key="tab.id"
        type="button"
        role="tab"
        :aria-selected="activeTab === tab.id"
        :class="[$style.tabBtn, { [$style.tabActive]: activeTab === tab.id }]"
        @click="emit('update:activeTab', tab.id)"
      >
        <span :class="$style.tabLabel">{{ tab.label }}</span>
        <span :class="$style.tabCount">{{ counts[tab.id] }}</span>
      </button>
    </nav>

    <div :class="$style.rightGroup">
      <slot name="right-extra" />

      <div
        v-if="rightTabs.length"
        ref="rightTabsRef"
        :class="$style.rightTabs"
        role="tablist"
        aria-label="排序与筛选"
        ignore-tip
      >
        <div
          v-show="underlineVisible"
          :class="[$style.underline, { [$style.underlineAnimate]: underlineAnimate }]"
          :style="underlineStyle"
          aria-hidden="true"
        />
        <button
          v-for="rt in rightTabs"
          :key="rt.id"
          :data-indicator-key="rt.id"
          type="button"
          role="tab"
          :aria-selected="activeRightTab === rt.id"
          :class="[$style.rightTabBtn, { [$style.rightTabActive]: activeRightTab === rt.id }]"
          @click="emit('select-right-tab', rt.id)"
        >
          <span>{{ rt.label }}</span>
        </button>
      </div>

      <button
        type="button"
        :class="[$style.coverFlowBtn, { [$style.coverFlowActive]: coverFlowActive }]"
        :aria-pressed="coverFlowActive"
        :aria-label="coverFlowActive ? '退出 CoverFlow' : 'CoverFlow'"
        @click="emit('toggle-coverflow')"
      >
        <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="7" y="5.5" width="10" height="13" rx="2.2" />
          <path d="M4.2 7.5c-.8 1.4-1.2 2.9-1.2 4.5s.4 3.1 1.2 4.5" />
          <path d="M19.8 7.5c.8 1.4 1.2 2.9 1.2 4.5s-.4 3.1-1.2 4.5" />
        </svg>
      </button>
    </div>
  </header>
</template>

<script setup lang="ts">
import { ref } from '@common/utils/vueTools'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'

export interface LibraryRightTab {
  id: string
  label: string
}

const PRIMARY_TABS: ReadonlyArray<{ id: LX.Library.LibraryTabId, label: string }> = [
  { id: 'songs', label: '歌曲' },
  { id: 'albums', label: '专辑' },
  { id: 'playlists', label: '歌单' },
  { id: 'artists', label: '艺人' },
]

const props = withDefaults(defineProps<{
  activeTab: LX.Library.LibraryTabId
  counts: Record<LX.Library.LibraryTabId, number>
  rightTabs?: LibraryRightTab[]
  activeRightTab?: string
  coverFlowActive?: boolean
}>(), {
  rightTabs: () => [],
  activeRightTab: '',
  coverFlowActive: false,
})

const emit = defineEmits<{
  'update:activeTab': [tab: LX.Library.LibraryTabId]
  'select-right-tab': [id: string]
  'toggle-coverflow': []
}>()

const rightTabsRef = ref<HTMLElement | null>(null)
const {
  pillVisible: underlineVisible,
  pillAnimate: underlineAnimate,
  pillStyle: underlineStyle,
} = useSlidingIndicator(
  rightTabsRef,
  () => props.activeRightTab || '',
  {
    mode: 'underline',
    watchSource: () => `${props.activeTab}:${props.rightTabs.map((t: LibraryRightTab) => `${t.id}:${t.label}`).join(',')}`,
  },
)
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 20px;
  padding: 20px 36px 14px;
  min-height: 70px;
  box-sizing: border-box;
  user-select: none;
}

.leftNav {
  display: flex;
  align-items: baseline;
  gap: 24px;
  min-width: 0;
}

.tabBtn {
  position: relative;
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
  padding: 4px 0;
  border: none;
  background: transparent;
  color: var(--color-font);
  font-size: 20px;
  font-weight: 700;
  line-height: 1.2;
  opacity: 0.44;
  cursor: pointer;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    opacity: 0.78;
  }

  &.tabActive {
    opacity: 1;
  }
}

.tabLabel {
  letter-spacing: -0.01em;
}

.tabCount {
  font-size: 13px;
  font-weight: 600;
  opacity: 0.56;
  font-variant-numeric: tabular-nums;
}

.rightGroup {
  display: flex;
  align-items: center;
  gap: 16px;
  flex-shrink: 0;
}

.rightTabs {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 16px;
  padding-bottom: 4px;
}

.underline {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  border-radius: 999px;
  background-color: var(--color-font);
  pointer-events: none;
}

.underlineAnimate {
  transition:
    transform var(--motion-dur-fast) var(--motion-ease-out),
    width var(--motion-dur-fast) var(--motion-ease-out);
}

.rightTabBtn {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 4px 0;
  border: none;
  background: transparent;
  color: var(--color-font);
  font-size: 13px;
  font-weight: 600;
  line-height: 1.3;
  opacity: 0.52;
  cursor: pointer;
  white-space: nowrap;
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);

  &:hover {
    opacity: 0.85;
  }

  &.rightTabActive {
    opacity: 1;
  }
}

.coverFlowBtn {
  width: 36px;
  height: 36px;
  padding: 0;
  margin: 0;
  line-height: 0;
  box-sizing: border-box;
  border: none;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background-color: var(--color-button-background);
  color: var(--color-font);
  opacity: 0.82;
  cursor: pointer;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast) var(--motion-ease-out),
    color var(--motion-dur-fast) var(--motion-ease-out),
    opacity var(--motion-dur-fast) var(--motion-ease-out),
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover {
    opacity: 1;
    background-color: var(--color-button-background-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function:
      var(--motion-ease-out),
      var(--motion-ease-out),
      var(--motion-ease-out),
      var(--motion-ease-press-down);
  }

  &.coverFlowActive {
    opacity: 1;
    background-color: var(--ym-accent, var(--color-primary));
    color: var(--ym-accent-ink, #0b0b0d);
  }

  svg {
    display: block;
    flex: none;
  }
}
</style>
