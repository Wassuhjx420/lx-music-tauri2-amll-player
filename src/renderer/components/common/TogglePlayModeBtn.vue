<template>
  <div :class="[$style.btnContent, { [$style.pillWrap]: pill }]">
    <button
      type="button"
      :class="[$style.btn, { [$style.pillBtn]: pill, [$style.modeActive]: pill && isActive }]"
      :aria-label="labelText"
      @pointerdown="isPressed = true"
      @pointerup="isPressed = false"
      @pointercancel="isPressed = false"
      @pointerleave="isPressed = false"
      @click="handleClick"
    >
      <span :class="[$style.pressWrap, { [$style.pressed]: isPressed }]" aria-hidden="true">
        <span :class="$style.iconStage">
          <span v-if="isShuffleKind" :class="[$style.iconSlot, $style.iconVisible]">
            <Shuffle :size="pill ? 20 : 16" :stroke-width="1.95" />
          </span>
          <template v-else>
            <span :class="[$style.iconSlot, { [$style.iconVisible]: mode === 'singleLoop' }]">
              <Repeat1 :size="pill ? 20 : 16" :stroke-width="1.95" />
            </span>
            <span :class="[$style.iconSlot, { [$style.iconVisible]: mode !== 'singleLoop' }]">
              <Repeat :size="pill ? 20 : 16" :stroke-width="1.95" />
            </span>
          </template>
        </span>
      </span>
      <span v-if="pill" :class="[$style.dot, { [$style.dotVisible]: isActive }]" aria-hidden="true" />
    </button>
  </div>
</template>

<script>
import { computed, ref, watch } from '@common/utils/vueTools'
import { Repeat, Repeat1, Shuffle } from '@lucide/vue'
import { appSetting } from '@renderer/store/setting'
import { useI18n } from '@renderer/plugins/i18n'
import useNextTogglePlay from '@renderer/utils/compositions/useNextTogglePlay'

const lastNonRandomMode = ref('listLoop')

watch(() => appSetting['player.togglePlayMethod'], (mode) => {
  if (mode !== 'random') lastNonRandomMode.value = mode
}, { immediate: true })
</script>

<script setup>

const props = defineProps({
  pill: {
    type: Boolean,
    default: false,
  },
  kind: {
    type: String,
    default: 'repeat',
  },
})

const t = useI18n()

const {
  nextTogglePlayName,
  toggleNextPlayMode,
} = useNextTogglePlay()

const isPressed = ref(false)

const isShuffleKind = computed(() => props.kind === 'shuffle')

const mode = computed(() => appSetting['player.togglePlayMethod'])

const isActive = computed(() => {
  if (isShuffleKind.value) return mode.value === 'random'
  return mode.value === 'listLoop' || mode.value === 'singleLoop'
})

const labelText = computed(() => {
  if (isShuffleKind.value) return t('player__play_toggle_mode_random')
  switch (mode.value) {
    case 'listLoop': return t('player__play_toggle_mode_list_loop')
    case 'singleLoop': return t('player__play_toggle_mode_single_loop')
    case 'list': return t('player__play_toggle_mode_list')
    default: return nextTogglePlayName.value
  }
})

const handleClick = () => {
  if (isShuffleKind.value) {
    toggleNextPlayMode(isActive.value ? (lastNonRandomMode.value || 'listLoop') : 'random')
    return
  }
  if (mode.value === 'listLoop') {
    toggleNextPlayMode('singleLoop')
  } else if (mode.value === 'singleLoop') {
    toggleNextPlayMode('list')
  } else {
    toggleNextPlayMode('listLoop')
  }
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.btnContent {
  flex: none;
  display: inline-flex;
  align-items: center;

  &.pillWrap {
    width: var(--ym-dock-pill-width, 52px);
    height: var(--ym-dock-height, @height-player);
  }
}

.pressWrap {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transform-origin: center center;
  will-change: transform;
  backface-visibility: hidden;
  transition: transform var(--motion-dur-press) var(--motion-spring-30);
  .mixin-motion-crisp();

  &.pressed {
    transform: translate3d(0, 0, 0) scale3d(0.86, 0.86, 1);
    transition: transform var(--motion-dur-press) var(--motion-ease-press-down);
  }
}

:global(:root.disableAnimation) .pressWrap,
:global(:root.disableAnimation) .iconSlot,
:global(:root.disableAnimation) .dot {
  transition: none !important;
}

@media (prefers-reduced-motion: reduce) {
  .pressWrap,
  .iconSlot,
  .dot {
    transition: none !important;
  }
}

.btn {
  position: relative;
  color: var(--color-font);
  opacity: .72;
  justify-content: center;
  align-items: center;
  transition: color @transition-fast, opacity @transition-fast, background-color @transition-fast;
  cursor: pointer;
  background-color: transparent;
  border: none;
  width: 28px;
  height: 28px;
  border-radius: @radius-sm;
  display: flex;
  padding: 0;
  outline: none;

  &:hover {
    opacity: 1;
    background-color: var(--ui-hover-surface);
  }

  &:active {
    opacity: 1;
    background-color: var(--ui-active-surface);
  }
}

.btn.pillBtn {
  width: var(--ym-dock-pill-width, 52px);
  height: var(--ym-dock-height, @height-player);
  border-radius: var(--ym-dock-radius, @radius-dock);
  background-color: var(--ym-floating);
  border: none;
  color: var(--ym-muted);
  opacity: 1;
  box-shadow: var(--ui-shadow-playbar);
  transition:
    background-color 120ms ease,
    color 140ms ease;
  .mixin-motion-crisp();

  &:hover {
    background-color: var(--ym-surface);
    color: var(--ym-ink);
  }

  &.modeActive {
    color: var(--color-primary);

    &:hover {
      color: var(--color-primary);
    }
  }
}

:global(html.theme-dark) .btn.pillBtn:hover {
  background-color: var(--ym-raised);
}

.iconStage {
  position: relative;
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.iconSlot {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transform: translate3d(0, 0, 0) scale3d(0.01, 0.01, 1);
  will-change: transform, opacity;
  .mixin-motion-crisp();
  transition:
    opacity 180ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 0.2, 1);

  &.iconVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  }
}

.dot {
  position: absolute;
  bottom: var(--ym-dock-dot-bottom, 11px);
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background-color: var(--color-primary);
  opacity: 0;
  transform: scale3d(0, 0, 1);
  will-change: transform, opacity;
  transition: transform 240ms var(--motion-spring-20), opacity 200ms ease;
  .mixin-motion-crisp();

  &.dotVisible {
    opacity: 1;
    transform: scale3d(1, 1, 1);
  }
}
</style>
