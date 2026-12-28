<template>
  <div ref="dom_container" class="comment" :class="$style.comment">
    <div :class="$style.commentHeader">
      <p v-if="albumLabel" :class="$style.albumEyebrow">{{ albumLabel }}</p>
      <h2 :class="$style.songTitle">{{ currentMusicInfo.name || musicName }}</h2>
      <p :class="$style.artistSub">{{ currentMusicInfo.singer || singer }}</p>
      <div :class="$style.headerRule"></div>
    </div>

    <div :class="$style.commentMain">
      <template v-if="available">
        <header :class="$style.tab_header">
          <div ref="tabGroupRef" :class="$style.tabGroup">
            <div
              v-show="tabUnderlineVisible"
              :class="[$style.tabUnderline, { [$style.tabUnderlineAnimate]: tabUnderlineAnimate }]"
              :style="tabUnderlineStyle"
              aria-hidden="true"
            ></div>
            <button
              type="button"
              data-indicator-key="hot"
              :class="[$style.commentType, { [$style.active]: tabActiveId == 'hot' }]"
              @click="handleToggleTab('hot')"
            >{{ $t('comment__hot_title') }}</button>
            <button
              type="button"
              data-indicator-key="new"
              :class="[$style.commentType, { [$style.active]: tabActiveId == 'new' }]"
              @click="handleToggleTab('new')"
            >{{ $t('comment__new_title') }}</button>
          </div>
          <div :class="$style.tabRight">
            <span :class="[$style.totalText, { [$style.totalTextHidden]: activeTotal <= 0 }]">
              <common-odometer-number v-if="activeTotal > 0" :value="formattedTotal" :overshoot="true"></common-odometer-number>
            </span>
            <button
              v-if="availableSources.length > 1 && activeSourceLabel"
              type="button"
              :class="$style.sourceBtn"
              :disabled="isResolvingSource"
              ignore-tip
              @click="handleCycleSource"
            >
              <span>{{ activeSourceLabel }}</span>
            </button>
            <button
              type="button"
              :class="$style.refreshBtn"
              :aria-label="$t('comment__refresh')"
              ignore-tip
              @click="handleRefreshComment"
            >
              <RefreshCw :size="13" :stroke-width="2" aria-hidden="true"></RefreshCw>
              <span>{{ $t('comment__refresh') }}</span>
            </button>
          </div>
        </header>

        <main :class="$style.tab_main">
          <transition
            :enter-active-class="$style.tabPaneEnterActive"
            :enter-from-class="$style.tabPaneEnterFrom"
            :leave-active-class="$style.tabPaneLeaveActive"
            :leave-to-class="$style.tabPaneLeaveTo"
          >
            <div v-show="tabActiveId == 'hot'" ref="dom_commentHot" class="scroll" :class="$style.tab_content_scroll">
              <p v-if="hotComment.isLoadError" :class="$style.commentLabel" style="cursor: pointer;" @click="handleGetHotComment(resolvedTrackInfo, hotComment.nextPage, hotComment.limit)">{{ $t('comment__hot_load_error') }}</p>
              <p v-else-if="hotComment.isLoading && !hotComment.list.length" :class="$style.commentLabel">{{ $t('comment__hot_loading') }}</p>
              <comment-floor
                v-if="!hotComment.isLoadError && hotComment.list.length"
                :class="[$style.commentFloor, hotComment.isLoading ? $style.loading : null]"
                :comments="hotComment.list"
                @preview-image="handleOpenImagePreview"
              ></comment-floor>
              <p v-else-if="!hotComment.isLoadError && !hotComment.isLoading" :class="$style.commentLabel">{{ $t('comment__no_content') }}</p>
              <div :class="$style.pagination">
                <material-pagination :count="hotComment.total" :btn-length="5" :limit="hotComment.limit" :page="hotComment.page" @btn-click="handleToggleHotCommentPage"></material-pagination>
              </div>
            </div>
          </transition>
          <transition
            :enter-active-class="$style.tabPaneEnterActive"
            :enter-from-class="$style.tabPaneEnterFrom"
            :leave-active-class="$style.tabPaneLeaveActive"
            :leave-to-class="$style.tabPaneLeaveTo"
          >
            <div v-show="tabActiveId == 'new'" ref="dom_commentNew" class="scroll" :class="$style.tab_content_scroll">
              <p v-if="newComment.isLoadError" :class="$style.commentLabel" style="cursor: pointer;" @click="handleGetNewComment(resolvedTrackInfo, newComment.nextPage, newComment.limit)">{{ $t('comment__new_load_error') }}</p>
              <p v-else-if="newComment.isLoading && !newComment.list.length" :class="$style.commentLabel">{{ $t('comment__new_loading') }}</p>
              <comment-floor
                v-if="!newComment.isLoadError && newComment.list.length"
                :class="[$style.commentFloor, newComment.isLoading ? $style.loading : null]"
                :comments="newComment.list"
                @preview-image="handleOpenImagePreview"
              ></comment-floor>
              <p v-else-if="!newComment.isLoadError && !newComment.isLoading" :class="$style.commentLabel">{{ $t('comment__no_content') }}</p>
              <div :class="$style.pagination">
                <material-pagination :count="newComment.total" :btn-length="5" :limit="newComment.limit" :page="newComment.page" @btn-click="handleToggleCommentPage"></material-pagination>
              </div>
            </div>
          </transition>
        </main>
      </template>
      <div v-else :class="$style.unavailable">
        <p>{{ $t('comment__unavailable') }}</p>
      </div>
    </div>

    <Teleport to="body">
      <transition
        :enter-active-class="$style.lightboxEnterActive"
        :enter-from-class="$style.lightboxHidden"
        :leave-active-class="$style.lightboxLeaveActive"
        :leave-to-class="$style.lightboxHidden"
      >
        <div
          v-if="previewImageUrl"
          :class="$style.lightbox"
          role="dialog"
          aria-modal="true"
          @click="handleCloseImagePreview"
        >
          <img :class="$style.lightboxAmbient" :src="previewImageUrl" alt="" aria-hidden="true">
          <div :class="$style.lightboxScrim" aria-hidden="true"></div>
          <button
            type="button"
            :class="$style.lightboxClose"
            :aria-label="$t('btn_close')"
            ignore-tip
            @click.stop="handleCloseImagePreview"
          >
            <X :size="18" :stroke-width="2.1" aria-hidden="true"></X>
          </button>
          <div :class="$style.lightboxStage">
            <img
              :class="$style.lightboxImage"
              :src="previewImageUrl"
              alt=""
              decoding="async"
              @click.stop
            >
          </div>
        </div>
      </transition>
    </Teleport>
  </div>
</template>

<script>
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from '@common/utils/vueTools'
import { RefreshCw, X } from '@lucide/vue'
import { useI18n } from '@renderer/plugins/i18n'
import { toOldMusicInfo } from '@renderer/utils'
import { LruCache } from '@renderer/utils/lruCache'
import music from '@renderer/utils/musicSdk'
import { getCommentSourceOrder, resolveTrackCandidatesForSource } from '@renderer/core/metadataResolver'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'
import { useSlidingIndicator } from '@renderer/utils/compositions/useSlidingIndicator'
import CommentFloor from './CommentFloor.vue'

const COMMENT_SOURCE_LABELS = {
  wy: '网易云',
  tx: 'QQ音乐',
  kg: '酷狗',
  kw: '酷我',
  mg: '咪咕',
}

const commentCache = new LruCache(8)

export default {
  name: 'MusicComment',
  components: {
    CommentFloor,
    RefreshCw,
    X,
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
    const availableSources = ref([])
    const activeCommentSource = ref('')
    const isResolvingSource = ref(false)
    const resolvedTrackInfo = ref(null)
    const previewImageUrl = ref('')
    let loadSeq = 0

    const handleCloseImagePreview = () => {
      previewImageUrl.value = ''
    }

    const handlePreviewKeydown = (event) => {
      if (event.key !== 'Escape' || !previewImageUrl.value) return
      event.preventDefault()
      event.stopPropagation()
      handleCloseImagePreview()
    }

    const handleOpenImagePreview = (url) => {
      if (!url) return
      previewImageUrl.value = url
    }

    watch(previewImageUrl, (val, prev) => {
      if (val && !prev) {
        window.addEventListener('keydown', handlePreviewKeydown, true)
      } else if (!val && prev) {
        window.removeEventListener('keydown', handlePreviewKeydown, true)
      }
    })

    const activeSourceLabel = computed(() => {
      return COMMENT_SOURCE_LABELS[activeCommentSource.value] ?? activeCommentSource.value
    })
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
    let removeDeepSleepListener = null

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

    const handleGetNewComment = (info, page, limit, expectedSeq = loadSeq) => {
      if (!info || !music[info.source]?.comment) {
        newComment.isLoading = false
        newComment.isLoadError = false
        newComment.list = []
        newComment.total = 0
        return
      }
      newComment.isLoadError = false
      newComment.isLoading = true
      getComment(toOldMusicInfo(info), page, limit).then(comment => {
        if (expectedSeq !== loadSeq) return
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
        if (expectedSeq !== loadSeq || err.message == '取消请求') return
        newComment.isLoadError = true
        newComment.isLoading = false
      })
    }

    const handleGetHotComment = (info, page, limit, expectedSeq = loadSeq) => {
      if (!info || !music[info.source]?.comment) {
        hotComment.isLoading = false
        hotComment.isLoadError = false
        hotComment.list = []
        hotComment.total = 0
        return
      }
      hotComment.isLoadError = false
      hotComment.isLoading = true
      getHotComment(toOldMusicInfo(info), page, limit).then(resp => {
        if (expectedSeq !== loadSeq) return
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
        if (expectedSeq !== loadSeq || err.message == '取消请求') return
        hotComment.isLoadError = true
        hotComment.isLoading = false
      })
    }

    const applySnapshot = (snapshot) => {
      activeCommentSource.value = snapshot.source
      resolvedTrackInfo.value = snapshot.track

      hotComment.isLoading = false
      hotComment.isLoadError = snapshot.hotError
      hotComment.page = 1
      hotComment.nextPage = 1
      hotComment.total = snapshot.hot?.total ?? 0
      hotComment.maxPage = snapshot.hot?.maxPage ?? 1
      hotComment.list = snapshot.hot?.comments ?? []

      newComment.isLoading = false
      newComment.isLoadError = snapshot.newError
      newComment.page = 1
      newComment.nextPage = 1
      newComment.total = snapshot.latest?.total ?? 0
      newComment.maxPage = snapshot.latest?.maxPage ?? 1
      newComment.list = snapshot.latest?.comments ?? []
    }

    const fetchSourceSnapshot = async(baseInfo, targetSource, forceRefresh) => {
      const cacheKey = `${baseInfo.id ?? baseInfo.name}::${targetSource}`
      if (!forceRefresh && commentCache.has(cacheKey)) {
        return commentCache.get(cacheKey)
      }
      const candidates = await resolveTrackCandidatesForSource(baseInfo, targetSource, {
        skipCache: forceRefresh,
        limit: 3,
      })
      if (!candidates.length || !music[targetSource]?.comment) return null

      let fallbackSnapshot = null
      for (const mappedTrack of candidates) {
        const oldInfo = toOldMusicInfo(mappedTrack)
        const [hotRes, newRes] = await Promise.allSettled([
          getHotComment(oldInfo, 1, hotComment.limit),
          getComment(oldInfo, 1, newComment.limit),
        ])
        const hot = hotRes.status === 'fulfilled' ? hotRes.value : null
        const latest = newRes.status === 'fulfilled' ? newRes.value : null
        const snapshot = {
          source: targetSource,
          track: mappedTrack,
          hot,
          latest,
          hotError: hotRes.status === 'rejected',
          newError: newRes.status === 'rejected',
          hasComments: Boolean((hot?.comments?.length ?? 0) > 0 || (latest?.comments?.length ?? 0) > 0 || (hot?.total ?? 0) > 0 || (latest?.total ?? 0) > 0),
        }
        if (snapshot.hasComments) {
          commentCache.set(cacheKey, snapshot)
          return snapshot
        }
        if (!fallbackSnapshot && (!snapshot.hotError || !snapshot.newError)) {
          fallbackSnapshot = snapshot
        }
      }

      if (fallbackSnapshot) {
        commentCache.set(cacheKey, fallbackSnapshot)
      }
      return fallbackSnapshot
    }

    const handleShowComment = async(preferredSource = null, forceRefresh = false) => {
      if (!props.musicInfo) {
        available.value = false
        return
      }
      const nextInfo = 'progress' in props.musicInfo ? props.musicInfo.metadata.musicInfo : props.musicInfo
      const nextId = nextInfo.id ?? ''
      const sources = getCommentSourceOrder(nextInfo.source)
      availableSources.value = sources

      const isSameLoaded = Boolean(nextId) &&
        loadedMusicId.value === nextId &&
        available.value &&
        !forceRefresh &&
        (!preferredSource || preferredSource === activeCommentSource.value)
      const hasCachedData = hotComment.list.length > 0 || newComment.list.length > 0
      const hasError = hotComment.isLoadError || newComment.isLoadError

      currentMusicInfo.value = nextInfo
      loadedMusicId.value = nextId

      if (!sources.length) {
        available.value = false
        return
      }
      available.value = true
      if (isSameLoaded && (hasCachedData || hotComment.isLoading || newComment.isLoading || isResolvingSource.value) && !hasError) {
        void nextTick(() => {
          syncTabUnderline(false)
        })
        return
      }

      const seq = ++loadSeq
      isResolvingSource.value = true
      hotComment.isLoading = true
      hotComment.isLoadError = false
      hotComment.page = 1
      hotComment.nextPage = 1
      hotComment.total = 0
      hotComment.maxPage = 1
      hotComment.list = []

      newComment.isLoading = true
      newComment.isLoadError = false
      newComment.page = 1
      newComment.nextPage = 1
      newComment.total = 0
      newComment.maxPage = 1
      newComment.list = []

      if (preferredSource) {
        activeCommentSource.value = preferredSource
      } else if (!activeCommentSource.value || !sources.includes(activeCommentSource.value)) {
        activeCommentSource.value = sources[0]
      }

      void nextTick(() => {
        syncTabUnderline(false)
      })

      try {
        if (preferredSource) {
          const snapshot = await fetchSourceSnapshot(nextInfo, preferredSource, forceRefresh)
          if (seq !== loadSeq) return
          if (snapshot) {
            applySnapshot(snapshot)
          } else {
            activeCommentSource.value = preferredSource
            resolvedTrackInfo.value = null
            hotComment.isLoading = false
            newComment.isLoading = false
          }
          return
        }

        // 全局统一主线：wy → tx → 原生源，优先采用首个有评论的来源，均无评论则回落首个可用源
        let fallbackSnapshot = null
        for (const src of sources) {
          if (seq !== loadSeq) return
          const snapshot = await fetchSourceSnapshot(nextInfo, src, forceRefresh)
          if (seq !== loadSeq) return
          if (!snapshot) continue
          if (snapshot.hasComments) {
            applySnapshot(snapshot)
            return
          }
          if (!fallbackSnapshot && (!snapshot.hotError || !snapshot.newError)) {
            fallbackSnapshot = snapshot
          }
        }

        if (seq !== loadSeq) return
        if (fallbackSnapshot) {
          applySnapshot(fallbackSnapshot)
        } else {
          activeCommentSource.value = sources[0]
          resolvedTrackInfo.value = null
          hotComment.isLoading = false
          newComment.isLoading = false
        }
      } finally {
        if (seq === loadSeq) {
          isResolvingSource.value = false
          void nextTick(() => {
            dom_commentHot.value?.scrollTo(0, 0)
            dom_commentNew.value?.scrollTo(0, 0)
            syncTabUnderline(false)
          })
        }
      }
    }

    const handleCycleSource = () => {
      if (isResolvingSource.value || availableSources.value.length < 2) return
      const idx = availableSources.value.indexOf(activeCommentSource.value)
      const nextSource = availableSources.value[(idx + 1) % availableSources.value.length]
      void handleShowComment(nextSource, false)
    }

    const handleRefreshComment = () => {
      void handleShowComment(activeCommentSource.value || null, true)
    }

    const handleToggleHotCommentPage = (page) => {
      hotComment.nextPage = page
      handleGetHotComment(resolvedTrackInfo.value, page, hotComment.limit, loadSeq)
    }

    const handleToggleCommentPage = (page) => {
      newComment.nextPage = page
      handleGetNewComment(resolvedTrackInfo.value, page, newComment.limit, loadSeq)
    }

    const handleToggleTab = (id) => {
      if (!available.value || tabActiveId.value == id) return
      tabActiveId.value = id
    }

    watch(() => props.show, (visible) => {
      if (!visible) handleCloseImagePreview()
      if (clearCommentTimer) {
        clearTimeout(clearCommentTimer)
        clearCommentTimer = null
      }
      if (visible) {
        void handleShowComment()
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
          resolvedTrackInfo.value = null
          activeCommentSource.value = ''
        }, 120000)
      }
    })

    watch(() => props.musicInfo?.id, (id) => {
      if (!props.show || !id || id === loadedMusicId.value) return
      void handleShowComment()
    })

    onMounted(() => {
      removeDeepSleepListener = onWindowDeepSleep(() => {
        commentCache.clear()
      })
      if (props.show) void handleShowComment()
    })

    onBeforeUnmount(() => {
      window.removeEventListener('keydown', handlePreviewKeydown, true)
      if (removeDeepSleepListener) {
        removeDeepSleepListener()
        removeDeepSleepListener = null
      }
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
      availableSources,
      activeSourceLabel,
      isResolvingSource,
      resolvedTrackInfo,
      previewImageUrl,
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
      handleCycleSource,
      handleRefreshComment,
      handleOpenImagePreview,
      handleCloseImagePreview,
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

.sourceBtn {
  height: 30px;
  padding: 0 11px;
  border-radius: 999px;
  border: none;
  background: rgba(255, 255, 255, 0.1);
  color: rgba(255, 255, 255, 0.86);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  cursor: pointer;
  transition: background-color 150ms ease, color 150ms ease;

  &:hover:not(:disabled) {
    background: rgba(255, 255, 255, 0.18);
    color: #ffffff;
  }

  &:active:not(:disabled) {
    background: rgba(255, 255, 255, 0.24);
  }

  &:disabled {
    opacity: 0.45;
    cursor: default;
  }
}

.refreshBtn {
  height: 30px;
  padding: 0 11px;
  border-radius: 999px;
  border: none;
  background: rgba(255, 255, 255, 0.1);
  color: rgba(255, 255, 255, 0.88);
  font-size: 12px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  transition: background-color 150ms ease, color 150ms ease;

  &:hover {
    background: rgba(255, 255, 255, 0.18);
    color: #ffffff;
  }

  &:active {
    background: rgba(255, 255, 255, 0.24);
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

.lightbox {
  position: fixed;
  inset: 0;
  z-index: 2200;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 40px;
  box-sizing: border-box;
  overflow: hidden;
  cursor: zoom-out;
  user-select: none;
}

.lightboxAmbient {
  position: absolute;
  inset: -12%;
  width: 124%;
  height: 124%;
  object-fit: cover;
  filter: blur(52px) saturate(1.2);
  opacity: 0.36;
  pointer-events: none;
  z-index: 0;
}

.lightboxScrim {
  position: absolute;
  inset: 0;
  background: radial-gradient(circle at center, rgba(12, 12, 16, 0.68) 0%, rgba(8, 8, 12, 0.88) 100%);
  pointer-events: none;
  z-index: 1;
}

.lightboxClose {
  position: absolute;
  top: 22px;
  right: 24px;
  z-index: 3;
  width: 36px;
  height: 36px;
  border-radius: 50%;
  border: none;
  background: rgba(255, 255, 255, 0.14);
  color: rgba(255, 255, 255, 0.92);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color 150ms ease, color 150ms ease;

  &:hover {
    background: rgba(255, 255, 255, 0.24);
    color: #ffffff;
  }
}

.lightboxStage {
  position: relative;
  z-index: 2;
  max-width: min(90vw, 1120px);
  max-height: 86vh;
  display: flex;
  align-items: center;
  justify-content: center;
}

.lightboxImage {
  display: block;
  max-width: min(90vw, 1120px);
  max-height: 86vh;
  width: auto;
  height: auto;
  border-radius: 14px;
  box-shadow: 0 28px 80px rgba(0, 0, 0, 0.65), 0 6px 20px rgba(0, 0, 0, 0.35);
  cursor: default;
  .mixin-motion-crisp();
}

.lightboxEnterActive {
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out);

  .lightboxImage {
    transition: transform var(--motion-dur-fast) var(--motion-ease-out-cubic);
  }
}

.lightboxLeaveActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-exit);

  .lightboxImage {
    transition: transform var(--motion-dur-quick) var(--motion-ease-exit);
  }
}

.lightboxHidden {
  opacity: 0;

  .lightboxImage {
    transform: scale(0.94);
  }
}

:global(:root.disableAnimation) .lightboxEnterActive,
:global(:root.disableAnimation) .lightboxLeaveActive {
  transition: none;

  .lightboxImage {
    transition: none;
  }
}
</style>
