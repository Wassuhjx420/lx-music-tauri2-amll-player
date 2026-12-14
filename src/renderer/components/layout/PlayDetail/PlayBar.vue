<template>
  <div :class="$style.footer">
    <div :class="$style.footerMain">
      <control-btns />
      <div :class="$style.progressContainer">
        <div :class="$style.progressContent">
          <common-progress-bar
            :class-name="$style.progress"
            :progress="progress"
            :handle-transition-end="handleTransitionEnd"
            :is-active-transition="isActiveTransition"
          />
        </div>
      </div>
      <div :class="$style.timeLabel">
        <span :class="$style.status">{{ status }}</span>
        <span>{{ nowPlayTimeStr }}</span>
        <span :class="$style.timeDivider">/</span>
        <span>{{ maxPlayTimeStr }}</span>
      </div>
    </div>
    <div :class="$style.playControl">
      <button type="button" :class="$style.playBtn" :aria-label="$t('player__prev')" @click="playPrev()">
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-prevMusic" />
        </svg>
      </button>
      <button type="button" :class="[$style.playBtn, $style.primaryPlayBtn]" :aria-label="isPlay ? $t('player__pause') : $t('player__play')" @click="togglePlay">
        <svg v-if="isPlay" version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-pause" />
        </svg>
        <svg v-else version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-play" />
        </svg>
      </button>
      <button type="button" :class="$style.playBtn" :aria-label="$t('player__next')" @click="playNext()">
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-nextMusic" />
        </svg>
      </button>
      <button
        type="button"
        :class="[$style.playBtn, $style.playlistBtn, { [$style.active]: isShowPlayList }]"
        class="playlist-btn-toggle"
        :aria-label="$t('player__play_list')"
        @click.stop="togglePlayList($event)"
        @keydown.enter.prevent.stop
      >
        <svg version="1.1" xmlns="http://www.w3.org/2000/svg" xlink="http://www.w3.org/1999/xlink" height="100%" viewBox="0 0 1024 1024" space="preserve">
          <use xlink:href="#icon-playlist" />
        </svg>
      </button>
    </div>
  </div>
</template>

<script setup>
import { playNext, playPrev, togglePlay } from '@renderer/core/player'
import { status, isPlay, isShowPlayList } from '@renderer/store/player/state'
import { setShowPlayList } from '@renderer/store/player/action'
import usePlayProgress from '@renderer/utils/compositions/usePlayProgress'

import ControlBtns from './components/ControlBtns.vue'

const togglePlayList = (e) => {
  e?.currentTarget?.blur?.()
  setShowPlayList(!isShowPlayList.value)
}

const {
  nowPlayTimeStr,
  maxPlayTimeStr,
  progress,
  isActiveTransition,
  handleTransitionEnd,
} = usePlayProgress()

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.footer {
  --color-content-background-alpha-600: var(--play-detail-surface);
  --color-font: var(--play-detail-text);
  --color-font-label: var(--play-detail-text-muted);
  --color-button-font: var(--color-1000);
  --color-primary: var(--play-detail-accent);
  --color-primary-dark-100: var(--play-detail-accent-strong);
  flex: 0 0 112px;
  overflow: hidden;
  display: flex;
  align-items: center;
  gap: clamp(18px, 4vw, 60px);
  padding: 10px clamp(20px, 4vw, 64px) 16px;
  border-top: 1px solid rgba(235, 245, 242, .16);
  background: linear-gradient(180deg, rgba(8, 14, 22, .42) 0%, rgba(8, 14, 22, .68) 100%);
  box-shadow: inset 0 0.5px 0 rgba(255, 255, 255, .14);
  contain: layout style paint;
}

.footerMain {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-flow: column nowrap;
  gap: 7px;
  overflow: hidden;
}

.progressContainer {
  width: 100%;
  position: relative;
  padding: 1px 0;
}

.progressContent {
  position: relative;
  height: 14px;
  padding: 4px 0;
  width: 100%;
}

.progress {
  height: 100%;
}

.timeLabel {
  width: 100%;
  height: 16px;
  display: flex;
  align-items: center;
  gap: 5px;
  font-variant-numeric: tabular-nums;

  span {
    font-size: 12px;
    color: var(--play-detail-text-muted);
  }

  span:not(.status) {
    flex: none;
    white-space: nowrap;
  }
}

.status {
  flex: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.timeDivider {
  opacity: .55;
}

.playControl {
  flex: none;
  height: 48px;
  display: flex;
  justify-content: center;
  align-items: center;
  gap: 8px;
  color: var(--play-detail-text);
}

.playBtn {
  width: 34px;
  height: 34px;
  padding: 8px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 0;
  border-radius: 50%;
  background-color: transparent;
  color: var(--play-detail-text-muted);
  transition: background-color @transition-fast, color @transition-fast, transform @transition-fast;
  cursor: pointer;

  svg {
    fill: currentColor;
    filter: drop-shadow(0 0 1px rgba(0, 0, 0, .2));
  }

  &:hover {
    background-color: rgba(255, 255, 255, .1);
  }

  &:active {
    transform: scale(.92);
  }
}

.primaryPlayBtn {
  width: 46px;
  height: 46px;
  padding: 11px;
  color: var(--color-button-font);
  background-color: var(--play-detail-accent-strong);

  &:hover {
    color: var(--color-button-font);
    background-color: var(--play-detail-accent);
  }
}

.playlistBtn {
  border-radius: 8px;

  &.active {
    background-color: rgba(255, 255, 255, .18);
    color: var(--play-detail-text);
  }
}

@media (max-width: 640px) {
  .footer {
    flex-basis: 126px;
    gap: 12px;
    padding: 8px 16px 14px;
  }

  .footerMain {
    gap: 4px;
  }

  .playControl {
    gap: 3px;
  }

  .playBtn {
    width: 30px;
    height: 30px;
    padding: 7px;
  }

  .primaryPlayBtn {
    width: 40px;
    height: 40px;
    padding: 9px;
  }
}
</style>
