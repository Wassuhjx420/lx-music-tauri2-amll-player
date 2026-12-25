<template>
  <material-modal :show="show" :close-btn="false" :bg-close="bgClose" :teleport="teleport" max-width="calc(100vw - 32px)" @close="handleClose">
    <main :class="$style.main">
      <header :class="$style.header">
        <div :class="$style.heading">
          <h2 :class="$style.title">{{ isMove ? '移动到歌单' : '添加到歌单' }}</h2>
          <p v-if="currentMusicInfo.name" :class="$style.subtitle" :title="currentMusicInfo.name">
            {{ currentMusicInfo.name }}<span v-if="currentMusicInfo.singer"> · {{ currentMusicInfo.singer }}</span>
          </p>
        </div>
        <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="handleClose">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </header>

      <div class="scroll" :class="$style.listBody">
        <button
          v-for="(item, index) in lists"
          :key="item.id"
          type="button"
          :class="[$style.listRow, { [$style.rowAdded]: item.isExist }]"
          :disabled="item.isExist"
          ignore-tip
          @click="handleClick(index)"
        >
          <span :class="[$style.coverBox, { [$style.loveBox]: item.id === loveListId }]">
            <Heart v-if="item.id === loveListId" :size="15" fill="currentColor" :stroke-width="2" aria-hidden="true" />
            <img v-else-if="item.coverUrl" :src="item.coverUrl" :class="$style.coverImg" alt="" decoding="async">
            <ListMusic v-else :size="15" :stroke-width="1.9" aria-hidden="true" />
          </span>
          <span :class="$style.rowName">{{ item.name }}</span>
          <span v-if="item.isExist" :class="$style.addedTag">
            <Check :size="14" :stroke-width="2.4" aria-hidden="true" />
            <span>已添加</span>
          </span>
          <span v-else :class="$style.rowAction" aria-hidden="true">
            <Plus :size="15" :stroke-width="2" />
          </span>
        </button>
      </div>

      <footer :class="$style.footer">
        <div v-if="isEditing" :class="$style.newListForm">
          <input
            ref="newListInputRef"
            v-model.trim="newListName"
            type="text"
            :class="$style.newListInput"
            :placeholder="$t('lists__new_list_input')"
            maxlength="64"
            ignore-tip
            @keyup.enter="handleSaveList"
            @keyup.escape.stop="cancelEditing"
          >
          <button type="button" :class="$style.confirmCreateBtn" :disabled="!newListName" @click="handleSaveList">创建</button>
          <button type="button" :class="$style.cancelCreateBtn" aria-label="取消" ignore-tip @click="cancelEditing">
            <X :size="14" :stroke-width="2.2" aria-hidden="true" />
          </button>
        </div>
        <button v-else type="button" :class="$style.newListTrigger" ignore-tip @click="handleEditing">
          <Plus :size="15" :stroke-width="2.2" aria-hidden="true" />
          <span>{{ $t('lists__new_list_btn') }}</span>
        </button>
      </footer>
    </main>
  </material-modal>
</template>

<script>
import { watch, ref, onBeforeUnmount } from '@common/utils/vueTools'
import { loveList, userLists } from '@renderer/store/list/state'
import { addListMusics, moveListMusics, createUserList, getMusicExistListIds } from '@renderer/store/list/action'
import { getPlaylistKind } from '@renderer/store/library'
import useKeyDown from '@renderer/utils/compositions/useKeyDown'
import { useI18n } from '@root/lang'
import { dialog } from '@renderer/plugins/Dialog'
import { Check, Heart, ListMusic, Plus, X } from '@lucide/vue'

export default {
  components: {
    Check,
    Heart,
    ListMusic,
    Plus,
    X,
  },
  props: {
    show: {
      type: Boolean,
      default: false,
    },
    musicInfo: {
      type: [Object, null],
      required: true,
    },
    bgClose: {
      type: Boolean,
      default: true,
    },
    excludeListId: {
      type: Array,
      default() {
        return []
      },
    },
    fromListId: {
      type: String,
      default: null,
    },
    isMove: {
      type: Boolean,
      default: false,
    },
    teleport: {
      type: String,
      default: '#root',
    },
  },
  emits: ['update:show'],
  setup(props) {
    const keyModDown = useKeyDown('mod')
    const t = useI18n()
    const lists = ref([])
    const currentMusicInfo = ref({})

    const checkMusicExist = (musicInfo) => {
      const mid = musicInfo.id
      void getMusicExistListIds(mid).then(ids => {
        if (mid != musicInfo.id) return
        for (const list of lists.value) {
          if (ids.includes(list.id)) list.isExist = true
        }
      })
    }

    let stopWatchUserList = null

    const getList = () => {
      lists.value = [
        { ...loveList, name: t(loveList.name) },
        ...userLists.filter(l => getPlaylistKind(l) === 'created'),
      ].filter(l => !props.excludeListId.includes(l.id)).map(l => ({ ...l, isExist: false }))
      checkMusicExist(currentMusicInfo.value)
    }

    watch(() => props.show, show => {
      if (!show) {
        if (stopWatchUserList) {
          stopWatchUserList()
          stopWatchUserList = null
        }
        return
      }
      if (!props.musicInfo) return lists.value = []

      currentMusicInfo.value = 'progress' in props.musicInfo ? props.musicInfo.metadata.musicInfo : props.musicInfo

      getList()

      stopWatchUserList = watch(userLists, getList)
    })

    onBeforeUnmount(() => {
      if (stopWatchUserList) {
        stopWatchUserList()
        stopWatchUserList = null
      }
    })

    return {
      keyModDown,
      lists,
      checkMusicExist,
      currentMusicInfo,
      loveListId: loveList.id,
    }
  },
  data() {
    return {
      isEditing: false,
      newListName: '',
    }
  },
  watch: {
    show(val) {
      if (!val) {
        this.isEditing = false
        this.newListName = ''
      }
    },
  },
  methods: {
    handleClick(index) {
      if (this.isMove) void moveListMusics(this.fromListId, this.lists[index].id, [this.currentMusicInfo])
      else void addListMusics(this.lists[index].id, [this.currentMusicInfo])

      this.lists[index].isExist = true
      if (this.keyModDown && !this.isMove) return
      this.$nextTick(() => {
        this.handleClose()
      })
    },
    handleClose() {
      this.$emit('update:show', false)
    },
    handleEditing() {
      if (this.isEditing) return
      this.isEditing = true
      this.$nextTick(() => {
        this.$refs.newListInputRef?.focus()
      })
    },
    cancelEditing() {
      this.isEditing = false
      this.newListName = ''
    },
    async handleSaveList() {
      const name = this.newListName.trim()
      this.newListName = ''
      this.isEditing = false
      if (!name || (
        userLists.some(l => l.name == name) && !(await dialog.confirm(window.i18n.t('list_duplicate_tip'))))
      ) return
      void createUserList({ name, kind: 'created' })
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  width: 380px;
  max-width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  min-height: 0;
  color: var(--color-font);
}

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  box-sizing: border-box;
  border-bottom: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.heading {
  min-width: 0;
  flex: 1;
}

.title {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--color-font);
}

.subtitle {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--color-font-label);
  line-height: 1.3;
  .mixin-ellipsis-1();
}

.closeBtn {
  width: 30px;
  height: 30px;
  flex: none;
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

.listBody {
  flex: 1 1 auto;
  min-height: 80px;
  max-height: 320px;
  overflow-y: auto;
  padding: 10px 10px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.listRow {
  width: 100%;
  height: 48px;
  flex: none;
  padding: 0 10px;
  box-sizing: border-box;
  border: none;
  border-radius: 12px;
  background: transparent;
  color: var(--color-font);
  display: flex;
  align-items: center;
  gap: 12px;
  text-align: left;
  cursor: pointer;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover:not(:disabled) {
    background: var(--ym-surface);

    .rowAction {
      opacity: 0.9;
    }
  }

  &:active:not(:disabled) {
    background: var(--ym-raised);
  }

  &.rowAdded {
    opacity: 0.56;
    cursor: default;
  }
}

.coverBox {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  flex: none;
  overflow: hidden;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--color-button-background);
  color: var(--color-font-label);
}

.loveBox {
  background: rgba(255, 59, 92, 0.14);
  color: var(--ym-heart, #ff3b5c);
}

.coverImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.rowName {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 13.5px;
  font-weight: 600;
  color: var(--color-font);
  .mixin-ellipsis-1();
}

.addedTag {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 12px;
  font-weight: 600;
  color: var(--color-font-label);
}

.rowAction {
  flex: none;
  color: var(--color-font-label);
  opacity: 0;
  display: inline-flex;
  align-items: center;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.footer {
  flex: none;
  padding: 12px 20px 16px;
  box-sizing: border-box;
  border-top: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.newListTrigger {
  width: 100%;
  height: 38px;
  padding: 0 14px;
  box-sizing: border-box;
  border: none;
  border-radius: 12px;
  background: var(--color-button-background);
  color: var(--color-font);
  font-size: 13px;
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  cursor: pointer;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--color-button-background-hover);
  }
}

.newListForm {
  display: flex;
  align-items: center;
  gap: 8px;
}

.newListInput {
  flex: 1 1 auto;
  min-width: 0;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--ym-line-strong);
  border-radius: 999px;
  background: var(--color-button-background);
  color: var(--color-font);
  font-size: 13px;
  font-family: inherit;
  outline: none;
  box-sizing: border-box;

  &::placeholder {
    color: var(--color-font-label);
  }
}

.confirmCreateBtn {
  height: 36px;
  padding: 0 16px;
  border: none;
  border-radius: 999px;
  background: var(--ym-ink, var(--color-font));
  color: var(--color-content-background);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  flex: none;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover:not(:disabled) {
    opacity: 0.88;
  }

  &:disabled {
    opacity: 0.4;
    cursor: default;
  }
}

.cancelCreateBtn {
  width: 32px;
  height: 32px;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--color-font-label);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  flex: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out), color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-surface);
    color: var(--color-font);
  }
}
</style>
