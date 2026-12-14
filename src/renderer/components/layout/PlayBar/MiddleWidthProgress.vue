<template>
  <div :class="$style.player">
    <div :class="$style.picContent" :aria-label="$t('player__pic_tip')" @contextmenu="handleToMusicLocation" @click="showPlayerDetail">
      <img v-if="musicInfo.pic" :src="musicInfo.pic" decoding="async" @error="imgError">
      <div v-else :class="$style.emptyPic">L<span>X</span></div>
    </div>
    <div :class="$style.infoContent">
      <div :class="$style.title" :aria-label="title + $t('copy_tip')" @click="handleCopy(title)">
        {{ title }}
      </div>
      <div :class="$style.status">{{ statusText }}</div>
    </div>
    <div :class="$style.timeContent">
      <span :class="$style.timeText">{{ nowPlayTimeStr }}</span>
      <div :class="$style.progress">
        <common-progress-bar v-if="!isShowPlayerDetail" :class-name="$style.progressBar" :progress="progress" :handle-transition-end="handleTransitionEnd" :is-active-transition="isActiveTransition" />
      </div>
      <span :class="$style.timeText">{{ maxPlayTimeStr }}</span>
    </div>
    <control-btns />
    <div :class="$style.playBtnContent">
      <div :class="$style.playBtn" :aria-label="$t('player__prev')" @click="playPrev()">
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-prevMusic" />
        </svg>
      </div>
      <div :class="$style.playBtn" :aria-label="isPlay ? $t('player__pause') : $t('player__play')" @click="togglePlay">
        <svg v-if="isPlay" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-pause" />
        </svg>
        <svg v-else version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-play" />
        </svg>
      </div>
      <div :class="$style.playBtn" :aria-label="$t('player__next')" @click="playNext()">
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-nextMusic" />
        </svg>
      </div>
      <div
        :class="[$style.playBtn, $style.playlistBtn, { [$style.active]: isShowPlayList }]"
        class="playlist-btn-toggle"
        :aria-label="$t('player__play_list')"
        @click.stop="togglePlayList($event)"
        @keydown.enter.prevent.stop
      >
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-playlist" />
        </svg>
      </div>
    </div>
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { useRouter } from '@common/utils/vueRouter'
import { clipboardWriteText } from '@common/utils/electron'
import ControlBtns from './ControlBtns.vue'
import usePlayProgress from '@renderer/utils/compositions/usePlayProgress'
import {
  statusText,
  musicInfo,
  isShowPlayerDetail,
  isShowPlayList,
  isPlay,
  playInfo,
  playMusicInfo,
} from '@renderer/store/player/state'
import {
  setMusicInfo,
  setShowPlayerDetail,
  setShowPlayList,
} from '@renderer/store/player/action'
import { appSetting } from '@renderer/store/setting'
import { togglePlay, playNext, playPrev } from '@renderer/core/player'
import { LIST_IDS } from '@common/constants'
import { formatMusicName } from '@renderer/utils'

export default {
  name: 'CorePlayBar',
  components: {
    ControlBtns,
  },
  setup() {
    const router = useRouter()

    const {
      nowPlayTimeStr,
      maxPlayTimeStr,
      progress,
      isActiveTransition,
      handleTransitionEnd,
    } = usePlayProgress()

    const showPlayerDetail = () => {
      if (!playMusicInfo.musicInfo) return
      setShowPlayerDetail(true)
    }
    const handleCopy = (text) => {
      clipboardWriteText(text)
    }

    const imgError = () => {
      setMusicInfo({ pic: null })
    }

    const handleToMusicLocation = () => {
      const listId = playMusicInfo.listId
      if (!listId || listId == LIST_IDS.DOWNLOAD || !playMusicInfo.musicInfo) return
      if (playInfo.playIndex == -1) return
      void router.push({
        path: '/list',
        query: {
          id: listId,
          scrollIndex: playInfo.playIndex,
        },
      })
    }

    const title = computed(() => {
      return musicInfo.name
        ? formatMusicName(appSetting['download.fileName'], musicInfo.name, musicInfo.singer)
        : ''
    })

    const togglePlayList = (e) => {
      e?.currentTarget?.blur?.()
      setShowPlayList(!isShowPlayList.value)
    }

    return {
      musicInfo,
      nowPlayTimeStr,
      maxPlayTimeStr,
      progress,
      isActiveTransition,
      handleTransitionEnd,
      handleCopy,
      imgError,
      statusText,
      title,
      showPlayerDetail,
      isPlay,
      togglePlay,
      playNext,
      playPrev,
      handleToMusicLocation,
      isShowPlayerDetail,
      isShowPlayList,
      togglePlayList,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.player {
  position: relative;
  height: @height-player;
  border-top: 1px solid var(--color-primary-alpha-900);
  box-sizing: border-box;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  contain: strict;
  padding: 8px 12px;
  z-index: 2;
  box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, 0.22);

  * {
    box-sizing: border-box;
  }

  &:before {
    .mixin-after();
    left: 0;
    top: 0;
    width: 100%;
    height: 100%;
    background-color: var(--color-main-background);
    opacity: .96;
    z-index: -1;
  }
}

.picContent {
  height: 100%;
  aspect-ratio: 1 / 1;
  flex: none;
  display: flex;
  justify-content: center;
  align-items: center;
  cursor: pointer;
  transition: transform @spring-smooth;
  border-radius: @radius-md;

  &:active {
    transform: scale(0.96);
  }

  img {
    box-shadow: 0 2px 8px -1px rgba(0, 0, 0, 0.18);
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: @radius-md;
  }

  .emptyPic {
    background-color: var(--color-primary-light-900-alpha-200);
    border-radius: @radius-md;
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--color-primary-light-400-alpha-200);
    user-select: none;
    font-size: 18px;
    font-weight: 600;

    span {
      padding-left: 2px;
    }
  }
}

.infoContent {
  padding: 0 12px;
  flex: auto;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  align-items: flex-start;
  font-size: 13px;
  color: var(--color-font);
  min-width: 0;
  line-height: 1.4;
}

.title {
  max-width: 100%;
  font-size: 12.5px;
  color: var(--color-font-label);
  font-weight: 500;
  cursor: pointer;
  .mixin-ellipsis-1();

  &:hover {
    color: var(--color-font);
  }
}

.status {
  padding-top: 2px;
  font-size: 13px;
  .mixin-ellipsis-1();
  max-width: 100%;
  font-weight: 500;
}

.timeContent {
  width: 32%;
  flex: none;
  color: var(--color-font-label);
  font-size: 12px;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  gap: 8px;
}

.timeText {
  .mixin-tabular-nums();
}

.progress {
  flex: auto;
  position: relative;
  padding: 8px 0;
}

.playBtnContent {
  height: 100%;
  flex: none;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  padding-left: 10px;
  padding-right: 8px;
  gap: 8px;
}

.playBtn {
  flex: none;
  width: 34px;
  height: 34px;
  border-radius: @radius-pill;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color @transition-fast, transform @spring-press, color @transition-fast;
  color: var(--color-button-font);
  cursor: pointer;

  svg {
    width: 18px;
    height: 18px;
    fill: currentColor;
    filter: drop-shadow(0 0 1px rgba(0, 0, 0, 0.15));
  }

  &:hover {
    background-color: var(--color-button-background-hover);
    color: var(--color-font);
  }

  &:active {
    transform: scale(0.88);
    background-color: var(--color-button-background-active);
  }
}

.playlistBtn {
  border-radius: @radius-sm;

  &.active {
    background-color: var(--color-primary-alpha-800);
    color: var(--color-primary);
  }
}
</style>
