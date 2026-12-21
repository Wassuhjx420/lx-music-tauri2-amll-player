<template>
  <div :class="$style.list">
    <div :class="$style.listToolbar">
      <div :class="$style.listHeading">
        <h2 v-if="listName" :class="$style.listTitle">{{ listName }}</h2>
        <span :class="$style.listCount">{{ list.length }}</span>
      </div>
      <div :class="$style.toolbarRight">
        <search-list :list="list" @action="handleMusicSearchAction" />
      </div>
    </div>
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
            <th class="nobreak" style="width: 25%;">{{ $t('music_singer') }}</th>
            <th class="nobreak" style="width: 28%;">{{ $t('music_album') }}</th>
            <th class="nobreak" style="width: 10%;">{{ $t('music_time') }}</th>
          </tr>
        </thead>
      </table>
    </div>
    <div v-show="list.length" ref="dom_listContent" :class="$style.content">
      <base-virtualized-list
        v-if="actionButtonsVisible" ref="listRef" v-slot="{ item, index }" :list="list" key-name="id"
        :item-height="listItemHeight" container-class="scroll" content-class="list"
        @scroll="saveListPosition" @contextmenu.capture="handleListRightClick"
      >
        <div
          class="list-item" :class="[{ [$style.active]: playerInfo.isPlayList && playerInfo.playIndex === index }, { selected: selectedIndex == index || rightClickSelectedIndex == index }, { active: selectedList.includes(item) }, { disabled: !assertApiSupport(item.source) }]"
          @click="handleListItemClick($event, index)" @contextmenu="handleListItemRightClick($event, index)"
        >
          <div class="list-item-cell no-select" :class="$style.num" style="flex: 0 0 5%;">
            <transition name="play-active">
              <div v-if="playerInfo.isPlayList && playerInfo.playIndex === index" :class="$style.playIcon">
                <common-playing-bars :size="15" />
              </div>
              <div v-else class="num">{{ index + 1 }}</div>
            </transition>
          </div>
          <div class="list-item-cell auto name" :aria-label="item.name">
            <common-music-pic v-if="isShowAlbumPic" :music-info="item" :list-id="listId" />
            <span class="select name">{{ item.name }}</span>
            <common-explicit-badge v-if="item.meta.explicit" />
            <span v-if="item.source != 'local' && item.meta._qualitys?.flac24bit" class="no-select badge badge-theme-primary">{{ $t('tag__lossless_24bit') }}</span>
            <span v-else-if="item.source != 'local' && (item.meta._qualitys?.ape || item.meta._qualitys?.flac || item.meta._qualitys?.wav)" class="no-select badge badge-theme-primary">{{ $t('tag__lossless') }}</span>
            <span v-else-if="item.source != 'local' && item.meta._qualitys?.['320k']" class="no-select badge badge-theme-secondary">{{ $t('tag__high_quality') }}</span>
            <span v-if="isShowSource" class="no-select label-source">{{ item.source }}</span>
          </div>
          <div class="list-item-cell" style="flex: 0 0 22%;"><common-singer-links :source="item.source" :singer="item.singer" /></div>
          <div class="list-item-cell" style="flex: 0 0 22%;">
            <span v-if="canOpenAlbum(item)" class="select album-link" :aria-label="item.meta.albumName" @click.stop="toAlbum(item)">{{ item.meta.albumName }}</span>
            <span v-else class="select" :aria-label="item.meta.albumName">{{ item.meta.albumName }}</span>
          </div>
          <div class="list-item-cell" style="flex: 0 0 9%;"><span class="no-select">{{ item.interval || '--/--' }}</span></div>
          <div class="list-item-cell list-item-actions" style="flex: 0 0 16%; padding-left: 0; padding-right: 0;">
            <material-list-buttons :index="index" :download-btn="assertApiSupport(item.source) && item.source != 'local'" @btn-click="handleListBtnClick" />
          </div>
        </div>
      </base-virtualized-list>
      <base-virtualized-list
        v-else ref="listRef" v-slot="{ item, index }" :list="list" key-name="id"
        :item-height="listItemHeight" container-class="scroll" content-class="list"
        @scroll="saveListPosition" @contextmenu.capture="handleListRightClick"
      >
        <div
          class="list-item"
          :class="[{ [$style.active]: playerInfo.isPlayList && playerInfo.playIndex === index }, { selected: selectedIndex == index || rightClickSelectedIndex == index }, { active: selectedList.includes(item) }, { disabled: !assertApiSupport(item.source) }]"
          @click="handleListItemClick($event, index)" @contextmenu="handleListItemRightClick($event, index)"
        >
          <div class="list-item-cell no-select" :class="$style.num" style="flex: 0 0 5%;">
            <transition name="play-active">
              <div v-if="playerInfo.isPlayList && playerInfo.playIndex === index" :class="$style.playIcon">
                <common-playing-bars :size="15" />
              </div>
              <div v-else class="num">{{ index + 1 }}</div>
            </transition>
          </div>
          <div class="list-item-cell auto name">
            <common-music-pic v-if="isShowAlbumPic" :music-info="item" :list-id="listId" />
            <span class="select name" :aria-label="item.name">{{ item.name }}</span>
            <common-explicit-badge v-if="item.meta.explicit" />
            <span v-if="item.source != 'local' && item.meta._qualitys?.flac24bit" class="no-select badge badge-theme-primary">{{ $t('tag__lossless_24bit') }}</span>
            <span v-else-if="item.source != 'local' && (item.meta._qualitys?.ape || item.meta._qualitys?.flac || item.meta._qualitys?.wav)" class="no-select badge badge-theme-primary">{{ $t('tag__lossless') }}</span>
            <span v-else-if="item.source != 'local' && item.meta._qualitys?.['320k']" class="no-select badge badge-theme-secondary">{{ $t('tag__high_quality') }}</span>
            <span v-if="isShowSource" class="no-select label-source">{{ item.source }}</span>
          </div>
          <div class="list-item-cell" style="flex: 0 0 25%;"><common-singer-links :source="item.source" :singer="item.singer" /></div>
          <div class="list-item-cell" style="flex: 0 0 28%;">
            <span v-if="canOpenAlbum(item)" class="select album-link" :aria-label="item.meta.albumName" @click.stop="toAlbum(item)">{{ item.meta.albumName }}</span>
            <span v-else class="select" :aria-label="item.meta.albumName">{{ item.meta.albumName }}</span>
          </div>
          <div class="list-item-cell" style="flex: 0 0 10%;"><span class="no-select">{{ item.interval || '--/--' }}</span></div>
        </div>
      </base-virtualized-list>
    </div>
    <div v-show="!list.length" :class="$style.noItem">
      <p v-text="$t('no_item')" />
    </div>
    <common-list-add-modal
      v-model:show="isShowListAdd" :is-move="isMove" :from-list-id="listId"
      :music-info="selectedAddMusicInfo" :exclude-list-id="excludeListIds" teleport="#view"
    />
    <common-list-add-multiple-modal
      v-model:show="isShowListAddMultiple" :from-list-id="listId"
      :is-move="isMoveMultiple" :music-list="selectedList" :exclude-list-id="excludeListIds" teleport="#view" @confirm="removeAllSelect"
    />
    <common-download-modal v-model:show="isShowDownload" :music-info="selectedDownloadMusicInfo" teleport="#view" :list-id="listId" />
    <common-download-multiple-modal v-model:show="isShowDownloadMultiple" :list="selectedList" teleport="#view" :list-id="listId" @confirm="removeAllSelect" />
    <music-toggle-modal v-model:show="isShowMusicToggleModal" :music-info="selectedToggleMusicInfo" @toggle="toggleSource" />
    <TrackContextMenu
      :show="isShowItemMenu"
      :x="menuLocation.x"
      :y="menuLocation.y"
      :track="menuTargetTrack"
      :liked="isMenuTrackLiked"
      :show-like-action="true"
      :show-add-to-playlist="true"
      :show-move-to="true"
      :show-download="menuCanDownload"
      :show-toggle-source="menuCanToggleSource"
      :show-copy-name="true"
      :can-open-album="menuCanOpenAlbum"
      :show-remove="true"
      @update:show="handleMenuVisibleChange"
      @play="handleMenuPlay"
      @play-next="handleMenuPlayNext"
      @add-to-queue="handleMenuAddToQueue"
      @toggle-like="handleMenuToggleLike"
      @add-to-playlist="handleMenuAddToPlaylist"
      @move-to="handleMenuMoveTo"
      @download="handleMenuDownload"
      @toggle-source="handleMenuToggleSource"
      @copy-name="handleMenuCopyName"
      @open-album="handleMenuOpenAlbum"
      @open-artist="handleMenuOpenArtist"
      @remove="handleMenuRemove"
    />
  </div>
</template>

<script>
import { LIST_IDS } from '@common/constants'
import { useRouter } from '@common/utils/vueRouter'
import { computed, ref } from '@common/utils/vueTools'
import { clipboardWriteText } from '@common/utils/electron'
import { assertApiSupport } from '@renderer/store/utils'
import { addTempPlayList } from '@renderer/store/player/action'
import { addListMusics, removeListMusics, checkListExistMusic } from '@renderer/store/list/action'
import { showToast } from '@renderer/utils/toast'
import TrackContextMenu from '@renderer/components/common/TrackContextMenu.vue'
import SearchList from './components/SearchList.vue'
import MusicToggleModal from './components/MusicToggleModal.vue'
import useListInfo from './useListInfo'
import useList from './useList'
import usePlay from './usePlay'
import useMusicDownload from './useMusicDownload'
import useMusicAdd from './useMusicAdd'
import useMusicActions from './useMusicActions'
import useSearch from './useSearch'
import useListScroll from './useListScroll'
import useMusicToggle from './useMusicToggle'
import { appSetting } from '@renderer/store/setting'
import useAlbumLink from '@renderer/utils/useAlbumLink'
export default {
  name: 'MusicList',
  components: {
    SearchList,
    TrackContextMenu,
    MusicToggleModal,
  },
  props: {
    listId: {
      type: String,
      required: true,
    },
  },
  emits: ['show-menu'],
  setup(props, { emit }) {
    const actionButtonsVisible = appSetting['list.actionButtonsVisible']
    // 用 computed 而不是直接取值，切换设置时行高与封面才能立即响应
    const isShowAlbumPic = computed(() => appSetting['list.isShowAlbumPic'])
    const { canOpenAlbum, toAlbum } = useAlbumLink()
    const router = useRouter()
    const isShowItemMenu = ref(false)
    const menuLocation = ref({ x: 0, y: 0 })
    const menuTargetTrack = ref(null)
    const menuTargetIndex = ref(-1)
    const isMenuTrackLiked = ref(false)
    let menuLikeCheckToken = 0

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

    let scrollIndex = null
    let isAnimation = false
    const handleRestoreScroll = (_scrollIndex, _isAnimation) => {
      scrollIndex = _scrollIndex
      isAnimation = _isAnimation
      if (isAnimation) void restoreScroll(scrollIndex, isAnimation)
      // console.log('handleRestoreScroll', scrollIndex, isAnimation)
    }
    const onLoadedList = () => {
      // console.log('restoreScroll', scrollIndex, isAnimation)
      void restoreScroll(scrollIndex, isAnimation)
    }

    const {
      rightClickSelectedIndex,
      selectedIndex,
      dom_listContent,
      listRef,
      list,
      listName,
      playerInfo,
      setSelectedIndex,
      isShowSource,
      excludeListIds,
    } = useListInfo({ props, onLoadedList })

    const {
      selectedList,
      listItemHeight,
      handleSelectData,
      removeAllSelect,
    } = useList({ listRef, list })

    const {
      handlePlayMusic,
      doubleClickPlay,
    } = usePlay({ props, selectedList, list, removeAllSelect })

    const {
      isShowListAdd,
      isMove,
      isShowListAddMultiple,
      isMoveMultiple,
      selectedAddMusicInfo,
      handleShowMusicAddModal,
      handleShowMusicMoveModal,
    } = useMusicAdd({ selectedList, list })

    const {
      isShowDownload,
      isShowDownloadMultiple,
      selectedDownloadMusicInfo,
      handleShowDownloadModal,
    } = useMusicDownload({ selectedList, list })

    const {
      handleShowMusicToggleModal,
      isShowMusicToggleModal,
      selectedToggleMusicInfo,
      toggleSource,
    } = useMusicToggle(props, list)

    const {
      handleSearch,
      handleCopyName,
      handleRemoveMusic,
    } = useMusicActions({ props, list, removeAllSelect, selectedList })

    const { handleMusicSearchAction } = useSearch({
      setSelectedIndex,
      handlePlayMusic,
      listRef,
    })

    const { saveListPosition, restoreScroll } = useListScroll({ props, listRef, list, handleRestoreScroll })


    const handleListItemClick = (event, index) => {
      if (rightClickSelectedIndex.value > -1) return
      handleSelectData(index)
      doubleClickPlay(index)
    }
    const handleListItemRightClick = (event, index) => {
      const track = list.value[index]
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
      if (menuTargetIndex.value >= 0) handlePlayMusic(menuTargetIndex.value)
    }
    const handleMenuPlayNext = () => {
      const track = menuTargetTrack.value
      if (!track) return
      addTempPlayList([{ listId: props.listId, musicInfo: track, isTop: true }])
      showToast('已添加到下一首播放')
    }
    const handleMenuAddToQueue = () => {
      const track = menuTargetTrack.value
      if (!track) return
      addTempPlayList([{ listId: props.listId, musicInfo: track, isTop: false }])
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
    const handleMenuMoveTo = () => {
      if (menuTargetIndex.value >= 0) handleShowMusicMoveModal(menuTargetIndex.value)
    }
    const handleMenuDownload = () => {
      if (menuTargetIndex.value >= 0) handleShowDownloadModal(menuTargetIndex.value)
    }
    const handleMenuToggleSource = () => {
      if (menuTargetIndex.value >= 0) handleShowMusicToggleModal(menuTargetIndex.value)
    }
    const handleMenuCopyName = () => {
      if (menuTargetIndex.value < 0) return
      handleCopyName(menuTargetIndex.value)
      showToast('已复制歌曲名')
    }
    const handleMenuOpenAlbum = () => {
      const track = menuTargetTrack.value
      if (track) toAlbum(track)
    }
    const handleMenuOpenArtist = (artistName) => {
      const track = menuTargetTrack.value
      if (!track || track.source === 'local' || !artistName) return
      void router.push({
        path: '/singer/detail',
        query: { source: track.source, name: artistName },
      })
    }
    const handleMenuRemove = () => {
      if (menuTargetIndex.value >= 0) void handleRemoveMusic(menuTargetIndex.value)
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
          handlePlayMusic(index, true)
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

    return {
      listItemHeight,
      handleListItemClick,
      selectedList,
      handleListItemRightClick,
      removeAllSelect,
      handleListBtnClick,
      rightClickSelectedIndex,
      selectedIndex,
      dom_listContent,
      listRef,
      excludeListIds,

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
      handleMenuMoveTo,
      handleMenuDownload,
      handleMenuToggleSource,
      handleMenuCopyName,
      handleMenuOpenAlbum,
      handleMenuOpenArtist,
      handleMenuRemove,

      handleListRightClick,
      assertApiSupport,

      isShowListAdd,
      isMove,
      isShowListAddMultiple,
      isMoveMultiple,
      selectedAddMusicInfo,

      isShowDownload,
      isShowDownloadMultiple,
      selectedDownloadMusicInfo,

      scrollToTop,

      handleMusicSearchAction,

      list,
      listName,
      playerInfo,

      saveListPosition,
      isShowSource,
      handleRestoreScroll,

      actionButtonsVisible,
      isShowAlbumPic,
      canOpenAlbum,
      toAlbum,

      isShowMusicToggleModal,
      selectedToggleMusicInfo,
      toggleSource,
    }
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.list {
  overflow: hidden;
  height: 100%;
  flex: auto;
  min-width: 0;
  display: flex;
  flex-flow: column nowrap;
  padding-top: 6px;
  box-sizing: border-box;

  :global(.list-item) {
    &.active {
      color: var(--color-primary);
    }
  }
  :global {
    .label-source {
      color: var(--color-primary);
      padding: 5px;
      font-size: .8em;
      line-height: 1.2;
      opacity: .75;
      display: inline-block;
    }
  }
}

.listToolbar {
  flex: none;
  height: 38px;
  padding: 0 calc(var(--ym-lib-switch-w, 248px) + 38px) 0 24px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  box-sizing: border-box;
  position: relative;
  z-index: 25;
}

.listHeading {
  flex: 1 1 auto;
  min-width: 80px;
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.toolbarRight {
  flex: 0 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 10px;
}

.listTitle {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  letter-spacing: -0.015em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.listCount {
  flex: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-faint);
  font-variant-numeric: tabular-nums;
}
.num {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  position: relative;
}
.playIcon {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;

  color: var(--color-primary);
  opacity: 1;
}
.content {
  min-height: 0;
  font-size: 14px;
  display: flex;
  flex-flow: column nowrap;
  flex: auto;
}

.noItem {
  position: relative;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  align-items: center;

  p {
    font-size: 24px;
    color: var(--color-font-label);
  }
}

</style>
