<template>
  <div :class="$style.main">
    <div class="scroll" :class="$style.toc">
      <ul :class="$style.tocList" role="toolbar">
        <li v-for="h2 in tocList" :key="h2.id" :class="$style.tocListItem" role="presentation">
          <h2
            :class="[$style.tocH2, {[$style.active]: avtiveComponentName == h2.id }]"
            role="tab" :aria-selected="avtiveComponentName == h2.id"
            :aria-label="h2.title" ignore-tip @click="toggleTab(h2.id)"
          >
            <transition name="list-active">
              <svg-icon v-if="avtiveComponentName == h2.id" name="angle-right-solid" :class="$style.activeIcon" />
            </transition>
            {{ h2.title }}
          </h2>
          <!-- <ul v-if="h2.children.length" :class="$style.tocList">
            <li v-for="h3 in h2.children" :key="h3.id" :class="$style.tocSubListItem">
              <h3 :class="[$style.tocH3, toc.activeId == h3.id ? $style.active : null]" :aria-label="h3.title">
                <a :href="'#' + h3.id" @click.stop="toc.activeId = h3.id">{{ h3.title }}</a>
              </h3>
            </li>
          </ul> -->
        </li>
      </ul>
    </div>
    <div ref="dom_content_ref" class="scroll" :class="$style.setting">
      <dl>
        <component :is="avtiveComponentName" />
        <!-- <SettingBasic />
        <SettingPlay />
        <SettingPlayDetail />
        <SettingDesktopLyric />
        <SettingSearch />
        <SettingList />
        <SettingDownload />
        <SettingSync />
        <SettingHotKey />
        <SettingNetwork />
        <SettingOdc />
        <SettingBackup />
        <SettingOther />
        <SettingUpdate />
        <SettingAbout /> -->
      </dl>
    </div>
  </div>
</template>

<script>
import { ref, computed, nextTick, defineAsyncComponent } from '@common/utils/vueTools'
// import { currentStting } from './setting'
import { useI18n } from '@renderer/plugins/i18n'
import { useRoute } from '@common/utils/vueRouter'

import SettingBasic from './components/SettingBasic.vue'

export default {
  name: 'Setting',
  components: {
    SettingBasic,
    SettingPlay: defineAsyncComponent(async() => import('./components/SettingPlay.vue')),
    SettingLyric: defineAsyncComponent(async() => import('./components/SettingLyric.vue')),
    SettingPlayDetail: defineAsyncComponent(async() => import('./components/SettingPlayDetail.vue')),
    SettingDesktopLyric: defineAsyncComponent(async() => import('./components/SettingDesktopLyric.vue')),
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

    const tocList = computed(() => {
      return [
        { id: 'SettingBasic', title: t('setting__basic') },
        { id: 'SettingPlay', title: t('setting__play') },
        { id: 'SettingLyric', title: t('setting__lyric') },
        { id: 'SettingPlayDetail', title: t('setting__play_detail') },
        { id: 'SettingDesktopLyric', title: t('setting__desktop_lyric') },
        { id: 'SettingSearch', title: t('setting__search') },
        { id: 'SettingList', title: t('setting__list') },
        { id: 'SettingDownload', title: t('setting__download') },
        { id: 'SettingHotKey', title: t('setting__hot_key') },
        { id: 'SettingSync', title: t('setting__sync') },
        { id: 'SettingOpenAPI', title: t('setting__open_api') },
        { id: 'SettingNetwork', title: t('setting__network') },
        { id: 'SettingOdc', title: t('setting__odc') },
        { id: 'SettingBackup', title: t('setting__backup') },
        { id: 'SettingOther', title: t('setting__other') },
        { id: 'SettingUpdate', title: t('setting__update') },
        { id: 'SettingAbout', title: t('setting__about') },
      ]
    })

    const avtiveComponentName = ref(route.query.name && tocList.value.some(t => t.id == route.query.name)
      ? route.query.name
      : tocList.value[0].id)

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
      avtiveComponentName,
      dom_content_ref,
      toggleTab,
    }
  },
  // mounted() {
  //   this.initTOC()
  // },
  // methods: {
  //   initTOC() {
  //     const list = this.$refs.dom_setting_list.children
  //     const toc = []
  //     let prevTitle
  //     for (const item of list) {
  //       if (item.tagName == 'DT') {
  //         prevTitle = {
  //           title: item.innerText.replace(/[（(].+?[)）]/, ''),
  //           id: item.getAttribute('id'),
  //           dom: item,
  //           children: [],
  //         }
  //         toc.push(prevTitle)
  //         continue
  //       }
  //       const h3 = item.querySelector('h3')
  //       if (h3) {
  //         prevTitle.children.push({
  //           title: h3.innerText.replace(/[（(].+?[)）]/, ''),
  //           id: h3.getAttribute('id'),
  //           dom: h3,
  //         })
  //       }
  //     }
  //     console.log(toc)
  //     this.toc.list = toc
  //   },
  //   handleListScroll(event) {
  //     // console.log(event.target.scrollTop)
  //   },
  // },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  display: flex;
  flex-flow: row nowrap;
  height: 100%;
  border-top: var(--color-list-header-border-bottom);
}

.toc {
  flex: 0 0 17%;
  min-width: 130px;
  max-width: 200px;
  overflow-y: scroll;
  padding: 10px 6px;
  box-sizing: border-box;
}

.tocH2 {
  line-height: 1.4;
  .mixin-ellipsis-1();
  font-size: 13px;
  color: var(--color-font);
  padding: 8px 12px;
  margin: 2px 0;
  border-radius: @radius-sm;
  font-weight: 500;
  transition: background-color @transition-fast, color @transition-fast, transform @spring-press;
  user-select: none;

  &:not(.active) {
    cursor: pointer;
    &:hover {
      background-color: var(--color-button-background-hover);
    }
  }

  &:active {
    transform: scale(0.97);
  }

  &.active {
    color: var(--color-primary);
    background-color: var(--color-primary-alpha-800);
    font-weight: 600;
    box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.25);
  }
}

.activeIcon {
  height: .9em;
  width: .9em;
  margin-left: -0.45em;
  vertical-align: -0.05em;
}

.setting {
  padding: 15px 24px;
  font-size: 14px;
  box-sizing: border-box;
  overflow-y: auto;
  height: 100%;
  position: relative;
  width: 100%;

  :global {
    dt {
      border-left: none;
      padding: 0;
      margin: 20px 0 10px 4px;
      font-size: 15px;
      font-weight: 600;
      letter-spacing: -0.01em;
      color: var(--color-font);

      &:first-child {
        margin-top: 5px;
      }

      + dd h3 {
        margin-top: 0;
      }
    }

    dd {
      border-radius: @radius-md;
      background-color: var(--color-primary-alpha-900);
      box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.2), 0 1px 3px rgba(0, 0, 0, 0.03);
      padding: 14px 16px;
      margin-bottom: 18px;

      > div {
        padding: 0;
      }
    }

    h3 {
      font-size: 12px;
      margin: 18px 0 10px;
      font-weight: 600;
      color: var(--color-font-label);
      letter-spacing: 0.02em;
    }

    .p {
      padding: 4px 0;
      line-height: 1.4;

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

