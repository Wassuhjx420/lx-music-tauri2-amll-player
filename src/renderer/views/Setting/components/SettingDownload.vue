<template>
  <div>
    <SettingSection>
      <SettingRow :label="$t('setting__download_enable')">
        <base-switch
          id="setting_download_enable"
          :model-value="appSetting['download.enable']"
          @update:model-value="updateSetting({ 'download.enable': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_skip_exist_file')">
        <base-switch
          id="setting_download_skip_exist_file"
          :model-value="appSetting['download.skipExistFile']"
          @update:model-value="updateSetting({ 'download.skipExistFile': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting_download_save_group_list_name')">
        <base-switch
          id="setting_download_save_group_list_name"
          :model-value="appSetting['download.isSavePathGroupByListName']"
          @update:model-value="updateSetting({ 'download.isSavePathGroupByListName': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_use_other_source')" :tip="$t('setting__download_use_other_source_tip')">
        <base-switch
          id="setting_download_isUseOtherSource"
          :model-value="appSetting['download.isUseOtherSource']"
          @update:model-value="updateSetting({ 'download.isUseOtherSource': $event })"
        />
      </SettingRow>
      <SettingRow id="download_max_num" :label="$t('setting__download_max_num')" :tip="$t('setting__download_max_num_tooltip')">
        <base-selection
          :class="$style.selectWidth"
          :model-value="appSetting['download.maxDownloadNum']"
          :list="maxNums"
          item-key="id"
          item-name="id"
          @change="handleUpdateMaxNum"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection id="download_path" :title="$t('setting__download_path')" :aria-label="$t('setting__download_path_title')">
      <SettingRow :label="$t('setting__download_path_label')">
        <template #description>
          <span
            class="auto-hidden hover"
            :class="$style.savePath"
            :aria-label="$t('setting__download_path_open_label')"
            @click="openDirInExplorer(appSetting['download.savePath'])"
          >{{ appSetting['download.savePath'] }}</span>
        </template>
        <base-btn min @click="handleChangeSavePath">{{ $t('setting__download_path_change_btn') }}</base-btn>
      </SettingRow>
      <SettingRow id="download_name" :label="$t('setting__download_name')" :aria-label="$t('setting__download_name_title')">
        <base-segmented
          :model-value="appSetting['download.fileName']"
          :list="musicNames"
          item-key="value"
          item-label="name"
          @update:model-value="updateSetting({ 'download.fileName': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection id="download_data_embed" :title="$t('setting__download_data_embed')">
      <SettingRow :label="$t('setting__download_embed_pic')">
        <base-switch
          id="setting_download_isEmbedPic"
          :model-value="appSetting['download.isEmbedPic']"
          @update:model-value="updateSetting({ 'download.isEmbedPic': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_embed_lyric')">
        <base-switch
          id="setting_download_isEmbedLyric"
          :model-value="appSetting['download.isEmbedLyric']"
          @update:model-value="updateSetting({ 'download.isEmbedLyric': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_embed_tlyric')" :disabled="!appSetting['download.isEmbedLyric']">
        <base-switch
          id="setting_download_isEmbedLyricT"
          :disabled="!appSetting['download.isEmbedLyric']"
          :model-value="appSetting['download.isEmbedLyricT']"
          @update:model-value="updateSetting({ 'download.isEmbedLyricT': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_embed_rlyric')" :disabled="!appSetting['download.isEmbedLyric']">
        <base-switch
          id="setting_download_isEmbedLyricR"
          :disabled="!appSetting['download.isEmbedLyric']"
          :model-value="appSetting['download.isEmbedLyricR']"
          @update:model-value="updateSetting({ 'download.isEmbedLyricR': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_embed_lxlyric')" :disabled="!appSetting['download.isEmbedLyric']">
        <base-switch
          id="setting_download_isEmbedLyricLx"
          :disabled="!appSetting['download.isEmbedLyric']"
          :model-value="appSetting['download.isEmbedLyricLx']"
          @update:model-value="updateSetting({ 'download.isEmbedLyricLx': $event })"
        />
      </SettingRow>
    </SettingSection>

    <SettingSection id="download_lyric" :title="$t('setting__download_lyric')" :aria-label="$t('setting__download_lyric_title')">
      <SettingRow :label="$t('setting__is_enable')">
        <base-switch
          id="setting_download_isDownloadLrc"
          :model-value="appSetting['download.isDownloadLrc']"
          @update:model-value="updateSetting({ 'download.isDownloadLrc': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_tlyric')" :disabled="!appSetting['download.isDownloadLrc']">
        <base-switch
          id="setting_download_isDownloadTLrc"
          :disabled="!appSetting['download.isDownloadLrc']"
          :model-value="appSetting['download.isDownloadTLrc']"
          @update:model-value="updateSetting({ 'download.isDownloadTLrc': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_rlyric')" :disabled="!appSetting['download.isDownloadLrc']">
        <base-switch
          id="setting_download_isDownloadRLrc"
          :disabled="!appSetting['download.isDownloadLrc']"
          :model-value="appSetting['download.isDownloadRLrc']"
          @update:model-value="updateSetting({ 'download.isDownloadRLrc': $event })"
        />
      </SettingRow>
      <SettingRow :label="$t('setting__download_lxlyric')" :disabled="!appSetting['download.isDownloadLrc']">
        <base-switch
          id="setting_download_isDownloadLxLrc"
          :disabled="!appSetting['download.isDownloadLrc']"
          :model-value="appSetting['download.isDownloadLxLrc']"
          @update:model-value="updateSetting({ 'download.isDownloadLxLrc': $event })"
        />
      </SettingRow>
      <SettingRow id="download_lyric_format" :label="$t('setting__download_lyric_format')" :tip="$t('setting__download_lyric_format_tip')">
        <base-segmented
          :model-value="appSetting['download.lrcFormat']"
          :list="lrcFormatList"
          item-key="id"
          item-label="name"
          @update:model-value="updateSetting({ 'download.lrcFormat': $event })"
        />
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
// import { getSystemFonts } from '@renderer/utils/tools'
import { showSelectDialog, openDirInExplorer } from '@renderer/utils/ipc'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { dialog } from '@renderer/plugins/Dialog'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

export default {
  name: 'SettingDownload',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()

    const handleChangeSavePath = () => {
      void showSelectDialog({
        title: t('setting__download_select_save_path'),
        defaultPath: appSetting['download.savePath'],
        properties: ['openDirectory'],
      }).then(result => {
        if (result.canceled) return
        updateSetting({ 'download.savePath': result.filePaths[0] })
      })
    }

    const maxNums = new Array(6).fill(null).map((_, i) => ({ id: i + 1 }))
    const handleUpdateMaxNum = async({ id }) => {
      if (id > 3) {
        if (!await dialog.confirm(window.i18n.t('setting__download_max_num_tip'))) return
      }
      updateSetting({ 'download.maxDownloadNum': id })
    }

    const musicNames = computed(() => {
      return [
        { value: '歌名 - 歌手', name: t('setting__download_name1') },
        { value: '歌手 - 歌名', name: t('setting__download_name2') },
        { value: '歌名', name: t('setting__download_name3') },
      ]
    })

    const lrcFormatList = computed(() => {
      return [
        { id: 'utf8', name: t('setting__download_lyric_format_utf8') },
        { id: 'gbk', name: t('setting__download_lyric_format_gbk') },
      ]
    })

    return {
      appSetting,
      updateSetting,
      openDirInExplorer,
      handleChangeSavePath,
      musicNames,
      lrcFormatList,
      maxNums,
      handleUpdateMaxNum,
    }
  },
}
</script>

<style lang="less" module>
// .savePath {
//   font-size: 12px;
// }
.selectWidth {
  width: 72px;
}

.savePath {
  cursor: pointer;
}
</style>
