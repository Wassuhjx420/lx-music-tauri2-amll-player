<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__play_startup_auto_play')">
        <base-switch
          id="setting_player_startup_auto_play"
          :model-value="appSetting['player.startupAutoPlay']"
          @update:model-value="updateSetting({ 'player.startupAutoPlay': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_power_save_blocker')">
        <base-switch
          id="setting_player_power_save_blocker"
          :model-value="appSetting['player.powerSaveBlocker']"
          @update:model-value="handleUpdatePowerSaveBlocker"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_save_play_time')">
        <base-switch
          id="setting_player_save_play_time"
          :model-value="appSetting['player.isSavePlayTime']"
          @update:model-value="updateSetting({ 'player.isSavePlayTime': $event })"
        />
      </SettingRow>
      <SettingRow
        :label="$t('setting__play_auto_clean_played_list')"
        :tip="$t('setting__play_auto_clean_played_list_tip')"
      >
        <base-switch
          id="setting_player_auto_clean_played_list"
          :model-value="appSetting['player.isAutoCleanPlayedList']"
          @update:model-value="updateSetting({ 'player.isAutoCleanPlayedList': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_auto_skip_on_error')">
        <base-switch
          id="setting_player_auto_skip_on_error"
          :model-value="appSetting['player.autoSkipOnError']"
          @update:model-value="updateSetting({ 'player.autoSkipOnError': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_mediaDevice_remove_stop_play')">
        <base-switch
          id="setting_player_isMediaDeviceRemovedStopPlay"
          :model-value="appSetting['player.isMediaDeviceRemovedStopPlay']"
          @update:model-value="updateSetting({ 'player.isMediaDeviceRemovedStopPlay': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection :title="$t('setting__lyric')">
      <SettingRow :label="$t('setting__play_lyric_transition')">
        <base-switch
          id="setting_player_lyric_transition"
          :model-value="appSetting['player.isShowLyricTranslation']"
          @update:model-value="updateSetting({ 'player.isShowLyricTranslation': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_lyric_roma')">
        <base-switch
          id="setting_player_lyric_roma"
          :model-value="appSetting['player.isShowLyricRoma']"
          @update:model-value="updateSetting({ 'player.isShowLyricRoma': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_swap_lyric_trans_roma')">
        <base-switch
          id="setting_player_awap_lyric_trans_roma"
          :model-value="appSetting['player.isSwapLyricTranslationAndRoma']"
          @update:model-value="updateSetting({ 'player.isSwapLyricTranslationAndRoma': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_lyric_s2t')">
        <base-switch
          id="setting_player_lyric_s2t"
          :model-value="appSetting['player.isS2t']"
          @update:model-value="updateSetting({ 'player.isS2t': $event })"
        />
      </SettingRow>
      <SettingRow
        :label="$t('setting__play_lyric_lxlrc')"
        :tip="$t('setting__play_lyric_lxlrc_tip')"
      >
        <base-switch
          id="setting_player_lyric_play_lxlrc"
          :model-value="appSetting['player.isPlayLxlrc']"
          @update:model-value="updateSetting({ 'player.isPlayLxlrc': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__play_task_bar')">
        <base-switch
          id="setting_player_showTaskProgess"
          :model-value="appSetting['player.isShowTaskProgess']"
          @update:model-value="updateSetting({ 'player.isShowTaskProgess': $event })"
        />
      </SettingRow>
      <SettingRow
        v-if="isMac"
        :label="$t('setting__play_statusbar_lyric')"
        :tip="$t('setting__play_statusbar_lyric_tip')"
      >
        <base-switch
          id="setting_player_showStatusBarLyric"
          :model-value="appSetting['player.isShowStatusBarLyric']"
          @update:model-value="updateSetting({ 'player.isShowStatusBarLyric': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection :title="$t('setting__play_mediaDevice')">
      <SettingRow :label="$t('setting__play_max_output_channel_count')">
        <base-switch
          id="setting_player_isMaxOutputChannelCount"
          :model-value="isMaxOutputChannelCount"
          @update:model-value="handleUpdateMaxOutputChannelCount"
        />
      </SettingRow>
      <SettingRow id="basic_play_quality" :label="$t('setting__play_playQuality')">
        <base-segmented
          :model-value="appSetting['player.playQuality']"
          :list="playQualityList"
          @update:model-value="updateSetting({ 'player.playQuality': $event })"
        />
      </SettingRow>
      <SettingRow id="play_mediaDevice" :label="$t('setting__play_mediaDevice')" :aria-label="$t('setting__play_mediaDevice_title')">
        <base-selection
          v-model="mediaDeviceId"
          :list="mediaDevices"
          item-key="deviceId"
          item-name="label"
          @change="handleMediaDeviceIdChnage"
        />
      </SettingRow>
      <SettingRow
        v-if="hasTauri && !isMac"
        id="play_wasapi_exclusive"
        label="WASAPI 独占模式（高保真直通）"
        description="绕过系统混音器直接输出至音频设备；若当前设备不支持或被占用，将自动无缝回退共享模式"
      >
        <base-switch
          id="setting_player_wasapiExclusive"
          :model-value="Boolean(appSetting['player.wasapiExclusive'])"
          @update:model-value="handleUpdateWasapiExclusive"
        />
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { ref, onBeforeUnmount, watch } from '@common/utils/vueTools'
import { hasInitedAdvancedAudioFeatures, listAudioDevices, onAudioDeviceChanged, setMediaDeviceId, setWasapiExclusive } from '@renderer/plugins/player'
import { showToast } from '@renderer/utils/toast'
import { dialog } from '@renderer/plugins/Dialog'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, saveMediaDeviceId, updateSetting } from '@renderer/store/setting'
import { setPowerSaveBlocker } from '@renderer/core/player/utils'
import { isPlay } from '@renderer/store/player/state'
import { TRY_QUALITYS_LIST } from '@renderer/core/music/utils'
import { isMac } from '@common/utils'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'


export default {
  name: 'SettingPlay',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()
    const playQualityList = [...TRY_QUALITYS_LIST, '128k'].reverse()

    const hasTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    const mediaDevices = ref([])
    const getMediaDevice = async() => {
      if (hasTauri) {
        mediaDevices.value = await listAudioDevices()
        return
      }
      const devices = await navigator.mediaDevices.enumerateDevices()
      let audioDevices = devices.filter(device => device.kind === 'audiooutput')
      mediaDevices.value = audioDevices
      // console.log(this.mediaDevices)
    }
    void getMediaDevice()

    let offDeviceChange = null
    if (hasTauri) {
      offDeviceChange = onAudioDeviceChanged(() => { void getMediaDevice() })
    } else {
      navigator.mediaDevices.addEventListener('devicechange', getMediaDevice)
    }
    onBeforeUnmount(() => {
      if (offDeviceChange) offDeviceChange()
      else navigator.mediaDevices.removeEventListener('devicechange', getMediaDevice)
    })

    const mediaDeviceId = ref(appSetting['player.mediaDeviceId'])
    const handleMediaDeviceIdChnage = async() => {
      if (hasTauri) {
        saveMediaDeviceId(mediaDeviceId.value)
        return
      }
      if (hasInitedAdvancedAudioFeatures()) {
        await dialog({
          message: t('setting__play_media_device_error_tip'),
          confirmButtonText: t('alert_button_text'),
        })
        mediaDeviceId.value = appSetting['player.mediaDeviceId']
      } else if (appSetting['player.audioVisualization']) {
        const confirm = await dialog.confirm({
          message: t('setting__play_media_device_tip'),
          cancelButtonText: t('cancel_button_text'),
          confirmButtonText: t('confirm_button_text'),
        })
        if (confirm) {
          updateSetting({
            'player.audioVisualization': false,
            'player.mediaDeviceId': mediaDeviceId.value,
          })
        } else {
          mediaDeviceId.value = appSetting['player.mediaDeviceId']
        }
      } else {
        appSetting['player.mediaDeviceId'] = mediaDeviceId.value
      }
    }
    watch(() => appSetting['player.mediaDeviceId'], val => {
      mediaDeviceId.value = val
    })

    const handleUpdatePowerSaveBlocker = (enabled) => {
      if (enabled) {
        if (isPlay.value) setPowerSaveBlocker(true, true)
      } else {
        setPowerSaveBlocker(false, true)
      }
      updateSetting({ 'player.powerSaveBlocker': enabled })
    }

    const isMaxOutputChannelCount = ref(appSetting['player.isMaxOutputChannelCount'])
    const handleUpdateMaxOutputChannelCount = async(enabled) => {
      isMaxOutputChannelCount.value = enabled
      if (!hasTauri && appSetting['player.mediaDeviceId'] != 'default') {
        const confirm = await dialog.confirm({
          message: t('setting__play_advanced_audio_features_tip'),
          cancelButtonText: t('cancel_button_text'),
          confirmButtonText: t('confirm_button_text'),
        })
        if (!confirm) {
          isMaxOutputChannelCount.value = false
          return
        }
        await setMediaDeviceId('default').catch(_ => _)
        saveMediaDeviceId('default')
      }
      updateSetting({ 'player.isMaxOutputChannelCount': enabled })
    }

    const handleUpdateWasapiExclusive = async(val) => {
      const enabled = Boolean(val)
      updateSetting({ 'player.wasapiExclusive': enabled })
      try {
        const res = await setWasapiExclusive(enabled)
        if (enabled) {
          if (res?.fallbackReason) {
            showToast('独占模式启用失败，已自动回退共享模式', 3000)
          } else if (res?.exclusiveActive) {
            showToast(`已启用 WASAPI 独占模式 (${res.sampleRate} Hz)`, 2200)
          } else if (res) {
            showToast('已开启 WASAPI 独占模式，将在播放时生效', 2200)
          }
        } else {
          showToast('已切换回 WASAPI 共享模式', 1800)
        }
      } catch (err) {
        console.error('[SettingPlay] audio_set_exclusive_mode failed:', err)
        showToast('切换音频输出模式失败', 2500)
      }
    }


    return {
      appSetting,
      updateSetting,
      hasTauri,
      mediaDevices,
      mediaDeviceId,
      handleMediaDeviceIdChnage,
      handleUpdatePowerSaveBlocker,
      isMaxOutputChannelCount,
      handleUpdateMaxOutputChannelCount,
      handleUpdateWasapiExclusive,
      playQualityList,
      isMac,
    }
  },
}
</script>
