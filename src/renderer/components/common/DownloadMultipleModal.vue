<template>
  <material-modal :show="show" :close-btn="false" :bg-close="bgClose" :teleport="teleport" max-width="calc(100vw - 32px)" @close="handleClose">
    <main :class="$style.main">
      <header :class="$style.header">
        <div :class="$style.heading">
          <h2 :class="$style.title">{{ $t('download__multiple_tip', { len: list.length }) }}</h2>
          <p :class="$style.subtitle">{{ $t('download__multiple_tip2') }}</p>
        </div>
        <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="handleClose">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </header>

      <div :class="$style.list">
        <button
          v-for="opt in qualityOptions"
          :key="opt.id"
          type="button"
          :class="$style.qualityRow"
          ignore-tip
          @click="handleClick(opt.id)"
        >
          <span :class="$style.tierBadge">{{ opt.tag }}</span>
          <span :class="$style.qualityName">{{ opt.label }}</span>
          <Download :size="15" :stroke-width="2" :class="$style.dlIcon" aria-hidden="true" />
        </button>
      </div>
    </main>
  </material-modal>
</template>

<script>
import { Download, X } from '@lucide/vue'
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
    bgClose: {
      type: Boolean,
      default: true,
    },
    listId: {
      type: String,
      default: '',
    },
    list: {
      type: Array,
      default() {
        return []
      },
    },
    teleport: {
      type: String,
      default: '#root',
    },
  },
  emits: ['update:show', 'confirm'],
  computed: {
    qualityOptions() {
      return [
        { id: '128k', tag: '128K', label: `${this.$t('download__normal')} 128K` },
        { id: '320k', tag: 'HQ', label: `${this.$t('download__high_quality')} 320K` },
        { id: 'flac', tag: 'SQ', label: `${this.$t('download__lossless')} FLAC` },
        { id: 'flac24bit', tag: 'HI-RES', label: `${this.$t('download__lossless')} FLAC Hires` },
      ]
    },
  },
  methods: {
    handleClick(quality) {
      void createDownloadTasks(this.list.filter(item => item.source != 'local'), quality, this.listId)
      this.handleClose()
      this.$emit('confirm')
    },
    handleClose() {
      this.$emit('update:show', false)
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
  line-height: 1.35;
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

.dlIcon {
  flex: none;
  color: var(--color-font-label);
  opacity: 0.65;
  transition: opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}
</style>
