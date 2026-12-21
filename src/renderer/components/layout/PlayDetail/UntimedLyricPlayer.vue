<template>
  <div
    ref="containerRef"
    :class="$style.root"
    :style="rootStyle"
    @contextmenu.stop.prevent="handleContextMenu"
  >
    <div :class="$style.list">
      <p
        v-for="(line, index) in lines"
        :key="index"
        :class="$style.line"
      >
        <span
          v-for="(segment, segIdx) in splitLyricFontRuns(line)"
          :key="segIdx"
          :style="segment.isCjk ? scriptFontStyles.cjk : scriptFontStyles.latin"
        >{{ segment.text }}</span>
      </p>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from '@common/utils/vueTools'
import { appSetting } from '@renderer/store/setting'
import {
  getScriptFontStyles,
  loadSystemFontFamilies,
  splitLyricFontRuns,
  systemFontFamilies,
} from '@renderer/utils/lyricFont'

interface Props {
  lines: string[]
  musicId?: string | number
  align?: 'left' | 'center' | 'right'
  fontSize: number
}

const props = withDefaults(defineProps<Props>(), {
  musicId: '',
  align: 'left',
})

const emit = defineEmits<{
  contextmenu: [event: MouseEvent]
}>()

const containerRef = ref<HTMLElement | null>(null)
void loadSystemFontFamilies()

const scriptFontStyles = computed(() => getScriptFontStyles(appSetting, systemFontFamilies.value))

const rootStyle = computed(() => ({
  '--untimed-font-size': `${props.fontSize}rem`,
  '--untimed-text-align': props.align == 'right' ? 'right' : (props.align == 'center' ? 'center' : 'left'),
}))

const resetScrollToTop = () => {
  void nextTick(() => {
    if (containerRef.value) {
      containerRef.value.scrollTop = 0
    }
  })
}

// Reset scroll to top ONLY when musicId changes (switching tracks)
watch(() => props.musicId, () => {
  resetScrollToTop()
})

onMounted(() => {
  resetScrollToTop()
})

const handleContextMenu = (event: Event) => {
  if (!(event instanceof MouseEvent)) return
  emit('contextmenu', event)
}
</script>

<style lang="less" module>
.root {
  position: absolute;
  inset: 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 16vh clamp(16px, 3vw, 48px) 35vh clamp(16px, 3vw, 48px);
  box-sizing: border-box;
  scroll-behavior: smooth;
  pointer-events: auto;
  user-select: text;
  z-index: 1;

  mask-image: linear-gradient(
    to bottom,
    transparent 0%,
    black 12%,
    black 88%,
    transparent 100%
  );
  -webkit-mask-image: linear-gradient(
    to bottom,
    transparent 0%,
    black 12%,
    black 88%,
    transparent 100%
  );

  &::-webkit-scrollbar {
    width: 6px;
  }
  &::-webkit-scrollbar-thumb {
    background: rgba(255, 255, 255, 0.16);
    border-radius: 3px;
  }
  &::-webkit-scrollbar-track {
    background: transparent;
  }
}

.list {
  display: flex;
  flex-direction: column;
  gap: 0.85em;
  width: 100%;
}

.line {
  margin: 0;
  padding: 0.15em 0;
  font-size: var(--untimed-font-size, 2.4rem);
  font-family: var(--playDetail-lrc-font-family, inherit);
  font-weight: var(--playDetail-lrc-font-weight, 400);
  line-height: 1.35;
  letter-spacing: -0.015em;
  color: var(--play-detail-text, #f4f7f8);
  opacity: 0.88;
  text-align: var(--untimed-text-align, left);
  text-shadow: 0 1px 3px rgba(0, 0, 0, .72);
  cursor: default;
  transition: opacity 0.25s ease;

  &:hover {
    opacity: 1;
  }
}
</style>
