<template>
  <div>
    <SettingSection>
      <SettingRow
        :label="$t('setting__other_transparent_window')"
        :tip="$t('setting__other_transparent_window_tip')"
      >
        <base-switch
          id="setting_transparent_window"
          :model-value="appSetting['common.transparentWindow']"
          @update:model-value="updateSetting({ 'common.transparentWindow': $event })"
        />
      </SettingRow>
      <SettingRow id="other_tray_theme" :label="$t('setting__other_tray_theme')">
        <base-segmented
          :model-value="appSetting['tray.themeId']"
          :list="trayThemeList"
          @update:model-value="updateSetting({ 'tray.themeId': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection
      id="other_resource_cache"
      :title="$t('setting__other_resource_cache')"
      :tip="$t('setting__other_resource_cache_tip')"
    >
      <SettingRow :label="$t('setting__other_resource_cache_label')">
        <span class="auto-hidden" :class="$style.countText">{{ cacheSize }}</span>
        <base-btn min :disabled="isDisabledResourceCacheClear" @click="clearResourceCache">
          {{ $t('setting__other_resource_cache_clear_btn') }}
        </base-btn>
      </SettingRow>
    </SettingSection>

    <SettingSection id="other_other_source" :title="$t('setting__other_other_cache')">
      <SettingRow :label="$t('setting__other_other_source_label')">
        <span class="auto-hidden" :class="$style.countText">{{ otherSourceCount }}</span>
        <base-btn min :disabled="isDisabledOtherSourceCacheClear" @click="handleClearOtherSourceCache">
          {{ $t('setting__other_other_source_clear_btn') }}
        </base-btn>
      </SettingRow>
      <SettingRow :label="$t('setting__other_music_url_label')">
        <span class="auto-hidden" :class="$style.countText">{{ musicUrlCount }}</span>
        <base-btn min :disabled="isDisabledMusicUrlCacheClear" @click="handleClearMusicUrlCache">
          {{ $t('setting__other_music_url_clear_btn') }}
        </base-btn>
      </SettingRow>
      <SettingRow :label="$t('setting__other_lyric_raw_label')">
        <span class="auto-hidden" :class="$style.countText">{{ lyricRawCount }}</span>
        <base-btn min :disabled="isDisabledLyricRawCacheClear" @click="handleClearLyricRawCache">
          {{ $t('setting__other_lyric_raw_clear_btn') }}
        </base-btn>
      </SettingRow>
      <SettingRow :label="$t('setting__other_lyric_edited_label')">
        <span class="auto-hidden" :class="$style.countText">{{ lyricEditedCount }}</span>
        <base-btn min :disabled="isDisabledLyricEditedCacheClear" @click="handleClearLyricEditedCache">
          {{ $t('setting__other_lyric_edited_clear_btn') }}
        </base-btn>
      </SettingRow>
    </SettingSection>

    <SettingSection :title="$t('setting__other_dislike_list')">
      <SettingRow :label="$t('setting__other_dislike_list_label')">
        <span class="auto-hidden" :class="$style.countText">{{ dislikeRuleCount }}</span>
        <base-btn min @click="isShowDislikeList = true">
          {{ $t('setting__other_dislike_list_show_btn') }}
        </base-btn>
      </SettingRow>
      <SettingRow :label="$t('setting__other_listdata')">
        <base-btn min variant="danger" @click="handleClearListData">
          {{ $t('setting__other_listdata_clear_btn') }}
        </base-btn>
      </SettingRow>
    </SettingSection>

    <DislikeListModal v-model="isShowDislikeList" />
  </div>
</template>

<script>
import { ref, computed } from '@common/utils/vueTools'
import {
  clearCache, getCacheSize,
  getOtherSourceCount, clearOtherSource,
  getMusicUrlCount, clearMusicUrl,
  getLyricRawCount, clearLyricRaw,
  getLyricEditedCount, clearLyricEdited,
} from '@renderer/utils/ipc'
import { sizeFormate } from '@common/utils/common'
import { dialog } from '@renderer/plugins/Dialog'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { overwriteListFull } from '@renderer/store/list/listManage'
import { dislikeRuleCount } from '@renderer/store/dislikeList'
import DislikeListModal from './DislikeListModal.vue'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'
import { TRAY_AUTO_ID } from '@common/constants'

export default {
  name: 'SettingOther',
  components: {
    DislikeListModal,
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()

    const trayThemeList = computed(() => {
      return [
        { id: 0, name: 'native', label: t('setting__other_tray_theme_native') },
        { id: 2, name: 'black', label: t('setting__other_tray_theme_black') },
        { id: 1, name: 'origin', label: t('setting__other_tray_theme_origin') },
        { id: TRAY_AUTO_ID, name: 'auto', label: t('setting__other_tray_theme_auto') },
      ]
    })

    const cacheSize = ref('0 B')
    const isDisabledResourceCacheClear = ref(false)
    // const isDisabledListCacheClear = ref(false)
    const refreshCacheSize = () => {
      void getCacheSize().then(size => {
        cacheSize.value = sizeFormate(size)
      })
    }
    const clearResourceCache = async() => {
      if (!await dialog.confirm({
        message: t('setting__other_resource_cache_tip_confirm'),
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('setting__other_resource_cache_confirm'),
      })) return
      isDisabledResourceCacheClear.value = true
      void clearCache().then(() => {
        refreshCacheSize()
        isDisabledResourceCacheClear.value = false
      })
    }
    refreshCacheSize()


    const otherSourceCount = ref(0)
    const isDisabledOtherSourceCacheClear = ref(false)
    const refreshOtherSourceCount = () => {
      void getOtherSourceCount().then(count => {
        otherSourceCount.value = count
      })
    }
    const handleClearOtherSourceCache = async() => {
      isDisabledOtherSourceCacheClear.value = true
      void clearOtherSource().then(() => {
        refreshOtherSourceCount()
        isDisabledOtherSourceCacheClear.value = false
      })
    }
    refreshOtherSourceCount()


    const musicUrlCount = ref(0)
    const isDisabledMusicUrlCacheClear = ref(false)
    const refreshMusicUrlCount = () => {
      void getMusicUrlCount().then(count => {
        musicUrlCount.value = count
      })
    }
    const handleClearMusicUrlCache = async() => {
      isDisabledMusicUrlCacheClear.value = true
      void clearMusicUrl().then(() => {
        refreshMusicUrlCount()
        isDisabledMusicUrlCacheClear.value = false
      })
    }
    refreshMusicUrlCount()

    const isShowDislikeList = ref(false)

    const lyricRawCount = ref(0)
    const isDisabledLyricRawCacheClear = ref(false)
    const refreshLyricRawCount = () => {
      void getLyricRawCount().then(count => {
        lyricRawCount.value = count
      })
    }
    const handleClearLyricRawCache = async() => {
      isDisabledLyricRawCacheClear.value = true
      void clearLyricRaw().then(() => {
        refreshLyricRawCount()
        isDisabledLyricRawCacheClear.value = false
      })
    }
    refreshLyricRawCount()


    const lyricEditedCount = ref(0)
    const isDisabledLyricEditedCacheClear = ref(false)
    const refreshLyricEditedCount = () => {
      void getLyricEditedCount().then(count => {
        lyricEditedCount.value = count
      })
    }
    const handleClearLyricEditedCache = async() => {
      if (!await dialog.confirm({
        message: t('setting__other_lyric_edited_clear_tip_confirm'),
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('setting__other_resource_cache_confirm'),
      })) return
      isDisabledLyricEditedCacheClear.value = true
      void clearLyricEdited().then(() => {
        refreshLyricEditedCount()
        isDisabledLyricEditedCacheClear.value = false
      })
    }
    refreshLyricEditedCount()

    const handleClearListData = async() => {
      if (!await dialog.confirm({
        message: t('setting__other_listdata_clear_tip_confirm'),
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('setting__other_resource_cache_confirm'),
      })) return
      void overwriteListFull({
        defaultList: [],
        loveList: [],
        userList: [],
        tempList: [],
      })
    }

    return {
      appSetting,
      updateSetting,
      trayThemeList,
      cacheSize,
      isDisabledResourceCacheClear,
      clearResourceCache,

      otherSourceCount,
      isDisabledOtherSourceCacheClear,
      handleClearOtherSourceCache,

      musicUrlCount,
      isDisabledMusicUrlCacheClear,
      handleClearMusicUrlCache,

      dislikeRuleCount,
      isShowDislikeList,

      lyricRawCount,
      isDisabledLyricRawCacheClear,
      handleClearLyricRawCache,

      lyricEditedCount,
      isDisabledLyricEditedCacheClear,
      handleClearLyricEditedCache,

      handleClearListData,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.countText {
  font-size: 13px;
  color: var(--color-font-label);
  .mixin-tabular-nums();
  margin-right: 4px;
}
</style>
