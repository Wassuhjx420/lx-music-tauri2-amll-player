<template>
  <button v-if="!hideButton" :class="$style.btn" :aria-label="$t('player__sound_effect')" @click="visible = true">
    <svg-icon name="tune-variant" />
  </button>
  <material-modal :show="visible" :close-btn="false" bg-close="bg-close" :teleport="teleport" @close="visible = false">
    <header :class="$style.modalHeader">
      <h2 :class="$style.modalTitle">{{ $t('player__sound_effect') }}</h2>
      <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="visible = false">
        <X :size="16" :stroke-width="2.1" aria-hidden="true" />
      </button>
    </header>
    <div :class="$style.content">
      <div :class="['scroll', $style.row]">
        <AudioConvolution />
        <PitchShifter />
        <AudioPanner />
      </div>
      <div :class="['scroll', $style.row]">
        <BiquadFilter />
      </div>
    </div>
    <p v-if="showTip" :class="$style.tip">{{ $t('player__sound_effect_features_tip') }}</p>
  </material-modal>
</template>

<script setup>
import { ref, watch } from '@common/utils/vueTools'
import { X } from '@lucide/vue'
// import useNextTogglePlay from '@renderer/utils/compositions/useNextTogglePlay'
// import useToggleDesktopLyric from '@renderer/utils/compositions/useToggleDesktopLyric'
// import { musicInfo, playMusicInfo } from '@renderer/store/player/state'
// import { saveVolumeIsMute } from '@renderer/store/setting'
// import { volume, isMute } from '@renderer/store/player/volume'
// import fs from 'node:fs'
import BiquadFilter from './BiquadFilter.vue'
import AudioPanner from './AudioPanner.vue'
import AudioConvolution from './AudioConvolution.vue'
import PitchShifter from './PitchShifter.vue'
import { appSetting } from '@renderer/store/setting'

defineProps({
  teleport: {
    type: String,
    default: '#root',
  },
  hideButton: {
    type: Boolean,
    default: false,
  },
})

const visible = ref(false)

defineExpose({
  open() {
    visible.value = true
  },
})

const showTip = ref(false)

watch(visible, (visible) => {
  if (visible) showTip.value = appSetting['player.mediaDeviceId'] != 'default'
})


</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';
.btn {
  position: relative;
  // color: var(--color-button-font);
  justify-content: center;
  align-items: center;
  transition: color @transition-normal;
  cursor: pointer;
  background-color: transparent;
  border: none;
  width: 24px;
  display: flex;
  flex-flow: column nowrap;
  padding: 0;

  svg {
    width: 18px;
    height: 18px;
    transition: opacity @transition-fast;
    opacity: .6;
    filter: drop-shadow(0 0 1px rgba(0, 0, 0, 0.2));
  }
  &:hover {
    svg {
      opacity: .9;
    }
  }
  &:active {
    svg {
      opacity: 1;
    }
  }
}

.main {
  min-width: 300px;
  // max-height: 100%;
  // overflow: hidden;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  min-height: 0;
}
// .title {
//   flex: none;
//   font-size: 16px;
//   color: var(--color-font);
//   line-height: 1.3;
//   text-align: center;
//   padding: 10px;
// }
.modalHeader {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px 12px;
  border-bottom: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.modalTitle {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  color: var(--color-font);
  line-height: 1.25;
}

.closeBtn {
  width: 30px;
  height: 30px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);
  }
}

.content {
  display: flex;
  flex-flow: row nowrap;
  padding: 0 8px;
  margin: 16px 0;
  gap: 14px;
  position: relative;
  min-height: 0;

  &:before {
    .mixin-after();
    position: absolute;
    left: 50%;
    height: 100%;
    border-left: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
  }

  :global {
    .player__sound_effect_title {
      font-size: 13.5px;
      font-weight: 600;
      padding-bottom: 8px;
    }
  }
}

.row {
  width: 50%;
  display: flex;
  gap: 15px;
  flex-flow: column nowrap;
  padding: 0 10px;
}

.tip {
  padding: 0 15px 15px;
  margin-top: 5px;
  font-size: 12px;
  line-height: 1.25;
  color: var(--color-font);
}

</style>
