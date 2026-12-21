<template>
  <div>
    <SettingSection id="backup_part">
      <SettingRow :label="$t('setting__backup_part')" stacked>
        <div :class="$style.btnGroup">
          <base-btn min @click="handleImportPlayList">{{ $t('setting__backup_part_import_list') }}</base-btn>
          <base-btn min @click="handleExportPlayList">{{ $t('setting__backup_part_export_list') }}</base-btn>
          <base-btn min @click="handleImportSetting">{{ $t('setting__backup_part_import_setting') }}</base-btn>
          <base-btn min @click="handleExportSetting">{{ $t('setting__backup_part_export_setting') }}</base-btn>
        </div>
      </SettingRow>
    </SettingSection>

    <SettingSection id="backup_all">
      <SettingRow :label="$t('setting__backup_all')" stacked>
        <div :class="$style.btnGroup">
          <base-btn min @click="handleImportAllData">{{ $t('setting__backup_all_import') }}</base-btn>
          <base-btn min @click="handleExportAllData">{{ $t('setting__backup_all_export') }}</base-btn>
        </div>
      </SettingRow>
    </SettingSection>

    <SettingSection id="backup_legacy_lx">
      <SettingRow
        label="从原版 LX Music 迁移数据"
        description="只读扫描原版 Electron 客户端的 lx.data.db，增量导入「我喜欢」与自定义歌单（按曲目 ID 自动去重，绝不修改原版文件）"
        stacked
      >
        <p :class="$style.legacyStatus">{{ legacyStatusText }}</p>
        <p v-if="legacyInfo && legacyInfo.found && legacyInfo.dbPath" :class="$style.legacyPath">{{ legacyInfo.dbPath }}</p>
        <div :class="$style.btnGroup">
          <base-btn min :disabled="legacyDetecting" @click="handleDetectLegacyDefault">检测默认路径</base-btn>
          <base-btn min :disabled="legacyDetecting" @click="handleChooseLegacyDb">选择 lx.data.db...</base-btn>
          <base-btn
            min
            :disabled="!legacyInfo || !legacyInfo.found || legacyImporting"
            @click="handleImportLegacyDb"
          >{{ legacyImporting ? '正在导入...' : '一键导入' }}</base-btn>
        </div>
      </SettingRow>
    </SettingSection>

    <SettingSection id="backup_other">
      <SettingRow :label="$t('setting__backup_other')" stacked>
        <div :class="$style.btnGroup">
          <base-btn min @click="handleExportPlayListToText">{{ $t('setting__backup_other_export_list_text') }}</base-btn>
          <base-btn min @click="handleExportPlayListToCsv">{{ $t('setting__backup_other_export_list_csv') }}</base-btn>
        </div>
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { ref, computed, onMounted, toRaw } from '@common/utils/vueTools'
import { invoke } from '@tauri-apps/api/core'
import { showToast } from '@renderer/utils/toast'
// import { mergeSetting } from '@common/utils'
// import { base as eventBaseName } from '@renderer/event/names'
// import { defaultList, loveList, userLists } from '@renderer/core/share/list'
import {
  toNewMusicInfo,
  // toOldMusicInfo,
  filterMusicList,
  fixNewMusicInfoQuality,
} from '@renderer/utils'
import {
  showSelectDialog,
  openSaveDir,
} from '@renderer/utils/ipc'
// import { currentStting } from '../setting'
import { dialog } from '@renderer/plugins/Dialog'
import useImportTip from '@renderer/utils/compositions/useImportTip'
import { useI18n } from '@renderer/plugins/i18n'
import { getListMusics, getUserLists, overwriteListFull, overwriteListMusics } from '@renderer/store/list/action'
import {
  initLibraryData,
  overwriteLibraryAlbums,
  overwriteLibraryArtists,
  runLegacyLibraryMigration,
  savedAlbums,
  savedArtists,
} from '@renderer/store/library'
import { LIST_IDS } from '@common/constants'
import { defaultList, loveList, userLists } from '@renderer/store/list/state'
import { appSetting, updateSetting } from '@renderer/store/setting'
import migrateSetting from '@common/utils/migrateSetting'
import { stripAppleMusicCredentials } from '@renderer/utils/lyricSettings'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'


export default {
  name: 'SettingUpdate',
  components: {
    SettingSection,
    SettingRow,
  },
  setup() {
    const t = useI18n()
    // const setting = useRefGetter('setting')
    // const settingVersion = useRefGetter('settingVersion')
    // const setSettingVersion = useCommit('setSettingVersion')
    // const setList = useCommit('list', 'setList')
    const showImportTip = useImportTip()

    const getAllLists = async() => {
      const lists = []
      lists.push(await getListMusics(defaultList.id).then(musics => ({ ...defaultList, list: toRaw(musics) })))
      lists.push(await getListMusics(loveList.id).then(musics => ({ ...loveList, list: toRaw(musics) })))

      for await (const list of userLists) {
        lists.push(await getListMusics(list.id).then(musics => ({ ...toRaw(list), list: toRaw(musics) })))
      }

      return lists
    }

    // 保留歌单的扩展元数据（旧版备份没有这些字段，此时返回空对象）
    const pickListMeta = (list) => {
      const meta = {}
      for (const key of ['kind', 'coverUrl', 'description', 'creator', 'createdAt', 'updatedAt']) {
        if (list[key] !== undefined) meta[key] = list[key]
      }
      return meta
    }

    const importOldListData = async(lists) => {
      const allLists = await getAllLists()
      for (const list of lists) {
        try {
          const listMeta = pickListMeta(list)
          const targetList = allLists.find(l => l.id == list.id)
          if (targetList) {
            Object.assign(targetList, listMeta)
            targetList.list = filterMusicList(list.list.map(m => toNewMusicInfo(m)))
          } else {
            allLists.push({
              name: list.name,
              id: list.id,
              list: filterMusicList(list.list.map(m => toNewMusicInfo(m))),
              source: list.source,
              sourceListId: list.sourceListId,
              locationUpdateTime: list.locationUpdateTime ?? null,
              ...listMeta,
            })
          }
        } catch (err) {
          console.log(err)
        }
      }
      const defaultList = allLists.shift().list
      const loveList = allLists.shift().list
      await overwriteListFull({ defaultList, loveList, userList: allLists })
    }
    const importNewListData = async(lists) => {
      const allLists = await getAllLists()
      for (const list of lists) {
        try {
          const listMeta = pickListMeta(list)
          const targetList = allLists.find(l => l.id == list.id)
          if (targetList) {
            Object.assign(targetList, listMeta)
            targetList.list = filterMusicList(list.list).map(m => fixNewMusicInfoQuality(m))
          } else {
            allLists.push({
              name: list.name,
              id: list.id,
              list: filterMusicList(list.list).map(m => fixNewMusicInfoQuality(m)),
              source: list.source,
              sourceListId: list.sourceListId,
              locationUpdateTime: list.locationUpdateTime ?? null,
              ...listMeta,
            })
          }
        } catch (err) {
          console.log(err)
        }
      }
      const defaultList = allLists.shift().list
      const loveList = allLists.shift().list
      await overwriteListFull({ defaultList, loveList, userList: allLists })
    }
    const importOldSettingData = (setting) => {
      setting = stripAppleMusicCredentials(migrateSetting(setting))
      setting['common.isAgreePact'] = true
      updateSetting(setting)
    }
    const importNewSettingData = (setting) => {
      setting = stripAppleMusicCredentials(setting)
      setting['common.isAgreePact'] = true
      updateSetting(setting)
    }


    // 备份恢复后重新加载用户列表与音乐库状态
    const reloadLibraryAfterImport = async() => {
      window.lxData.userLists = await getUserLists()
      await initLibraryData()
    }

    const importAllData = async(path) => {
      let allData
      try {
        allData = await window.lx.worker.main.readLxConfigFile(path)
      } catch (error) {
        return
      }

      switch (allData.type) {
        case 'allData':
          // 兼容0.6.2及以前版本的列表数据
          if (allData.defaultList) await overwriteListMusics({ listId: LIST_IDS.DEFAULT, musicInfos: filterMusicList(allData.defaultList.list.map(m => toNewMusicInfo(m))) })
          else await importOldListData(allData.playList)
          importOldSettingData(allData.setting)
          // 旧版备份没有音乐库实体数据，导入后触发一次强制迁移
          await runLegacyLibraryMigration(true)
          await reloadLibraryAfterImport()
          break
        case 'allData_v2': {
          await importNewListData(allData.playList)
          importNewSettingData(allData.setting)
          const hasLibraryAlbums = Array.isArray(allData.libraryAlbums)
          const hasLibraryArtists = Array.isArray(allData.libraryArtists)
          if (hasLibraryAlbums) await overwriteLibraryAlbums(allData.libraryAlbums)
          if (hasLibraryArtists) await overwriteLibraryArtists(allData.libraryArtists)
          if (!hasLibraryAlbums && !hasLibraryArtists) {
            // 旧版 v2 备份（不含音乐库实体）：强制迁移并刷新列表与音乐库状态
            await runLegacyLibraryMigration(true)
            await reloadLibraryAfterImport()
          }
          break
        }
        default: { showImportTip(allData.type) }
      }
    }
    const handleImportAllData = () => {
      void showSelectDialog({
        title: t('setting__backup_all_import_desc'),
        properties: ['openFile'],
        filters: [
          { name: 'Setting', extensions: ['json', 'lxmc'] },
          { name: 'All Files', extensions: ['*'] },
        ],
      }).then(result => {
        if (result.canceled) return
        void dialog.confirm({
          message: t('setting__backup_part_import_list_confirm'),
          cancelButtonText: t('cancel_button_text'),
          confirmButtonText: t('confirm_button_text'),
        }).then(confirm => {
          if (!confirm) return
          void importAllData(result.filePaths[0])
        })
      })
    }

    const exportAllData = async(path) => {
      let allData = {
        type: 'allData_v2',
        setting: stripAppleMusicCredentials(appSetting),
        playList: await getAllLists(),
        libraryAlbums: toRaw(savedAlbums.value),
        libraryArtists: toRaw(savedArtists.value),
      }
      void window.lx.worker.main.saveLxConfigFile(path, allData)
    }
    const handleExportAllData = () => {
      void openSaveDir({
        title: t('setting__backup_all_export_desc'),
        defaultPath: 'lx_datas_v2.lxmc',
      }).then(result => {
        if (result.canceled) return
        void exportAllData(result.filePath)
      })
    }

    const exportSetting = (path) => {
      const data = {
        type: 'setting_v2',
        data: stripAppleMusicCredentials(appSetting),
      }
      void window.lx.worker.main.saveLxConfigFile(path, data)
    }
    const handleExportSetting = () => {
      void openSaveDir({
        title: t('setting__backup_part_export_setting_desc'),
        defaultPath: 'lx_setting_v2.lxmc',
      }).then(result => {
        if (result.canceled) return
        exportSetting(result.filePath)
      })
    }

    const importSetting = async(path) => {
      let settingData
      try {
        settingData = await window.lx.worker.main.readLxConfigFile(path)
      } catch (error) {
        return
      }

      switch (settingData.type) {
        case 'setting':
          importOldSettingData(settingData.data)
          break
        case 'setting_v2':
          importNewSettingData(settingData.data)
          break
        default: { showImportTip(settingData.type) }
      }
    }
    const handleImportSetting = () => {
      void showSelectDialog({
        title: t('setting__backup_part_import_setting_desc'),
        properties: ['openFile'],
        filters: [
          { name: 'Setting', extensions: ['json', 'lxmc'] },
          { name: 'All Files', extensions: ['*'] },
        ],
      }).then(result => {
        if (result.canceled) return
        void importSetting(result.filePaths[0])
      })
    }

    const exportPlayList = async(path) => {
      const data = {
        type: 'playList_v2',
        data: await getAllLists(),
      }
      void window.lx.worker.main.saveLxConfigFile(path, data)
    }
    const handleExportPlayList = () => {
      void openSaveDir({
        title: t('setting__backup_part_export_list_desc'),
        defaultPath: 'lx_list.lxmc',
      }).then(result => {
        if (result.canceled) return
        void exportPlayList(result.filePath)
      })
    }

    const importPlayList = async(path) => {
      let listData
      try {
        listData = await window.lx.worker.main.readLxConfigFile(path)
      } catch (error) {
        return
      }
      console.log(listData.type)

      switch (listData.type) {
        case 'defautlList': // 兼容0.6.2及以前版本的列表数据
          await overwriteListMusics({ listId: LIST_IDS.DEFAULT, musicInfos: filterMusicList(listData.data.list.map(m => toNewMusicInfo(m))) })
          break
        case 'playList':
          await importOldListData(listData.data)
          break
        case 'playList_v2':
          await importNewListData(listData.data)
          break
        default: { showImportTip(listData.type) }
      }
    }
    const handleImportPlayList = () => {
      void showSelectDialog({
        title: t('setting__backup_part_import_list_desc'),
        properties: ['openFile'],
        filters: [
          { name: 'Play List', extensions: ['json', 'lxmc'] },
          { name: 'All Files', extensions: ['*'] },
        ],
      }).then(result => {
        if (result.canceled) return
        void dialog.confirm({
          message: t('setting__backup_part_import_list_confirm'),
          cancelButtonText: t('cancel_button_text'),
          confirmButtonText: t('confirm_button_text'),
        }).then(confirm => {
          if (!confirm) return
          void importPlayList(result.filePaths[0])
        })
      })
    }

    const exportPlayListToText = async(savePath, isMerge) => {
      const lists = await getAllLists()
      await window.lx.worker.main.exportPlayListToText(savePath, lists, isMerge)
    }
    const handleExportPlayListToText = async() => {
      const confirm = await dialog.confirm({
        message: t('setting__backup_other_export_list_text_confirm'),
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('confirm_button_text'),
      })
      if (confirm) {
        void openSaveDir({
          title: t('setting__backup_other_export_dir'),
          defaultPath: 'lx_list_all.txt',
        }).then(result => {
          if (result.canceled) return
          let path = result.filePath
          if (!path.endsWith('.txt')) path += '.txt'
          void exportPlayListToText(path, true)
        })
      } else {
        void showSelectDialog({
          title: t('setting__backup_other_export_dir'),
          // defaultPath: currentStting.value.download.savePath,
          properties: ['openDirectory'],
        }).then(result => {
          if (result.canceled) return
          void exportPlayListToText(result.filePaths[0], false)
        })
      }
    }

    const exportPlayListToCsv = async(savePath, isMerge) => {
      const lists = await getAllLists()
      await window.lx.worker.main.exportPlayListToCSV(savePath, lists, isMerge, `${t('music_name')},${t('music_singer')},${t('music_album')}\n`)
    }
    const handleExportPlayListToCsv = async() => {
      const confirm = await dialog.confirm({
        message: t('setting__backup_other_export_list_text_confirm'),
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('confirm_button_text'),
      })
      if (confirm) {
        void openSaveDir({
          title: t('setting__backup_other_export_dir'),
          defaultPath: 'lx_list_all.csv',
        }).then(result => {
          if (result.canceled) return
          let path = result.filePath
          if (!path.endsWith('.csv')) path += '.csv'
          void exportPlayListToCsv(path, true)
        })
      } else {
        void showSelectDialog({
          title: t('setting__backup_other_export_dir'),
          // defaultPath: currentStting.value.download.savePath,
          properties: ['openDirectory'],
        }).then(result => {
          if (result.canceled) return
          void exportPlayListToCsv(result.filePaths[0], false)
        })
      }
    }

    const legacyInfo = ref(null)
    const legacyDetecting = ref(false)
    const legacyImporting = ref(false)

    const legacyStatusText = computed(() => {
      if (legacyDetecting.value) return '正在检测原版 LX Music 数据库...'
      const info = legacyInfo.value
      if (!info?.found) return '未在默认位置检测到原版 LX Music 数据库，可手动选择 lx.data.db'
      return `检测到原版 LX Music 数据库 — 喜欢 ${info.loveCount} 首 · 歌单 ${info.userListCount} 个 · 共 ${info.totalTracks} 首`
    })

    const detectLegacy = async(customPath, silent = false) => {
      legacyDetecting.value = true
      try {
        legacyInfo.value = await invoke('detect_legacy_lx_data', { customPath })
      } catch (error) {
        legacyInfo.value = null
        if (!silent) showToast(`检测原版 LX Music 数据失败：${error instanceof Error ? error.message : String(error)}`)
      } finally {
        legacyDetecting.value = false
      }
    }
    const handleDetectLegacyDefault = () => {
      void detectLegacy(null)
    }
    const handleChooseLegacyDb = () => {
      void showSelectDialog({
        title: '选择原版 lx.data.db',
        properties: ['openFile'],
        filters: [{ name: 'LX Database', extensions: ['db'] }],
      }).then(result => {
        if (result.canceled || !result.filePaths.length) return
        void detectLegacy(result.filePaths[0])
      })
    }

    const importLegacyData = async(customPath) => {
      legacyImporting.value = true
      try {
        const report = await invoke('import_legacy_lx_data', { customPath })
        await Promise.all([
          getUserLists(),
          getListMusics(LIST_IDS.LOVE, true),
          initLibraryData(),
        ])
        showToast(`已导入喜欢 ${report.importedLoveTracks} 首、歌单 ${report.importedUserLists} 个（跳过重复 ${report.skippedDuplicates} 首）`, 3000)
      } catch (error) {
        showToast(`导入原版 LX Music 数据失败：${error instanceof Error ? error.message : String(error)}`, 3000)
      } finally {
        legacyImporting.value = false
      }
    }
    const handleImportLegacyDb = () => {
      if (!legacyInfo.value?.found || legacyImporting.value) return
      const customPath = legacyInfo.value.dbPath
      void dialog.confirm({
        message: '将从原版 LX Music 只读导入「我喜欢」与自定义歌单，按曲目 ID 自动去重，原版数据不会被修改。是否继续？',
        cancelButtonText: t('cancel_button_text'),
        confirmButtonText: t('confirm_button_text'),
      }).then(confirm => {
        if (!confirm) return
        void importLegacyData(customPath)
      })
    }

    onMounted(() => {
      void detectLegacy(null, true)
    })

    // window.eventHub.on(eventBaseName.set_config, handleUpdateSetting)

    // onBeforeUnmount(() => {
    //   window.eventHub.off(eventBaseName.set_config, handleUpdateSetting)
    // })

    return {
      // currentStting,
      handleExportPlayList,
      handleImportPlayList,
      handleExportSetting,
      handleImportSetting,
      handleExportAllData,
      handleImportAllData,
      handleExportPlayListToText,
      handleExportPlayListToCsv,
      legacyInfo,
      legacyDetecting,
      legacyImporting,
      legacyStatusText,
      handleDetectLegacyDefault,
      handleChooseLegacyDb,
      handleImportLegacyDb,
    }
  },
}
</script>

<style lang="less" module>
.btnGroup {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.savePath {
  font-size: 12px;
}

.legacyStatus {
  margin: 0;
  font-size: 12px;
  line-height: 1.5;
  color: var(--color-font);
  word-break: break-word;
}

.legacyPath {
  margin: 0;
  font-size: 11.5px;
  line-height: 1.45;
  color: var(--color-font-label);
  word-break: break-all;
}
</style>
