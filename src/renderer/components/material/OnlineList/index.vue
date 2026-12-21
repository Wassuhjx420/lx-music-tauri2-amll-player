<template>
  <div :class="$style.songList">
    <!-- <transition enter-active-class="animated-fast fadeIn" leave-active-class="animated-fast fadeOut"> -->
    <div :class="$style.list">
      <div class="thead">
        <table>
          <thead>
            <tr v-if="actionButtonsVisible">
              <th class="num" style="width: 5%;">#</th>
              <th class="nobreak" :class="{ 'with-pic': isShowAlbumPic }">{{ $t('music_name') }}</th>
              <th class="nobreak" style="width: 22%;">{{ $t('music_singer') }}</th>
              <th class="nobreak" style="width: 22%;">{{ $t('music_album') }}</th>
              <th class="nobreak" style="width: 9%;">{{ $t('music_time') }}</th>
              <th class="nobreak" style="width: 16%;">{{ $t('action') }}</th>
            </tr>
            <tr v-else>
              <th class="num" style="width: 5%;">#</th>
              <th class="nobreak" :class="{ 'with-pic': isShowAlbumPic }">{{ $t('music_name') }}</th>
              <th class="nobreak" style="width: 24%;">{{ $t('music_singer') }}</th>
              <th class="nobreak" style="width: 27%;">{{ $t('music_album') }}</th>
              <th class="nobreak" style="width: 10%;">{{ $t('music_time') }}</th>
            </tr>
          </thead>
        </table>
      </div>
      <div :class="$style.content">
        <div v-show="!noItem" ref="dom_listContent" :class="$style.content">
          <base-virtualized-list v-if="actionButtonsVisible" ref="listRef" :list="list" key-name="id" :item-height="listItemHeight" container-class="scroll" content-class="list" @contextmenu.capture="handleListRightClick">
            <template #default="{ item, index }">
              <div
                class="list-item"
                :class="[
                  { selected: rightClickSelectedIndex == index },
                  { active: selectedList.includes(item) },
                  { playing: isPlayingItem(item) },
                ]"
                @click="handleListItemClick($event, index)" @contextmenu="handleListItemRightClick($event, index)"
              >
                <div class="list-item-cell no-select num" style="flex: 0 0 5%;" @click.stop>
                  <common-playing-bars v-if="isPlayingItem(item)" :size="15" :class="$style.playingIcon" />
                  <template v-else>{{ index + 1 }}</template>
                </div>
                <div class="list-item-cell auto name">
                  <common-music-pic v-if="isShowAlbumPic" :music-info="item" :fallback-pic="fallbackPic" />
                  <span class="select name" :aria-label="item.name">{{ item.name }}</span>
                  <common-explicit-badge v-if="explicitIds && explicitIds.has(item.id)" />
                  <span v-if="item.meta._qualitys.flac24bit" class="no-select badge badge-theme-primary">{{ $t('tag__lossless_24bit') }}</span>
                  <span v-else-if="item.meta._qualitys.ape || item.meta._qualitys.flac || item.meta._qualitys.wav" class="no-select badge badge-theme-primary">{{ $t('tag__lossless') }}</span>
                  <span v-else-if="item.meta._qualitys['320k']" class="no-select badge badge-theme-secondary">{{ $t('tag__high_quality') }}</span>
                  <span v-if="sourceTag" class="no-select badge badge-theme-tertiary">{{ item.source }}</span>
                </div>
                <div class="list-item-cell" style="flex: 0 0 22%;"><common-singer-links :source="item.source" :singer="item.singer" /></div>
                <div class="list-item-cell" style="flex: 0 0 22%;">
                  <span v-if="canOpenAlbum(item)" class="select album-link" :aria-label="item.meta.albumName" @click.stop="toAlbum(item)">{{ item.meta.albumName }}</span>
                  <span v-else class="select" :aria-label="item.meta.albumName">{{ item.meta.albumName }}</span>
                </div>
                <div class="list-item-cell" style="flex: 0 0 9%;"><span class="no-select">{{ item.interval || '--/--' }}</span></div>
                <div class="list-item-cell list-item-actions" style="flex: 0 0 16%; padding-left: 0; padding-right: 0;">
                  <material-list-buttons :index="index" :remove-btn="false" :download-btn="assertApiSupport(item.source)" :play-btn="checkApiSource ? assertApiSupport(item.source) : true" @btn-click="handleListBtnClick" />
                </div>
              </div>
            </template>
            <template #footer>
              <div :class="$style.pagination">
                <material-pagination :count="total" :limit="limit" :page="page" @btn-click="$emit('togglePage', $event)" />
              </div>
            </template>
          </base-virtualized-list>
          <base-virtualized-list v-else ref="listRef" :list="list" key-name="id" :item-height="listItemHeight" container-class="scroll" content-class="list" @contextmenu.capture="handleListRightClick">
            <template #default="{ item, index }">
              <div
                class="list-item"
                :class="[
                  { selected: rightClickSelectedIndex == index },
                  { active: selectedList.includes(item) },
                  { playing: isPlayingItem(item) },
                ]"
                @click="handleListItemClick($event, index)" @contextmenu="handleListItemRightClick($event, index)"
              >
                <div class="list-item-cell no-select num" style="flex: 0 0 5%;" @click.stop>
                  <common-playing-bars v-if="isPlayingItem(item)" :size="15" :class="$style.playingIcon" />
                  <template v-else>{{ index + 1 }}</template>
                </div>
                <div class="list-item-cell auto name">
                  <common-music-pic v-if="isShowAlbumPic" :music-info="item" :fallback-pic="fallbackPic" />
                  <span class="select name" :aria-label="item.name">{{ item.name }}</span>
                  <common-explicit-badge v-if="explicitIds && explicitIds.has(item.id)" />
                  <span v-if="item.meta._qualitys.flac24bit" class="no-select badge badge-theme-primary">{{ $t('tag__lossless_24bit') }}</span>
                  <span v-else-if="item.meta._qualitys.ape || item.meta._qualitys.flac || item.meta._qualitys.wav" class="no-select badge badge-theme-primary">{{ $t('tag__lossless') }}</span>
                  <span v-else-if="item.meta._qualitys['320k']" class="no-select badge badge-theme-secondary">{{ $t('tag__high_quality') }}</span>
                  <span v-if="sourceTag" class="no-select badge badge-theme-tertiary">{{ item.source }}</span>
                </div>
                <div class="list-item-cell" style="flex: 0 0 24%;"><common-singer-links :source="item.source" :singer="item.singer" /></div>
                <div class="list-item-cell" style="flex: 0 0 27%;">
                  <span v-if="canOpenAlbum(item)" class="select album-link" :aria-label="item.meta.albumName" @click.stop="toAlbum(item)">{{ item.meta.albumName }}</span>
                  <span v-else class="select" :aria-label="item.meta.albumName">{{ item.meta.albumName }}</span>
                </div>
                <div class="list-item-cell" style="flex: 0 0 10%;"><span class="no-select">{{ item.interval || '--/--' }}</span></div>
              </div>
            </template>
            <template #footer>
              <div :class="$style.pagination">
                <material-pagination :count="total" :limit="limit" :page="page" @btn-click="$emit('togglePage', $event)" />
              </div>
            </template>
          </base-virtualized-list>
        </div>
        <transition
          :enter-active-class="$style.noitemEnterActive"
          :enter-from-class="$style.noitemHidden"
          :leave-active-class="$style.noitemLeaveActive"
          :leave-to-class="$style.noitemHidden"
        >
          <div v-show="noItem" :class="$style.noitem">
            <p v-text="noItem" />
          </div>
        </transition>
      </div>
    </div>
    <!-- </transition> -->
    <!-- <material-flow-btn :show="isShowEditBtn && assertApiSupport(source)" :remove-btn="false" @btn-click="handleFlowBtnClick" /> -->
    <!-- <common-download-modal v-model:show="isShowDownload" :music-info="selectedDownloadMusicInfo" teleport="#view" />
    <common-download-multiple-modal v-model:show="isShowDownloadMultiple" :list="selectedList" teleport="#view" @confirm="removeAllSelect" /> -->
    <common-list-add-modal v-model:show="isShowListAdd" :music-info="selectedAddMusicInfo" teleport="#view" />
    <common-list-add-multiple-modal v-model:show="isShowListAddMultiple" :music-list="selectedList" teleport="#view" @confirm="removeAllSelect" />
    <common-download-modal v-model:show="isShowDownload" :music-info="selectedDownloadMusicInfo" teleport="#view" />
    <common-download-multiple-modal v-model:show="isShowDownloadMultiple" :list="selectedList" teleport="#view" @confirm="removeAllSelect" />
    <TrackContextMenu
      :show="isShowItemMenu"
      :x="menuLocation.x"
      :y="menuLocation.y"
      :track="menuTargetTrack"
      :liked="isMenuTrackLiked"
      :show-like-action="true"
      :show-add-to-playlist="true"
      :show-download="menuCanDownload"
      :show-toggle-source="menuCanToggleSource"
      :show-copy-name="true"
      :can-open-album="menuCanOpenAlbum"
      @update:show="handleMenuVisibleChange"
      @play="handleMenuPlay"
      @play-next="handleMenuPlayNext"
      @add-to-queue="handleMenuAddToQueue"
      @toggle-like="handleMenuToggleLike"
      @add-to-playlist="handleMenuAddToPlaylist"
      @download="handleMenuDownload"
      @toggle-source="handleMenuToggleSource"
      @copy-name="handleMenuCopyName"
      @open-album="handleMenuOpenAlbum"
      @open-artist="handleMenuOpenArtist"
    />
    <MusicToggleModal
      v-model:show="isShowMusicToggleModal"
      :music-info="selectedToggleMusicInfo || undefined"
      @toggle="handleConfirmToggleSource"
    />
  </div>
</template>

<script>
import { LIST_IDS } from '@common/constants'
import { clipboardWriteText } from '@common/utils/electron'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { assertApiSupport } from '@renderer/store/utils'
import { ref, computed, nextTick, watch } from '@common/utils/vueTools'
import { playMusicInfo } from '@renderer/store/player/state'
import { addTempPlayList } from '@renderer/store/player/action'
import { addListMusics, removeListMusics, checkListExistMusic } from '@renderer/store/list/action'
import { playNext } from '@renderer/core/player'
import { formatMusicName } from '@renderer/utils/index'
import { showToast } from '@renderer/utils/toast'
import useList from './useList'
import usePlay from './usePlay'
import useMusicDownload from './useMusicDownload'
import useMusicAdd from './useMusicAdd'
import useMusicActions from './useMusicActions'
import { appSetting } from '@renderer/store/setting'
import useAlbumLink from '@renderer/utils/useAlbumLink'
import TrackContextMenu from '@renderer/components/common/TrackContextMenu.vue'
import MusicToggleModal from '@renderer/views/List/MusicList/components/MusicToggleModal.vue'
export default {
  name: 'MaterialOnlineList',
  components: {
    TrackContextMenu,
    MusicToggleModal,
  },
  props: {
    list: {
      type: Array,
      default() {
        return []
      },
    },
    page: {
      type: Number,
      required: true,
    },
    limit: {
      type: Number,
      required: true,
    },
    total: {
      type: Number,
      required: true,
    },
    sourceTag: {
      type: Boolean,
      default: false,
    },
    // explicit 曲目的 id 集合。只有专辑页会传，其它用到本组件的地方
    // （在线歌单详情 / 搜索结果 / 排行榜）不传就不显示小标。
    explicitIds: {
      type: Set,
      default: null,
    },
    // 专辑详情页传给所有行的兜底封面（页面头部大封面的 URL）
    fallbackPic: {
      type: String,
      default: '',
    },
    noItem: {
      type: String,
      default: '',
    },
    checkApiSource: {
      type: Boolean,
      default: false,
    },
  },
  emits: ['show-menu', 'play-list', 'togglePage'],
  setup(props, { emit }) {
    const actionButtonsVisible = appSetting['list.actionButtonsVisible']
    // 用 computed 而不是直接取值，切换设置时行高与封面才能立即响应
    const isShowAlbumPic = computed(() => appSetting['list.isShowAlbumPic'])
    const { canOpenAlbum, toAlbum } = useAlbumLink()
    const router = useRouter()
    const route = useRoute()
    const rightClickSelectedIndex = ref(-1)
    const dom_listContent = ref(null)
    const listRef = ref(null)
    const isShowItemMenu = ref(false)
    const menuLocation = ref({ x: 0, y: 0 })
    const menuTargetTrack = ref(null)
    const menuTargetIndex = ref(-1)
    const isMenuTrackLiked = ref(false)
    let menuLikeCheckToken = 0
    const isShowMusicToggleModal = ref(false)
    const selectedToggleMusicInfo = ref(null)

    const menuCanDownload = computed(() => {
      const t = menuTargetTrack.value
      return !!t && !!appSetting['download.enable'] && t.source !== 'local' && assertApiSupport(t.source)
    })
    const menuCanToggleSource = computed(() => {
      const t = menuTargetTrack.value
      return !!t && t.source !== 'local'
    })
    const menuCanOpenAlbum = computed(() => {
      const t = menuTargetTrack.value
      return !!t && canOpenAlbum(t)
    })

    const {
      selectedList,
      listItemHeight,
      handleSelectData,
      removeAllSelect,
    } = useList({ props, listRef })

    const {
      doubleClickPlay,
    } = usePlay({ selectedList, props, removeAllSelect, emit })

    const {
      isShowListAdd,
      isShowListAddMultiple,
      selectedAddMusicInfo,
      handleShowMusicAddModal,
    } = useMusicAdd({ selectedList, props })

    const {
      isShowDownload,
      isShowDownloadMultiple,
      selectedDownloadMusicInfo,
      handleShowDownloadModal,
    } = useMusicDownload({ selectedList, props })

    const {
      handleSearch,
    } = useMusicActions({ props })

    let lastHandledLocateKey = ''
    const tryLocateFromRoute = () => {
      const trackId = typeof route.query.locateTrackId === 'string' ? route.query.locateTrackId : ''
      if (!trackId || !props.list.length || !listRef.value) return
      const token = String(route.query.locateToken ?? '')
      const key = `${route.path}|${token}|${trackId}`
      if (key === lastHandledLocateKey) return
      const idx = props.list.findIndex(item => item.id === trackId)
      if (idx < 0) return
      lastHandledLocateKey = key
      void nextTick(() => {
        listRef.value?.scrollToIndex?.(idx, -150, true)
      })
    }

    watch([
      () => route.query.locateTrackId,
      () => route.query.locateToken,
      () => props.list,
    ], () => {
      tryLocateFromRoute()
    }, { immediate: true })

    const handleListItemClick = (event, index) => {
      if (rightClickSelectedIndex.value > -1) return
      handleSelectData(index)
      doubleClickPlay(index)
    }
    const handleListItemRightClick = (event, index) => {
      const track = props.list[index]
      if (!track) return
      rightClickSelectedIndex.value = index
      menuTargetIndex.value = index
      menuTargetTrack.value = track
      menuLocation.value = { x: event.clientX, y: event.clientY }
      isMenuTrackLiked.value = false
      isShowItemMenu.value = true
      emit('show-menu')
      const token = ++menuLikeCheckToken
      void checkListExistMusic(LIST_IDS.LOVE, track.id).then(liked => {
        if (token !== menuLikeCheckToken) return
        isMenuTrackLiked.value = liked
      })
    }
    const handleMenuVisibleChange = (val) => {
      isShowItemMenu.value = val
      if (!val) rightClickSelectedIndex.value = -1
    }
    const handleMenuPlay = () => {
      if (menuTargetIndex.value >= 0) emit('play-list', menuTargetIndex.value)
    }
    const handleMenuPlayNext = () => {
      const track = menuTargetTrack.value
      if (!track) return
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo: track, isTop: true }])
      showToast('已添加到下一首播放')
    }
    const handleMenuAddToQueue = () => {
      const track = menuTargetTrack.value
      if (!track) return
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo: track, isTop: false }])
      showToast('已加入播放队列')
    }
    const handleMenuToggleLike = async() => {
      const track = menuTargetTrack.value
      if (!track) return
      menuLikeCheckToken++
      if (isMenuTrackLiked.value) {
        await removeListMusics({ listId: LIST_IDS.LOVE, ids: [track.id] })
        isMenuTrackLiked.value = false
        showToast('已取消喜欢')
      } else {
        await addListMusics(LIST_IDS.LOVE, [track])
        isMenuTrackLiked.value = true
        showToast('已添加到我喜欢的音乐')
      }
    }
    const handleMenuAddToPlaylist = () => {
      if (menuTargetIndex.value >= 0) handleShowMusicAddModal(menuTargetIndex.value)
    }
    const handleMenuDownload = () => {
      if (menuTargetIndex.value >= 0) handleShowDownloadModal(menuTargetIndex.value)
    }
    const handleMenuToggleSource = () => {
      const track = menuTargetTrack.value
      if (!track) return
      selectedToggleMusicInfo.value = track
      void nextTick(() => {
        isShowMusicToggleModal.value = true
      })
    }
    const handleConfirmToggleSource = (toggleMusicInfo) => {
      isShowMusicToggleModal.value = false
      if (!toggleMusicInfo) return
      addTempPlayList([{ listId: LIST_IDS.PLAY_LATER, musicInfo: toggleMusicInfo, isTop: true }])
      void playNext(true)
      showToast('已切换音源并播放')
    }
    const handleMenuCopyName = () => {
      const track = menuTargetTrack.value
      if (!track) return
      clipboardWriteText(formatMusicName(appSetting['download.fileName'], track.name, track.singer))
      showToast('已复制歌曲名')
    }
    const handleMenuOpenAlbum = () => {
      const track = menuTargetTrack.value
      if (!track) return
      toAlbum(track)
    }
    const handleMenuOpenArtist = (artistName) => {
      const track = menuTargetTrack.value
      if (!track || track.source === 'local' || !artistName) return
      void router.push({
        path: '/singer/detail',
        query: { source: track.source, name: artistName },
      })
    }
    const handleListRightClick = (event) => {
      if (!event.target.classList.contains('select')) return
      event.stopImmediatePropagation()
      let classList = dom_listContent.value.classList
      classList.add('copying')
      window.requestAnimationFrame(() => {
        let str = window.getSelection().toString()
        classList.remove('copying')
        str = str.split(/\n\n/).map(s => s.replace(/\n/g, '  ')).join('\n').trim()
        if (!str.length) return
        clipboardWriteText(str)
      })
    }
    const handleListBtnClick = ({ action, index }) => {
      switch (action) {
        case 'download':
          handleShowDownloadModal(index, true)
          break
        case 'play':
          emit('play-list', index)
          break
        case 'search':
          handleSearch(index)
          break
        case 'listAdd':
          handleShowMusicAddModal(index, true)
          break
      }
    }
    const scrollToTop = () => {
      listRef.value.scrollTo(0, true)
    }

    const isPlayingItem = (item) => {
      const playing = playMusicInfo.musicInfo
      if (!playing) return false
      const playingId = 'progress' in playing ? playing.metadata.musicInfo.id : playing.id
      return playingId === item.id
    }

    return {
      isPlayingItem,
      listItemHeight,
      handleListItemClick,
      selectedList,
      handleListItemRightClick,
      removeAllSelect,
      handleListBtnClick,
      rightClickSelectedIndex,
      dom_listContent,
      listRef,

      isShowItemMenu,
      menuLocation,
      menuTargetTrack,
      isMenuTrackLiked,
      menuCanDownload,
      menuCanToggleSource,
      menuCanOpenAlbum,
      handleMenuVisibleChange,
      handleMenuPlay,
      handleMenuPlayNext,
      handleMenuAddToQueue,
      handleMenuToggleLike,
      handleMenuAddToPlaylist,
      handleMenuDownload,
      handleMenuToggleSource,
      handleMenuCopyName,
      handleMenuOpenAlbum,
      handleMenuOpenArtist,
      isShowMusicToggleModal,
      selectedToggleMusicInfo,
      handleConfirmToggleSource,

      handleListRightClick,
      assertApiSupport,

      isShowListAdd,
      isShowListAddMultiple,
      selectedAddMusicInfo,

      isShowDownload,
      isShowDownloadMultiple,
      selectedDownloadMusicInfo,

      scrollToTop,
      actionButtonsVisible,
      isShowAlbumPic,
      canOpenAlbum,
      toAlbum,
    }
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';
.songList {
  overflow: hidden;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  position: relative;
}

.list {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  font-size: 14px;
}

.content {
  flex: auto;
  min-height: 0;
  position: relative;
  height: 100%;
}

.pagination {
  text-align: center;
  padding: 15px 0;
  // left: 50%;
  // transform: translateX(-50%);
}
.noitem {
  position: absolute;
  top: 0;
  left: 0;
  height: 100%;
  width: 100%;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  align-items: center;
  // background-color: var(--color-000);

  p {
    font-size: 24px;
    color: var(--color-font-label);
  }
}

.playingIcon {
  color: var(--color-primary);
  vertical-align: middle;
}

.noitemEnterActive {
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out-cubic);
}

.noitemLeaveActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-in-cubic);
}

.noitemHidden {
  opacity: 0;
}

</style>
