<template>
  <div :class="$style.settingRoot">
    <h1 :class="$style.pageHeroTitle">{{ $t('setting') }}</h1>
    <div :class="$style.main">
      <div v-scroll-edge-fade class="scroll" :class="$style.toc">
        <ul ref="tocListRef" :class="$style.tocList" role="toolbar">
          <li
            v-show="tocPillVisible"
            :class="[$style.tocSlidingPill, { [$style.tocPillAnimate]: tocPillAnimate }]"
            :style="tocPillStyle"
            role="presentation"
            aria-hidden="true"
          />
          <li v-for="h2 in tocList" :key="h2.id" :class="$style.tocListItem" role="presentation">
            <button
              type="button"
              :data-indicator-key="h2.id"
              :class="[$style.tocH2, { [$style.active]: avtiveComponentName == h2.id }]"
              role="tab"
              :aria-selected="avtiveComponentName == h2.id"
              :aria-label="h2.title"
              ignore-tip
              @click="toggleTab(h2.id)"
            >
              <component
                :is="h2.icon"
                :size="16"
                :stroke-width="avtiveComponentName == h2.id ? 2.15 : 1.85"
                :class="$style.tocIcon"
                aria-hidden="true"
              />
              <span :class="$style.tocTitle">{{ h2.title }}</span>
            </button>
          </li>
        </ul>
      </div>
      <div ref="dom_content_ref" v-scroll-edge-fade class="scroll" :class="$style.setting">
        <div :class="$style.settingInner">
          <dl :class="$style.settingBody">
            <transition
              :enter-active-class="$style.panelEnterActive"
              :enter-from-class="$style.panelEnterFrom"
            >
              <component :is="avtiveComponentName" :key="avtiveComponentName" />
            </transition>
          </dl>
        </div>
      </div>
    </div>
  </div>
</template>

<script>
import { ref, computed, nextTick, defineAsyncComponent } from '@common/utils/vueTools'
import { useI18n } from '@renderer/plugins/i18n'
import { useRoute } from '@common/utils/vueRouter'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import {
  Archive,
  ArrowUpCircle,
  Download,
  FileText,
  Globe,
  Info,
  Keyboard,
  Layers,
  ListMusic,
  Play,
  Radio,
  RefreshCw,
  Search,
  SlidersHorizontal,
  Sparkles,
  Wrench,
} from '@lucide/vue'

import SettingBasic from './components/SettingBasic.vue'

export default {
  name: 'Setting',
  components: {
    SettingBasic,
    SettingPlay: defineAsyncComponent(async() => import('./components/SettingPlay.vue')),
    SettingLyric: defineAsyncComponent(async() => import('./components/SettingLyric.vue')),
    SettingPlayDetail: defineAsyncComponent(async() => import('./components/SettingPlayDetail.vue')),
    SettingSearch: defineAsyncComponent(async() => import('./components/SettingSearch.vue')),
    SettingList: defineAsyncComponent(async() => import('./components/SettingList.vue')),
    SettingDownload: defineAsyncComponent(async() => import('./components/SettingDownload.vue')),
    SettingSync: defineAsyncComponent(async() => import('./components/SettingSync/index.vue')),
    SettingOpenAPI: defineAsyncComponent(async() => import('./components/SettingOpenAPI.vue')),
    SettingHotKey: defineAsyncComponent(async() => import('./components/SettingHotKey.vue')),
    SettingNetwork: defineAsyncComponent(async() => import('./components/SettingNetwork.vue')),
    SettingOdc: defineAsyncComponent(async() => import('./components/SettingOdc.vue')),
    SettingBackup: defineAsyncComponent(async() => import('./components/SettingBackup.vue')),
    SettingOther: defineAsyncComponent(async() => import('./components/SettingOther.vue')),
    SettingUpdate: defineAsyncComponent(async() => import('./components/SettingUpdate.vue')),
    SettingAbout: defineAsyncComponent(async() => import('./components/SettingAbout.vue')),
  },
  setup() {
    const t = useI18n()
    const route = useRoute()

    const dom_content_ref = ref(null)
    const tocListRef = ref(null)

    const tocList = computed(() => {
      return [
        { id: 'SettingBasic', title: t('setting__basic'), icon: SlidersHorizontal },
        { id: 'SettingPlay', title: t('setting__play'), icon: Play },
        { id: 'SettingLyric', title: t('setting__lyric'), icon: FileText },
        { id: 'SettingPlayDetail', title: t('setting__play_detail'), icon: Sparkles },
        { id: 'SettingSearch', title: t('setting__search'), icon: Search },
        { id: 'SettingList', title: t('setting__list'), icon: ListMusic },
        { id: 'SettingDownload', title: t('setting__download'), icon: Download },
        { id: 'SettingHotKey', title: t('setting__hot_key'), icon: Keyboard },
        { id: 'SettingSync', title: t('setting__sync'), icon: RefreshCw },
        { id: 'SettingOpenAPI', title: t('setting__open_api'), icon: Radio },
        { id: 'SettingNetwork', title: t('setting__network'), icon: Globe },
        { id: 'SettingOdc', title: t('setting__odc'), icon: Wrench },
        { id: 'SettingBackup', title: t('setting__backup'), icon: Archive },
        { id: 'SettingOther', title: t('setting__other'), icon: Layers },
        { id: 'SettingUpdate', title: t('setting__update'), icon: ArrowUpCircle },
        { id: 'SettingAbout', title: t('setting__about'), icon: Info },
      ]
    })

    const avtiveComponentName = ref(route.query.name && tocList.value.some(t => t.id == route.query.name)
      ? route.query.name
      : tocList.value[0].id)

    const {
      pillVisible: tocPillVisible,
      pillAnimate: tocPillAnimate,
      pillStyle: tocPillStyle,
    } = useSlidingIndicator(tocListRef, () => avtiveComponentName.value, {
      mode: '2d',
      watchSource: () => tocList.value.length,
    })

    const toggleTab = id => {
      avtiveComponentName.value = id
      void nextTick(() => {
        dom_content_ref.value?.scrollTo({
          top: 0,
          behavior: 'smooth',
        })
      })
    }

    return {
      tocList,
      tocListRef,
      tocPillVisible,
      tocPillAnimate,
      tocPillStyle,
      avtiveComponentName,
      dom_content_ref,
      toggleTab,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.settingRoot {
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
  padding: 0 28px;
  box-sizing: border-box;
}

.pageHeroTitle {
  flex: none;
  margin: 0;
  padding: 2px 4px 16px;
  font-size: 34px;
  font-weight: 800;
  letter-spacing: -0.03em;
  line-height: 1.08;
  color: var(--ym-ink);
}

.main {
  flex: 1 1 auto;
  min-height: 0;
  display: flex;
  flex-flow: row nowrap;
  gap: 28px;
}

.toc {
  flex: 0 0 176px;
  min-width: 156px;
  overflow-y: auto;
  scrollbar-gutter: stable;
  padding: 4px 0 112px;
  box-sizing: border-box;

  &::-webkit-scrollbar {
    width: 0;
  }
}

.tocList {
  position: relative;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.tocSlidingPill {
  position: absolute;
  top: 0;
  left: 0;
  border-radius: @radius-pill;
  background-color: var(--ym-glass-raised);
  pointer-events: none;
  z-index: 0;
  transition: none;
  .mixin-motion-crisp();

  &.tocPillAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy),
      height var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.tocListItem {
  position: relative;
  z-index: 1;
}

.tocH2 {
  position: relative;
  width: 100%;
  display: flex;
  align-items: center;
  gap: 10px;
  text-align: left;
  border: none;
  background: transparent;
  line-height: 1.35;
  font-size: 13.5px;
  color: var(--ym-muted);
  padding: 9px 14px;
  border-radius: @radius-pill;
  font-weight: 500;
  outline: none;
  transition: background-color 150ms ease, color 150ms ease;
  user-select: none;

  &:not(.active) {
    cursor: pointer;

    &:hover {
      color: var(--ym-ink);
      background-color: var(--ym-glass-surface);
    }
  }

  &:focus-visible {
    box-shadow: 0 0 0 2px var(--color-primary-alpha-700);
  }

  &.active {
    color: var(--ym-ink);
    background-color: transparent;
  }
}

.panelEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.panelEnterFrom {
  opacity: 0;
}

.tocIcon {
  flex: none;
}

.tocTitle {
  flex: auto;
  .mixin-ellipsis-1();
}

.setting {
  flex: 1 1 auto;
  min-width: 0;
  padding: 2px 10px 112px 0;
  font-size: 14px;
  box-sizing: border-box;
  overflow-y: auto;
  scrollbar-gutter: stable;
  height: 100%;
  position: relative;
}

.settingInner {
  max-width: 820px;
}

.settingBody {
  margin: 0;

  > div {
    display: flex;
    flex-direction: column;
    gap: 18px;

    > section {
      margin-bottom: 0;
    }
  }

  :global {
    dt {
      display: none;
    }

    dd {
      grid-column: 1 / -1;
      border-radius: 18px;
      background-color: var(--ym-surface);
      border: 1px solid var(--ym-line);
      padding: 16px 18px;
      margin-bottom: 0;

      > div {
        padding: 0;
      }
    }

    h3 {
      font-size: 15.5px;
      margin: 0 0 12px;
      font-weight: 700;
      color: var(--ym-ink);
      letter-spacing: -0.015em;
    }

    .p {
      padding: 4px 0;
      line-height: 1.45;

      .btn {
        + .btn {
          margin-left: 10px;
        }
      }
    }

    .help-btn {
      padding: 0;
      margin: 0 0.4em;
      border: none;
      background: none;
      color: var(--color-button-font);
      cursor: pointer;
      transition: opacity 0.2s ease;

      &:hover {
        opacity: 0.7;
      }
    }

    .help-icon {
      margin: 0 0.4em;
    }
  }
}
</style>
