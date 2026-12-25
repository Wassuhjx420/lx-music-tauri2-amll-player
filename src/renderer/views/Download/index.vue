<template>
  <div :class="$style.download">
    <header :class="$style.header">
      <div :class="$style.titleGroup">
        <h1 :class="$style.pageTitle">{{ $t('download') }}</h1>
        <span :class="$style.totalBadge">{{ list.length }}</span>
      </div>
      <base-tab v-model="activeTab" :class="$style.tab" :list="tabs" />
    </header>
    <div :class="$style.content">
      <div class="thead" :class="$style.thead">
        <table>
          <thead>
            <tr>
              <th class="num" style="width: 5%;">#</th>
              <th class="nobreak" :class="{ 'with-pic': isShowAlbumPic }">{{ $t('music_name') }}</th>
              <th class="nobreak" style="width: 22%;">{{ $t('download__progress') }}</th>
              <th class="nobreak" style="width: 18%;">{{ $t('download__status') }}</th>
              <th class="nobreak" style="width: 10%;">{{ $t('download__quality') }}</th>
              <th class="nobreak" style="width: 14%; text-align: right; padding-right: 12px;">{{ $t('action') }}</th>
            </tr>
          </thead>
        </table>
      </div>
      <div v-if="list.length" ref="dom_listContent" :class="$style.content">
        <base-virtualized-list
          ref="listRef" v-slot="{ item, index }" :list="list" key-name="id" :item-height="listItemHeight"
          container-class="scroll" :content-class="['list', $style.listPadBottom].join(' ')"
        >
          <div
            class="list-item"
            :class="[{[$style.active]: playTaskId == item.id }, { selected: rightClickSelectedIndex == index }, { active: selectedList.includes(item) }]"
            @click="handleListItemClick($event, index)" @contextmenu="handleListItemRightClick($event, index)"
          >
            <div class="list-item-cell no-select" :class="$style.num" style="flex: 0 0 5%;">
              <common-playing-bars v-if="playTaskId == item.id" :size="15" :class="$style.playIcon" />
              <span v-else class="num">{{ index + 1 }}</span>
            </div>
            <div class="list-item-cell auto name">
              <common-music-pic v-if="isShowAlbumPic" :music-info="item" />
              <div :class="$style.trackText">
                <span class="select name" :class="$style.trackTitle" :aria-label="getName(item)">{{ getName(item) }}</span>
              </div>
            </div>
            <div class="list-item-cell" style="flex: 0 0 22%;">
              <div :class="$style.progressCell">
                <div :class="$style.progressTrack">
                  <div
                    :class="[
                      $style.progressFill,
                      {
                        [$style.progressDone]: item.status == downloadStatus.COMPLETED,
                        [$style.progressError]: item.status == downloadStatus.ERROR,
                      },
                    ]"
                    :style="{ width: `${Math.min(100, Math.max(0, Number(item.progress) || 0))}%` }"
                  />
                </div>
                <span :class="$style.progressMeta">
                  <span>{{ item.progress }}%</span>
                  <span v-if="item.status == downloadStatus.RUN && item.speed" :class="$style.speedText">{{ item.speed }}/s</span>
                </span>
              </div>
            </div>
            <div class="list-item-cell" style="flex: 0 0 18%;" :aria-label="item.statusText">
              <span
                :class="[
                  $style.statusPill,
                  {
                    [$style.statusDone]: item.status == downloadStatus.COMPLETED,
                    [$style.statusRun]: item.status == downloadStatus.RUN || item.status == downloadStatus.WAITING,
                    [$style.statusError]: item.status == downloadStatus.ERROR,
                  },
                ]"
              >
                <span :class="$style.statusDot" aria-hidden="true" />
                <span :class="$style.statusLabel">{{ item.statusText }}</span>
              </span>
            </div>
            <div class="list-item-cell" style="flex: 0 0 10%;">
              <span :class="$style.qualityBadge">{{ getTypeName(item.metadata.quality) }}</span>
            </div>
            <div class="list-item-cell list-item-actions" :class="$style.actionsCell" style="flex: 0 0 14%;">
              <button
                v-if="item.status == downloadStatus.COMPLETED"
                type="button"
                :class="$style.rowActionBtn"
                :aria-label="$t('list__play')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'play', index })"
              >
                <Play :size="14" fill="currentColor" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                v-if="!item.isComplate && item.status != downloadStatus.WAITING && item.status != downloadStatus.RUN"
                type="button"
                :class="$style.rowActionBtn"
                :aria-label="$t('list__start')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'start', index })"
              >
                <Play :size="14" fill="currentColor" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                v-if="!item.isComplate && (item.status == downloadStatus.RUN || item.status == downloadStatus.WAITING)"
                type="button"
                :class="$style.rowActionBtn"
                :aria-label="$t('list__pause')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'pause', index })"
              >
                <Pause :size="14" fill="currentColor" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                v-if="item.status != downloadStatus.ERROR"
                type="button"
                :class="$style.rowActionBtn"
                :aria-label="$t('list__file')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'file', index })"
              >
                <FolderOpen :size="14" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                v-if="item.status == downloadStatus.ERROR"
                type="button"
                :class="$style.rowActionBtn"
                :aria-label="$t('list__search')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'search', index })"
              >
                <Search :size="14" :stroke-width="2" aria-hidden="true" />
              </button>
              <button
                type="button"
                :class="[$style.rowActionBtn, $style.rowActionDanger]"
                :aria-label="$t('list__remove')"
                ignore-tip
                @click.stop="handleListBtnClick({ action: 'remove', index })"
              >
                <Trash2 :size="14" :stroke-width="2" aria-hidden="true" />
              </button>
            </div>
          </div>
        </base-virtualized-list>
      </div>
      <div v-else :class="$style.noItem">
        <div :class="$style.emptyIcon">
          <DownloadIcon :size="26" :stroke-width="1.7" aria-hidden="true" />
        </div>
        <p v-text="$t('no_item')" />
      </div>
      <DownloadContextMenu
        :show="isShowItemMenu"
        :x="menuLocation.x"
        :y="menuLocation.y"
        :task="menuTargetTask"
        :menus="menus"
        @update:show="handleMenuVisibleChange"
        @select="handleMenuClick"
      />
    </div>
    <common-list-add-modal v-model:show="isShowListAdd" :music-info="selectedAddMusicInfo" teleport="#root" />
    <common-list-add-multiple-modal v-model:show="isShowListAddMultiple" :music-list="selectedList" teleport="#root" @confirm="removeAllSelect" />
  </div>
</template>

<script>
// import { checkPath, openDirInExplorer, openUrl } from '@common/utils/electron'

import { ref, computed } from '@common/utils/vueTools'
import { Download as DownloadIcon, FolderOpen, Pause, Play, Search, Trash2 } from '@lucide/vue'
import DownloadContextMenu from './DownloadContextMenu.vue'
import useListInfo from './useListInfo'
import useList from './useList'
import useTab from './useTab'
import useMenu from './useMenu'
import usePlay from './usePlay'
import useTaskActions from './useTaskActions'
import useMusicAdd from './useMusicAdd'
import { downloadStatus } from '@renderer/store/download/state'
import { appSetting } from '@renderer/store/setting'
import { formatMusicName } from '@renderer/utils'

export default {
  name: 'Download',
  components: {
    DownloadContextMenu,
    DownloadIcon,
    FolderOpen,
    Pause,
    Play,
    Search,
    Trash2,
  },
  setup() {
    const listRef = ref()
    // 用 computed 而不是直接取值，切换设置时行高与封面才能立即响应
    const isShowAlbumPic = computed(() => appSetting['list.isShowAlbumPic'])
    const { tabs, activeTab } = useTab()

    const {
      rightClickSelectedIndex,
      dom_listContent,
      listAll,
      list,
      playTaskId,
    } = useListInfo(activeTab)

    const {
      selectedList,
      listItemHeight,
      removeAllSelect,
      handleSelectData,
    } = useList({ listRef, list, listAll })

    const {
      handlePlayMusic,
      handlePlayMusicLater,
    } = usePlay({ selectedList, list, listAll, removeAllSelect })

    const {
      handleSearch,
      handleOpenMusicDetail,
      handleStartTask,
      handlePauseTask,
      handleRemoveTask,
      handleOpenFile,
    } = useTaskActions({ list, removeAllSelect, selectedList })

    const {
      isShowListAdd,
      isShowListAddMultiple,
      selectedAddMusicInfo,
      handleShowMusicAddModal,
    } = useMusicAdd({ selectedList, list })

    const {
      menus,
      menuLocation,
      isShowItemMenu,
      showMenu,
      menuClick,
    } = useMenu({
      handleStartTask,
      handlePauseTask,
      handleRemoveTask,
      handleOpenFile,
      handlePlayMusic,
      handlePlayMusicLater,
      handleShowMusicAddModal,
      handleSearch,
      handleOpenMusicDetail,
    })

    let clickTime = 0
    let clickIndex = -1
    const doubleClickPlay = index => {
      if (
        window.performance.now() - clickTime > 400 ||
      clickIndex !== index
      ) {
        clickTime = window.performance.now()
        clickIndex = index
        return
      }
      const task = list.value[index]
      if (task.isComplate) {
        handlePlayMusic(list.value.indexOf(task), true)
      } else if (task.status === downloadStatus.RUN || task.status === downloadStatus.WAITING) {
        void handlePauseTask(index, true)
      } else {
        void handleStartTask(index, true)
      }
      clickTime = 0
      clickIndex = -1
    }

    const handleListItemClick = (event, index) => {
      if (rightClickSelectedIndex.value > -1) return
      handleSelectData(index)
      doubleClickPlay(index)
    }
    const menuTargetTask = ref(null)
    const handleListItemRightClick = (event, index) => {
      rightClickSelectedIndex.value = index
      menuTargetTask.value = list.value[index] ?? null
      showMenu(event, list.value[index], index)
    }
    const handleMenuVisibleChange = (val) => {
      isShowItemMenu.value = val
      if (!val) rightClickSelectedIndex.value = -1
    }
    const handleMenuClick = (action) => {
      let index = rightClickSelectedIndex.value
      rightClickSelectedIndex.value = -1
      menuClick(action, index)
    }

    const handleListBtnClick = ({ action, index }) => {
      switch (action) {
        case 'play':
          handlePlayMusic(index, true)
          break
        case 'start':
          void handleStartTask(index, true)
          break
        case 'pause':
          void handlePauseTask(index, true)
          break
        case 'remove':
          void handleRemoveTask(index, true)
          break
        case 'file':
          void handleOpenFile(index)
          break
        case 'search':
          handleSearch(index)
          break
      }
    }

    const getName = (downloadInfo) => {
      return formatMusicName(appSetting['download.fileName'], downloadInfo.metadata.musicInfo.name, downloadInfo.metadata.musicInfo.singer)
    }
    const getTypeName = (quality) => {
      return quality == 'flac24bit' ? 'FLAC Hires' : quality?.toUpperCase()
    }
    return {
      listRef,
      list,
      downloadStatus,
      rightClickSelectedIndex,
      dom_listContent,
      tabs,
      activeTab,
      selectedList,
      listItemHeight,
      playTaskId,

      isShowListAdd,
      isShowListAddMultiple,
      selectedAddMusicInfo,

      removeAllSelect,

      menus,
      menuLocation,
      isShowItemMenu,
      menuTargetTask,

      handleListItemClick,
      handleListItemRightClick,
      handleMenuVisibleChange,
      handleMenuClick,
      handleListBtnClick,

      getName,
      getTypeName,
      isShowAlbumPic,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.download {
  position: relative;
  overflow: hidden;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;

  :global(.list-item) {
    &.active {
      color: var(--color-primary);
    }
  }
}
.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 26px 14px;
}

.titleGroup {
  display: flex;
  align-items: baseline;
  gap: 10px;
  min-width: 0;
}

.pageTitle {
  margin: 0;
  font-size: 26px;
  font-weight: 800;
  letter-spacing: -0.025em;
  line-height: 1.1;
  color: var(--ym-ink);
}

.totalBadge {
  font-size: 13px;
  font-weight: 600;
  color: var(--ym-faint);
  .mixin-tabular-nums();
}

.num {
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  position: relative;
}

.playIcon {
  color: var(--ym-ink);
}

.trackText {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  align-items: center;
}

.trackTitle {
  font-weight: 600;
  color: var(--ym-ink);
}

.progressCell {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding-right: 10px;
  box-sizing: border-box;
}

.progressTrack {
  flex: 1 1 auto;
  min-width: 56px;
  height: 5px;
  border-radius: 999px;
  background-color: var(--ym-glass-raised);
  overflow: hidden;
}

.progressFill {
  height: 100%;
  border-radius: 999px;
  background-color: var(--ym-ink);
  transition: width 160ms ease;

  &.progressDone {
    background-color: #22c55e;
  }

  &.progressError {
    background-color: #e5484d;
  }
}

.progressMeta {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  font-weight: 600;
  color: var(--ym-muted);
  .mixin-tabular-nums();
}

.speedText {
  font-size: 11px;
  font-weight: 500;
  color: var(--ym-faint);
}

.statusPill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  max-width: 100%;
  font-size: 12px;
  font-weight: 500;
  color: var(--ym-muted);
}

.statusDot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  flex: none;
  background-color: var(--ym-faint);
}

.statusDone {
  color: var(--ym-ink);

  .statusDot {
    background-color: #22c55e;
  }
}

.statusRun {
  color: var(--ym-ink);

  .statusDot {
    background-color: var(--ym-ink);
  }
}

.statusError {
  color: #e5484d;

  .statusDot {
    background-color: #e5484d;
  }
}

.statusLabel {
  .mixin-ellipsis-1();
}

.qualityBadge {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  font-size: 10.5px;
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--ym-muted);
  line-height: 1.3;
}

.actionsCell {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  padding-right: 10px !important;
}

.rowActionBtn {
  width: 28px;
  height: 28px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--ym-muted);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background-color: var(--ym-glass-raised);
    color: var(--ym-ink);
  }
}

.rowActionDanger {
  &:hover {
    background-color: rgba(229, 72, 77, 0.12);
    color: #e5484d;
  }
}

.listPadBottom {
  padding-bottom: 110px;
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
  padding-bottom: 72px;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  align-items: center;
  gap: 12px;

  p {
    margin: 0;
    font-size: 14px;
    font-weight: 500;
    color: var(--ym-faint);
  }
}

.emptyIcon {
  width: 56px;
  height: 56px;
  border-radius: 18px;
  background-color: var(--ym-surface);
  color: var(--ym-faint);
  display: inline-flex;
  align-items: center;
  justify-content: center;
}

</style>

