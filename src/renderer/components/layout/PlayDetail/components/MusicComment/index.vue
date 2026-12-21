<template lang="pug">
div.comment(ref="dom_container" :class="$style.comment")
  div(:class="$style.commentHeader")
    p(v-if="albumLabel" :class="$style.albumEyebrow") {{ albumLabel }}
    h2(:class="$style.songTitle") {{ currentMusicInfo.name || musicName }}
    p(:class="$style.artistSub") {{ currentMusicInfo.singer || singer }}
    div(:class="$style.headerRule")

  div(:class="$style.commentMain")
    template(v-if="available")
      header(:class="$style.tab_header")
        div(ref="tabGroupRef" :class="$style.tabGroup")
          div(
            v-show="tabUnderlineVisible"
            :class="[$style.tabUnderline, { [$style.tabUnderlineAnimate]: tabUnderlineAnimate }]"
            :style="tabUnderlineStyle"
            aria-hidden="true"
          )
          button(
            type="button"
            data-indicator-key="hot"
            :class="[$style.commentType, { [$style.active]: tabActiveId == 'hot' }]"
            @click="handleToggleTab('hot')"
          ) {{ $t('comment__hot_title') }}
          button(
            type="button"
            data-indicator-key="new"
            :class="[$style.commentType, { [$style.active]: tabActiveId == 'new' }]"
            @click="handleToggleTab('new')"
          ) {{ $t('comment__new_title') }}
        div(:class="$style.tabRight")
          span(:class="[$style.totalText, { [$style.totalTextHidden]: activeTotal <= 0 }]")
            common-odometer-number(v-if="activeTotal > 0" :value="formattedTotal" :overshoot="true")
          button(
            type="button"
            :class="$style.refreshBtn"
            :aria-label="$t('comment__refresh')"
            @click="handleShowComment"
          )
            RefreshCw(:size="13" :stroke-width="2" aria-hidden="true")
            span {{ $t('comment__refresh') }}

      main(:class="$style.tab_main")
        transition(
          :enter-active-class="$style.tabPaneEnterActive"
          :enter-from-class="$style.tabPaneEnterFrom"
          :leave-active-class="$style.tabPaneLeaveActive"
          :leave-to-class="$style.tabPaneLeaveTo"
        )
          div(v-show="tabActiveId == 'hot'" ref="dom_commentHot" class="scroll" :class="$style.tab_content_scroll")
            p(v-if="hotComment.isLoadError" :class="$style.commentLabel" style="cursor: pointer;" @click="handleGetHotComment(currentMusicInfo, hotComment.nextPage, hotComment.limit)") {{ $t('comment__hot_load_error') }}
            p(v-else-if="hotComment.isLoading && !hotComment.list.length" :class="$style.commentLabel") {{ $t('comment__hot_loading') }}
            comment-floor(v-if="!hotComment.isLoadError && hotComment.list.length" :class="[$style.commentFloor, hotComment.isLoading ? $style.loading : null]" :comments="hotComment.list")
            p(v-else-if="!hotComment.isLoadError && !hotComment.isLoading" :class="$style.commentLabel") {{ $t('comment__no_content') }}
            div(:class="$style.pagination")
              material-pagination(:count="hotComment.total" :btn-length="5" :limit="hotComment.limit" :page="hotComment.page" @btn-click="handleToggleHotCommentPage")
        transition(
          :enter-active-class="$style.tabPaneEnterActive"
          :enter-from-class="$style.tabPaneEnterFrom"
          :leave-active-class="$style.tabPaneLeaveActive"
          :leave-to-class="$style.tabPaneLeaveTo"
        )
          div(v-show="tabActiveId == 'new'" ref="dom_commentNew" class="scroll" :class="$style.tab_content_scroll")
            p(v-if="newComment.isLoadError" :class="$style.commentLabel" style="cursor: pointer;" @click="handleGetNewComment(currentMusicInfo, newComment.nextPage, newComment.limit)") {{ $t('comment__new_load_error') }}
            p(v-else-if="newComment.isLoading && !newComment.list.length" :class="$style.commentLabel") {{ $t('comment__new_loading') }}
            comment-floor(v-if="!newComment.isLoadError && newComment.list.length" :class="[$style.commentFloor, newComment.isLoading ? $style.loading : null]" :comments="newComment.list")
            p(v-else-if="!newComment.isLoadError && !newComment.isLoading" :class="$style.commentLabel") {{ $t('comment__no_content') }}
            div(:class="$style.pagination")
              material-pagination(:count="newComment.total" :btn-length="5" :limit="newComment.limit" :page="newComment.page" @btn-click="handleToggleCommentPage")
    div(v-else :class="$style.unavailable")
      p {{ $t('comment__unavailable') }}
</template>

<script>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { RefreshCw } from '@lucide/vue'
import { useI18n } from '@renderer/plugins/i18n'
import { toOldMusicInfo } from '@renderer/utils'
import music from '@renderer/utils/musicSdk'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import CommentFloor from './CommentFloor.vue'

export default {
  name: 'MusicComment',
  components: {
    CommentFloor,
    RefreshCw,
  },
  props: {
    show: Boolean,
    musicInfo: {
      type: Object,
      default: null,
    },
    musicName: {
      type: String,
      default: '',
    },
    singer: {
      type: String,
      default: '',
    },
    album: {
      type: String,
      default: '',
    },
  },
  emits: ['close'],
  setup(props) {
    const t = useI18n()
    const dom_container = ref(null)
    const dom_commentHot = ref(null)
    const dom_commentNew = ref(null)
    const tabGroupRef = ref(null)

    const available = ref(false)
    const loadedMusicId = ref('')
    const tabActiveId = ref('hot')
    const {
      pillVisible: tabUnderlineVisible,
      pillAnimate: tabUnderlineAnimate,
      pillStyle: tabUnderlineStyle,
      sync: syncTabUnderline,
    } = useSlidingIndicator(tabGroupRef, () => (available.value ? tabActiveId.value : ''), {
      mode: 'underline',
      watchSource: () => props.show,
    })
    const currentMusicInfo = ref({
      name: '',
      singer: '',
      albumName: '',
      source: '',
      id: '',
    })

    const newComment = reactive({
      isLoading: false,
      isLoadError: false,
      page: 1,
      total: 0,
      maxPage: 1,
      nextPage: 1,
      limit: 20,
      list: [],
    })

    const hotComment = reactive({
      isLoading: false,
      isLoadError: false,
      page: 1,
      total: 0,
      maxPage: 1,
      nextPage: 1,
      limit: 20,
      list: [],
    })

    let clearCommentTimer = null

    const albumLabel = computed(() => {
      const name = props.album || currentMusicInfo.value.albumName || props.musicInfo?.meta?.albumName || ''
      return name ? t('play_detail__from_album', { album: name }) : ''
    })

    const activeTotal = computed(() => {
      return tabActiveId.value === 'hot' ? hotComment.total : newComment.total
    })

    const formattedTotal = computed(() => {
      const n = activeTotal.value
      if (!n) return ''
      return t('play_detail__comment_total', { count: n.toLocaleString() })
    })

    const getComment = async(info, page, limit, retryNum = 0) => {
      try {
        return await music[info.source].comment.getComment(info, page, limit)
      } catch (error) {
        if (error.message == '取消请求' || ++retryNum > 2) throw error
        return await getComment(info, page, limit, retryNum)
      }
    }

    const getHotComment = async(info, page, limit, retryNum = 0) => {
      try {
        return await music[info.source].comment.getHotComment(info, page, limit)
      } catch (error) {
        if (error.message == '取消请求' || ++retryNum > 2) throw error
        return await getHotComment(info, page, limit, retryNum)
      }
    }

    const handleGetNewComment = (info, page, limit) => {
      newComment.isLoadError = false
      newComment.isLoading = true
      getComment(toOldMusicInfo(info), page, limit).then(comment => {
        newComment.isLoading = false
        newComment.total = comment.total
        newComment.maxPage = comment.maxPage
        newComment.page = page
        newComment.list = comment.comments
        void nextTick(() => {
          dom_commentNew.value?.scrollTo(0, 0)
        })
      }).catch(err => {
        console.log(err)
        if (err.message == '取消请求') return
        newComment.isLoadError = true
        newComment.isLoading = false
      })
    }

    const handleGetHotComment = (info, page, limit) => {
      hotComment.isLoadError = false
      hotComment.isLoading = true
      getHotComment(toOldMusicInfo(info), page, limit).then(resp => {
        hotComment.isLoading = false
        hotComment.total = resp.total
        hotComment.maxPage = resp.maxPage
        hotComment.page = page
        hotComment.list = resp.comments
        void nextTick(() => {
          dom_commentHot.value?.scrollTo(0, 0)
        })
      }).catch(err => {
        console.log(err)
        if (err.message == '取消请求') return
        hotComment.isLoadError = true
        hotComment.isLoading = false
      })
    }

    const handleShowComment = () => {
      if (!props.musicInfo) {
        available.value = false
        return
      }
      const nextInfo = 'progress' in props.musicInfo ? props.musicInfo.metadata.musicInfo : props.musicInfo
      const nextId = nextInfo.id ?? ''
      const isSameLoaded = Boolean(nextId) && loadedMusicId.value === nextId && available.value
      const hasCachedData = hotComment.list.length > 0 || newComment.list.length > 0
      const hasError = hotComment.isLoadError || newComment.isLoadError

      currentMusicInfo.value = nextInfo
      loadedMusicId.value = nextId

      if (nextInfo.source == 'local' || !music[nextInfo.source]?.comment) {
        available.value = false
        return
      }
      available.value = true
      if (isSameLoaded && (hasCachedData || hotComment.isLoading || newComment.isLoading) && !hasError) {
        void nextTick(() => {
          syncTabUnderline(false)
        })
        return
      }

      hotComment.page = 1
      hotComment.total = 0
      hotComment.maxPage = 1
      hotComment.nextPage = 1

      newComment.page = 1
      newComment.total = 0
      newComment.maxPage = 1
      newComment.nextPage = 1

      handleGetHotComment(nextInfo, hotComment.page, hotComment.limit)
      handleGetNewComment(nextInfo, newComment.page, newComment.limit)
    }

    const handleToggleHotCommentPage = (page) => {
      hotComment.nextPage = page
      handleGetHotComment(currentMusicInfo.value, page, hotComment.limit)
    }

    const handleToggleCommentPage = (page) => {
      newComment.nextPage = page
      handleGetNewComment(currentMusicInfo.value, page, newComment.limit)
    }

    const handleToggleTab = (id) => {
      if (!available.value || tabActiveId.value == id) return
      tabActiveId.value = id
    }

    watch(() => props.show, (visible) => {
      if (clearCommentTimer) {
        clearTimeout(clearCommentTimer)
        clearCommentTimer = null
      }
      if (visible) {
        handleShowComment()
        void nextTick(() => {
          syncTabUnderline(false)
        })
      } else {
        // Keep comments warm across Queue <-> Comments tab switches; clear only after extended inactivity.
        clearCommentTimer = setTimeout(() => {
          clearCommentTimer = null
          hotComment.list = []
          newComment.list = []
          hotComment.total = 0
          newComment.total = 0
          loadedMusicId.value = ''
        }, 120000)
      }
    })

    watch(() => props.musicInfo?.id, (id) => {
      if (!props.show || !id || id === loadedMusicId.value) return
      handleShowComment()
    })

    onMounted(() => {
      if (props.show) handleShowComment()
    })

    onBeforeUnmount(() => {
      if (clearCommentTimer) {
        clearTimeout(clearCommentTimer)
        clearCommentTimer = null
      }
    })

    return {
      dom_container,
      dom_commentHot,
      dom_commentNew,
      tabGroupRef,
      tabUnderlineVisible,
      tabUnderlineAnimate,
      tabUnderlineStyle,
      available,
      currentMusicInfo,
      tabActiveId,
      newComment,
      hotComment,
      albumLabel,
      activeTotal,
      formattedTotal,
      handleGetNewComment,
      handleGetHotComment,
      handleShowComment,
      handleToggleHotCommentPage,
      handleToggleCommentPage,
      handleToggleTab,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.comment {
  display: flex;
  flex-flow: column nowrap;
  height: 100%;
  min-height: 0;
  background-color: transparent;
  overflow: hidden;
  color: rgba(255, 255, 255, 0.92);
}

.commentHeader {
  flex: none;
  padding-bottom: 14px;
}

.albumEyebrow {
  margin: 0 0 6px;
  font-size: 12px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.56);
  .mixin-ellipsis-1();
}

.songTitle {
  margin: 0;
  font-size: clamp(22px, 2.5vw, 34px);
  font-weight: 800;
  letter-spacing: -0.025em;
  line-height: 1.15;
  color: #ffffff;
  .mixin-ellipsis-2();
}

.artistSub {
  margin: 6px 0 0;
  font-size: 14px;
  font-weight: 500;
  color: rgba(255, 255, 255, 0.72);
  .mixin-ellipsis-1();
}

.headerRule {
  width: 34px;
  height: 2px;
  border-radius: 1px;
  background: rgba(255, 255, 255, 0.22);
  margin-top: 14px;
}

.commentMain {
  flex: 1 1 auto;
  min-height: 0;
  background-color: transparent;
  display: flex;
  flex-direction: column;
}

.tab_header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 40px;
  padding-bottom: 10px;
  box-sizing: border-box;
}

.tabGroup {
  position: relative;
  display: flex;
  align-items: center;
  gap: 18px;
  flex: none;
}

.tabUnderline {
  position: absolute;
  left: 0;
  bottom: 0;
  height: 2px;
  border-radius: 1px;
  background: #ffffff;
  pointer-events: none;
  transition: none;
  .mixin-motion-crisp();

  &.tabUnderlineAnimate {
    transition:
      transform var(--motion-dur-glide) var(--motion-ease-glide),
      width var(--motion-dur-fast) var(--motion-ease-snappy);
  }
}

.commentType {
  position: relative;
  padding: 4px 0 6px;
  font-size: 13.5px;
  font-weight: 600;
  color: rgba(255, 255, 255, 0.5);
  background: none;
  border: none;
  cursor: pointer;
  transition: color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    color: rgba(255, 255, 255, 0.84);
  }

  &.active {
    color: #ffffff;
  }
}

.tabRight {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  min-height: 30px;
  flex: none;
}

.totalText {
  display: inline-flex;
  align-items: center;
  min-height: 20px;
  font-size: 12.5px;
  font-weight: 500;
  color: rgba(255, 255, 255, 0.56);
  font-variant-numeric: tabular-nums;
  opacity: 1;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);

  &.totalTextHidden {
    opacity: 0;
    pointer-events: none;
  }
}

.refreshBtn {
  height: 30px;
  padding: 0 11px;
  border-radius: 999px;
  border: 1px solid rgba(255, 255, 255, 0.14);
  background: rgba(255, 255, 255, 0.08);
  color: rgba(255, 255, 255, 0.88);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  transition: background-color 150ms ease, color 150ms ease,
    transform var(--motion-dur-micro) var(--motion-ease-press);

  &:hover {
    background: rgba(255, 255, 255, 0.16);
    color: #ffffff;
  }

  &:active {
    transform: scale(var(--motion-scale-press));
  }
}

.tabPaneEnterActive,
.tabPaneLeaveActive {
  .mixin-motion-crisp();
}

.tabPaneEnterActive {
  transition:
    opacity var(--motion-dur-fast) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);
}

.tabPaneLeaveActive {
  position: absolute !important;
  inset: 0;
  z-index: 0;
  pointer-events: none;
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.tabPaneEnterFrom {
  opacity: 0;
  transform: translate3d(0, 8px, 0);
}

.tabPaneLeaveTo {
  opacity: 0;
}

.tab_main {
  flex: 1 1 auto;
  min-height: 0;
  position: relative;
}

.tab_content_scroll {
  height: 100%;
  overflow-y: auto;
  overflow-x: hidden;
  padding-right: 10px;
  padding-bottom: 12px;
  scroll-behavior: smooth;

  &::-webkit-scrollbar {
    width: 6px;
  }
  &::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.18);
    border-radius: 3px;
  }
  &::-webkit-scrollbar-thumb:hover {
    background: rgba(255, 255, 255, 0.32);
  }
}

.commentLabel {
  padding: 20px 0;
  color: rgba(255, 255, 255, 0.6);
  font-size: 13.5px;
}

.commentFloor {
  opacity: 1;
  transition: opacity @transition-normal;

  &.loading {
    opacity: 0.45;
  }
}

.pagination {
  padding: 16px 0 6px;
}

.unavailable {
  flex: 1 1 auto;
  padding-top: 12%;
  text-align: left;
  font-size: 14px;
  color: rgba(255, 255, 255, 0.56);
}
</style>
