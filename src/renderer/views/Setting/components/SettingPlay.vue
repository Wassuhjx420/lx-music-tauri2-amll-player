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
      <SettingRow :label="$t('setting__play_save_play_time')">
        <base-switch
          id="setting_player_save_play_time"
          :model-value="appSetting['player.isSavePlayTime']"
          @update:model-value="updateSetting({ 'player.isSavePlayTime': $event })"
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
      <SettingRow
        id="play_gapless"
        label="无缝播放（Gapless Playback）"
        description="自动预解码下一首曲目并在音轨边界零间隙无缝衔接"
      >
        <base-switch
          id="setting_player_gaplessPlayback"
          :model-value="appSetting['player.gaplessPlayback']"
          @update:model-value="updateSetting({ 'player.gaplessPlayback': $event })"
        />
      </SettingRow>
      <SettingRow
        v-if="hasTauri"
        id="play_automix"
        label="AutoMix 智能混音"
        description="自动分析节拍、能量与乐句，像 DJ 一样实现保调对拍与平滑滤波过渡"
      >
        <base-switch
          id="setting_player_autoMixEnabled"
          :model-value="Boolean(appSetting['player.autoMixEnabled'])"
          @update:model-value="updateSetting({ 'player.autoMixEnabled': $event })"
        />
      </SettingRow>
      <SettingRow
        v-if="hasTauri && appSetting['player.autoMixEnabled']"
        label="AutoMix 混音风格"
        :description="autoMixStyleDescription"
      >
        <base-segmented
          :model-value="appSetting['player.autoMixStyle']"
          :list="autoMixStyleOptions"
          @update:model-value="updateSetting({ 'player.autoMixStyle': $event })"
        />
      </SettingRow>
      <SettingRow
        v-if="hasTauri && appSetting['player.autoMixEnabled']"
        label="同专辑连续曲目保持原版无缝"
        description="播放同一张专辑的相邻曲目时自动退回无缝播放，保护专辑原版衔接"
      >
        <base-switch
          id="setting_player_autoMixSkipSameAlbum"
          :model-value="appSetting['player.autoMixSkipSameAlbum'] !== false"
          @update:model-value="updateSetting({ 'player.autoMixSkipSameAlbum': $event })"
        />
      </SettingRow>
      <SettingRow
        id="play_replay_gain"
        label="ReplayGain 响度均衡"
        description="读取音频 ReplayGain / R128 标签自动平衡曲目响度，内置 0.98 软限幅防削波"
      >
        <base-segmented
          :model-value="appSetting['player.replayGainMode']"
          :list="replayGainModeOptions"
          @update:model-value="updateSetting({ 'player.replayGainMode': $event })"
        />
      </SettingRow>
      <SettingRow v-if="appSetting['player.replayGainMode'] !== 'off'" label="ReplayGain 预增益">
        <base-segmented
          :model-value="appSetting['player.replayGainPreAmp']"
          :list="replayGainPreAmpOptions"
          @update:model-value="updateSetting({ 'player.replayGainPreAmp': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection
      v-if="hasTauri"
      id="play_local_watch_dirs"
      title="本地音乐监控目录"
      description="自动同步目录中的新增、修改与删除，包含子目录"
    >
      <SettingRow label="目标歌单">
        <base-selection
          v-model="watchTargetListId"
          :class="$style.watchListSelect"
          :list="watchTargetOptions"
          item-key="id"
          item-name="name"
          :disabled="watchBusy"
        />
        <base-btn min variant="primary" :disabled="watchBusy" @click="handleAddWatchDir">
          {{ watchAction === 'add' ? '正在添加…' : '添加监控目录' }}
        </base-btn>
      </SettingRow>
      <SettingRow v-if="watchLoadError" label="无法加载监控目录" description="请稍后重试，或检查本地目录监控服务是否可用">
        <base-btn min :disabled="watchBusy" @click="refreshWatchedDirs">重试</base-btn>
      </SettingRow>
      <SettingRow
        v-else-if="!watchedDirs.length"
        :label="watchLoading ? '正在加载监控目录…' : '尚未添加监控目录'"
        description="选择目标歌单后，添加需要自动同步的音乐文件夹"
      />
      <SettingRow
        v-for="dir in watchedDirs"
        :key="dir.dirPath"
        :description="`${dir.trackCount} 首 · ${getWatchListName(dir.listId)}`"
      >
        <template #label>
          <span :class="$style.watchPath" :title="dir.dirPath">{{ dir.dirPath }}</span>
        </template>
        <base-btn min :disabled="watchBusy" @click="handleRescanWatchDir(dir)">
          {{ watchAction === 'rescan' && watchActionPath === dir.dirPath ? '扫描中…' : '立即增量扫描' }}
        </base-btn>
        <base-btn min variant="ghost" :disabled="watchBusy" @click="handleRemoveWatchDir(dir)">
          {{ watchAction === 'remove' && watchActionPath === dir.dirPath ? '移除中…' : '移除' }}
        </base-btn>
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { computed, ref, onBeforeUnmount, watch } from '@common/utils/vueTools'
import { LIST_IDS } from '@common/constants'
import { listen } from '@tauri-apps/api/event'
import { addLocalWatchDir, listLocalWatchDirs, removeLocalWatchDir, rescanLocalWatchDir } from '@renderer/core/useApp/useLocalWatcher'
import { userLists } from '@renderer/store/list/state'
import { showSelectDialog } from '@renderer/utils/ipc'
import { hasInitedAdvancedAudioFeatures, listAudioDevices, onAudioDeviceChanged, setMediaDeviceId, setWasapiExclusive } from '@renderer/plugins/player'
import { showToast } from '@renderer/utils/toast'
import { dialog } from '@renderer/plugins/Dialog'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, saveMediaDeviceId, updateSetting } from '@renderer/store/setting'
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
    const autoMixStyleOptions = [
      { id: 'auto', label: '智能自适应' },
      { id: 'dj', label: 'DJ 对拍' },
      { id: 'smooth', label: '柔和过渡' },
    ]
    const autoMixStyleDescriptions = {
      auto: '贴近 Apple Music：人声结束后提前切入，自动跳过下一首静音或低能长前奏并优先对拍',
      dj: '激进连播：放宽对拍范围至 ±8.5%，更早切出、更长乐句混音并直奔下首主节奏',
      smooth: '保守衔接：绝不变速拉伸，保留完整尾声与前奏，仅做柔和混响或能量过渡',
    }
    const autoMixStyleDescription = computed(() => {
      return autoMixStyleDescriptions[appSetting['player.autoMixStyle']] || autoMixStyleDescriptions.auto
    })
    const replayGainModeOptions = [
      { id: 'off', label: '关闭' },
      { id: 'track', label: '单曲' },
      { id: 'album', label: '专辑' },
    ]
    const replayGainPreAmpOptions = [-6, -3, 0, 3, 6].map(value => ({
      id: value,
      label: `${value > 0 ? '+' : ''}${value} dB`,
    }))

    const hasTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
    const watchedDirs = ref([])
    const watchTargetListId = ref(LIST_IDS.DEFAULT)
    const watchTargetOptions = computed(() => [
      { id: LIST_IDS.DEFAULT, name: '默认列表' },
      ...userLists.map(list => ({ id: list.id, name: list.name })),
    ])
    watch(watchTargetOptions, lists => {
      if (!lists.some(list => list.id === watchTargetListId.value)) watchTargetListId.value = LIST_IDS.DEFAULT
    })
    const getWatchListName = listId => {
      if (listId === LIST_IDS.LOVE) return t('list__name_love')
      return watchTargetOptions.value.find(list => list.id === listId)?.name ?? '歌单已删除'
    }

    const watchLoading = ref(false)
    const watchLoadError = ref(false)
    const watchAction = ref('')
    const watchActionPath = ref('')
    const watchBusy = computed(() => watchLoading.value || Boolean(watchAction.value))
    let watchDisposed = false
    let offWatchChanges = null
    const refreshWatchedDirs = async() => {
      if (!hasTauri || watchDisposed) return
      watchLoading.value = true
      watchLoadError.value = false
      try {
        const dirs = await listLocalWatchDirs()
        if (!watchDisposed) watchedDirs.value = dirs
      } catch (error) {
        console.error('[SettingPlay] Failed to load watched directories:', error)
        if (!watchDisposed) watchLoadError.value = true
      } finally {
        if (!watchDisposed) watchLoading.value = false
      }
    }
    const runWatchAction = async(action, dirPath, task) => {
      if (!hasTauri || watchDisposed || watchBusy.value) return
      watchAction.value = action
      watchActionPath.value = dirPath
      try {
        await task()
      } catch (error) {
        console.error('[SettingPlay] Local directory action failed:', error)
        showToast({ add: '添加监控目录失败', rescan: '增量扫描失败', remove: '移除监控目录失败' }[action], 3000)
      } finally {
        watchAction.value = ''
        watchActionPath.value = ''
      }
    }
    const handleAddWatchDir = async() => runWatchAction('add', '', async() => {
      const listId = watchTargetListId.value
      const { canceled, filePaths } = await showSelectDialog({ properties: ['openDirectory'] })
      if (canceled || !filePaths.length || watchDisposed) return
      if (!watchTargetOptions.value.some(list => list.id === listId)) {
        showToast('目标歌单已不存在，请重新选择', 2500)
        return
      }
      const diff = await addLocalWatchDir(filePaths[0], listId)
      if (!diff) return
      showToast(`已添加监控目录：新增 ${diff.added.length} 首，共 ${diff.totalIndexed} 首`, 3000)
      await refreshWatchedDirs()
    })
    const handleRescanWatchDir = async(dir) => runWatchAction('rescan', dir.dirPath, async() => {
      const diff = await rescanLocalWatchDir(dir.dirPath)
      if (!diff) return
      showToast(`增量扫描完成：新增 ${diff.added.length} 首，更新 ${diff.updated.length} 首，移除 ${diff.removedPaths.length} 首`, 3000)
      await refreshWatchedDirs()
    })
    const handleRemoveWatchDir = async(dir) => runWatchAction('remove', dir.dirPath, async() => {
      await removeLocalWatchDir(dir.dirPath)
      showToast('已移除监控目录')
      await refreshWatchedDirs()
    })

    if (hasTauri) {
      void listen('local_library_changed', ({ payload }) => {
        if (watchDisposed) return
        for (const dir of watchedDirs.value) {
          if (dir.dirPath !== payload.dirPath) continue
          dir.trackCount = payload.totalIndexed
          break
        }
      }).then(off => {
        if (watchDisposed) off()
        else offWatchChanges = off
      }).catch(error => {
        console.error('[SettingPlay] Failed to listen for directory changes:', error)
      })
      void refreshWatchedDirs()
    }
    onBeforeUnmount(() => {
      watchDisposed = true
      if (offWatchChanges) offWatchChanges()
    })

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
      isMaxOutputChannelCount,
      handleUpdateMaxOutputChannelCount,
      handleUpdateWasapiExclusive,
      playQualityList,
      autoMixStyleOptions,
      autoMixStyleDescription,
      replayGainModeOptions,
      replayGainPreAmpOptions,
      watchedDirs,
      watchTargetListId,
      watchTargetOptions,
      getWatchListName,
      watchLoading,
      watchLoadError,
      watchAction,
      watchActionPath,
      watchBusy,
      refreshWatchedDirs,
      handleAddWatchDir,
      handleRescanWatchDir,
      handleRemoveWatchDir,
      isMac,
    }
  },
}
</script>

<style lang="less" module>
.watchListSelect {
  --selection-width: 180px;
  max-width: 100%;
}

.watchPath {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
