<template>
  <material-modal :show="show" :close-btn="false" :bg-close="bgClose" :teleport="teleport" max-width="calc(100vw - 32px)" @close="handleClose">
    <main :class="$style.main">
      <header :class="$style.header">
        <div :class="$style.heading">
          <h2 :class="$style.title">下载歌曲</h2>
          <p v-if="info.name" :class="$style.subtitle" :title="info.name">
            {{ info.name }}<span v-if="info.singer"> · {{ info.singer }}</span>
          </p>
        </div>
        <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="handleClose">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </header>

      <div :class="$style.list">
        <button
          v-for="quality in qualitys"
          :key="quality.type"
          type="button"
          :class="$style.qualityRow"
          ignore-tip
          @click="handleClick(quality.type)"
        >
          <span :class="$style.tierBadge">{{ getTierTag(quality.type) }}</span>
          <span :class="$style.qualityName">{{ getTypeName(quality.type) }}</span>
          <span v-if="quality.size" :class="$style.sizeText">{{ quality.size.toUpperCase() }}</span>
          <Download :size="15" :stroke-width="2" :class="$style.dlIcon" aria-hidden="true" />
        </button>
        <p v-if="!qualitys.length" :class="$style.empty">暂无可下载音质</p>
      </div>
    </main>
  </material-modal>
</template>

<script>
import { Download, X } from '@lucide/vue'
import { qualityList } from '@renderer/store'
import { createDownloadTasks } from '@renderer/store/download/action'

export default {
  components: {
    Download,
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
    listId: {
      type: String,
      default: '',
    },
    bgClose: {
      type: Boolean,
      default: true,
    },
    teleport: {
      type: String,
      default: '#root',
    },
  },
  emits: ['update:show'],
  setup() {
    return {
      qualityList,
    }
  },
  computed: {
    info() {
      return this.musicInfo || {}
    },
    sourceQualityList() {
      return this.qualityList[this.musicInfo?.source] || []
    },
    qualitys() {
      return this.info.meta?.qualitys?.filter(quality => this.checkSource(quality.type)) || []
    },
  },
  methods: {
    handleClick(quality) {
      void createDownloadTasks([this.musicInfo], quality, this.listId)
      this.handleClose()
    },
    handleClose() {
      this.$emit('update:show', false)
    },
    getTierTag(quality) {
      switch (quality) {
        case 'flac24bit': return 'HI-RES'
        case 'flac':
        case 'ape':
        case 'wav': return 'SQ'
        case '320k': return 'HQ'
        default: return String(quality || '').toUpperCase()
      }
    },
    getTypeName(quality) {
      switch (quality) {
        case 'flac24bit':
          return this.$t('download__lossless') + ' FLAC Hires'
        case 'flac':
        case 'ape':
        case 'wav':
          return this.$t('download__lossless') + ' ' + quality.toUpperCase()
        case '320k':
          return this.$t('download__high_quality') + ' ' + quality.toUpperCase()
        case '192k':
        case '128k':
          return this.$t('download__normal') + ' ' + quality.toUpperCase()
        default:
          return String(quality || '')
      }
    },
    checkSource(quality) {
      return this.sourceQualityList.includes(quality)
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  width: 360px;
  max-width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
}

.header {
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

.list {
  padding: 14px 20px 18px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.qualityRow {
  width: 100%;
  height: 46px;
  padding: 0 14px;
  box-sizing: border-box;
  border: none;
  border-radius: 12px;
  background: var(--ym-surface);
  color: var(--color-font);
  display: flex;
  align-items: center;
  gap: 10px;
  cursor: pointer;
  outline: none;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);

    .dlIcon {
      opacity: 1;
    }
  }
}

.tierBadge {
  flex: none;
  min-width: 44px;
  padding: 3px 7px;
  border-radius: 999px;
  background: var(--color-button-background);
  color: var(--color-font);
  font-size: 10.5px;
  font-weight: 700;
  text-align: center;
  letter-spacing: 0.02em;
}

.qualityName {
  flex: 1 1 auto;
  min-width: 0;
  font-size: 13px;
  font-weight: 600;
  text-align: left;
  .mixin-ellipsis-1();
}

.sizeText {
  flex: none;
  font-size: 12px;
  font-weight: 500;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}

.dlIcon {
  flex: none;
  color: var(--color-font-label);
  opacity: 0.65;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.empty {
  margin: 16px 0;
  text-align: center;
  font-size: 13px;
  color: var(--color-font-label);
}
</style>
