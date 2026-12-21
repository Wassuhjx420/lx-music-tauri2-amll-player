<template>
  <span ref="odometerRef" :class="$style.odometer">
    <template v-for="token in tokens" :key="token.key">
      <span v-if="token.isDigit" :class="$style.digitViewport">
        <span
          :data-odo-key="token.key"
          :data-odo-digit="token.digit"
          :class="$style.digitStrip"
          :style="{ transform: `translate3d(0, ${-token.digit * ROW_HEIGHT_EM}em, 0)` }"
        >
          <span v-for="(d, rowIdx) in DIGITS" :key="rowIdx" :class="$style.digitCell">{{ d }}</span>
        </span>
      </span>
      <span v-else :class="$style.staticChar">{{ token.char }}</span>
    </template>
  </span>
</template>

<script setup lang="ts">
/**
 * Clean zero-blur WAAPI odometer digit strip inspired by MIT guanmo-ai/ui-moments.
 * Groups consecutive digits with right-to-left keys so changing digit counts
 * (e.g. 9 -> 10) never mis-animate existing place values.
 */
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { animateElement, isMotionEnabled } from '@renderer/utils/springMotion'

const ROW_HEIGHT_EM = 1.35
const DIGITS = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0]

interface Token {
  key: string
  isDigit: boolean
  char: string
  digit: number
}

interface SlotState {
  strip: HTMLElement | null
  digit: number
  startPos: number
  targetPos: number
  motion: Animation | null
}

const props = withDefaults(defineProps<{
  value: string | number
  /** Disable animation on rapid scrubbing */
  instant?: boolean
  /** Gentle spring overshoot for discrete step counters */
  overshoot?: boolean
}>(), {
  instant: false,
  overshoot: false,
})

const odometerRef = ref<HTMLElement | null>(null)
const slots = new Map<string, SlotState>()
const prevRaw = ref(String(props.value))

const tokenize = (raw: string): Token[] => {
  const result: Token[] = []
  let i = 0
  let groupIndex = 0
  while (i < raw.length) {
    const ch = raw[i]
    if (ch >= '0' && ch <= '9') {
      let end = i
      while (end < raw.length && raw[end] >= '0' && raw[end] <= '9') end++
      const len = end - i
      for (let j = 0; j < len; j++) {
        const placeFromRight = len - 1 - j
        const digit = Number(raw[i + j])
        result.push({
          key: `g${groupIndex}_p${placeFromRight}`,
          isDigit: true,
          char: raw[i + j],
          digit,
        })
      }
      groupIndex++
      i = end
    } else {
      result.push({
        key: `s${i}_${ch}`,
        isDigit: false,
        char: ch,
        digit: 0,
      })
      i++
    }
  }
  return result
}

const tokens = computed(() => tokenize(String(props.value)))

const syncStripSlots = () => {
  const rootEl = odometerRef.value
  if (!rootEl) return
  const seen = new Set<string>()
  const els = rootEl.querySelectorAll<HTMLElement>('[data-odo-key]')
  els.forEach(el => {
    const key = el.dataset.odoKey
    if (!key) return
    seen.add(key)
    const existing = slots.get(key)
    if (existing) {
      existing.strip = el
    } else {
      const digit = Number(el.dataset.odoDigit ?? '0')
      slots.set(key, {
        strip: el,
        digit,
        startPos: digit,
        targetPos: digit,
        motion: null,
      })
    }
  })
  for (const [key, state] of slots.entries()) {
    if (!seen.has(key)) {
      state.motion?.cancel()
      slots.delete(key)
    }
  }
}

onMounted(syncStripSlots)

const getProgress = (anim: Animation | null): number => {
  if (!anim || anim.playState !== 'running') return 1
  const p = anim.effect?.getComputedTiming().progress
  return typeof p === 'number' && Number.isFinite(p) ? Math.min(1, Math.max(0, p)) : 1
}

const parseSortableNumber = (raw: string): number => {
  const cleaned = raw.replace(/,/g, '')
  const direct = Number.parseFloat(cleaned)
  if (!cleaned.includes(':') && Number.isFinite(direct)) return direct
  const parts = cleaned.split(':').map(n => Number.parseFloat(n))
  if (parts.every(Number.isFinite)) {
    return parts.reduce((acc, part) => acc * 60 + part, 0)
  }
  return Number.NaN
}

watch(() => String(props.value), (nextStr, oldStr) => {
  const prevNum = parseSortableNumber(oldStr ?? prevRaw.value)
  const nextNum = parseSortableNumber(nextStr)
  const rising = Number.isFinite(prevNum) && Number.isFinite(nextNum)
    ? nextNum >= prevNum
    : nextStr >= (oldStr ?? prevRaw.value)
  prevRaw.value = nextStr

  const currentTokens = tokenize(nextStr)
  void nextTick(() => {
    syncStripSlots()
    const shouldAnimate = !props.instant && isMotionEnabled()
    const duration = props.overshoot ? 360 : 230
    const easing = props.overshoot
      ? 'cubic-bezier(0.25, 1.35, 0.45, 1)'
      : 'cubic-bezier(0.22, 1, 0.36, 1)'

    for (const token of currentTokens) {
      if (!token.isDigit) continue
      const slot = slots.get(token.key)
      if (!slot?.strip) continue
      if (slot.digit === token.digit && !slot.motion) continue

      let fromPos = slot.targetPos
      if (slot.motion) {
        const progress = getProgress(slot.motion)
        fromPos = slot.startPos + (slot.targetPos - slot.startPos) * progress
        slot.motion.cancel()
        slot.motion = null
      }

      const prevDigit = slot.digit
      const nextDigit = token.digit
      let targetPos = nextDigit

      if (rising && nextDigit < prevDigit && fromPos >= prevDigit - 0.5) {
        targetPos = 10
      } else if (!rising && nextDigit > prevDigit && prevDigit === 0 && fromPos < 1) {
        fromPos = 10
      }

      slot.digit = nextDigit

      if (!shouldAnimate || Math.abs(targetPos - fromPos) < 0.05) {
        const settled = targetPos === 10 ? 0 : targetPos
        slot.startPos = settled
        slot.targetPos = settled
        slot.strip.style.transform = `translate3d(0, ${-settled * ROW_HEIGHT_EM}em, 0)`
        continue
      }

      slot.startPos = fromPos
      slot.targetPos = targetPos
      slot.strip.style.transform = `translate3d(0, ${-(targetPos === 10 ? 0 : targetPos) * ROW_HEIGHT_EM}em, 0)`

      const anim = animateElement(
        slot.strip,
        [
          { transform: `translate3d(0, ${-fromPos * ROW_HEIGHT_EM}em, 0)` },
          { transform: `translate3d(0, ${-targetPos * ROW_HEIGHT_EM}em, 0)` },
        ],
        { duration, easing },
      )

      if (anim) {
        slot.motion = anim
        anim.onfinish = () => {
          if (slot.motion === anim) slot.motion = null
          if (slot.targetPos === 10 && slot.strip) {
            slot.startPos = 0
            slot.targetPos = 0
            slot.strip.style.transform = 'translate3d(0, 0em, 0)'
          }
        }
      }
    }
  })
})

onBeforeUnmount(() => {
  for (const slot of slots.values()) {
    slot.motion?.cancel()
  }
  slots.clear()
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.odometer {
  display: inline-flex;
  align-items: center;
  vertical-align: middle;
  .mixin-tabular-nums();
  line-height: 1.35em;
}

.digitViewport {
  display: inline-block;
  height: 1.35em;
  width: 0.62em;
  overflow: hidden;
  text-align: center;
  vertical-align: top;
  -webkit-mask-image: linear-gradient(to bottom, transparent 0%, #000 16%, #000 84%, transparent 100%);
  mask-image: linear-gradient(to bottom, transparent 0%, #000 16%, #000 84%, transparent 100%);
}

.digitStrip {
  display: flex;
  flex-direction: column;
  will-change: transform;
}

.digitCell {
  display: block;
  height: 1.35em;
  line-height: 1.35em;
  text-align: center;
}

.staticChar {
  display: inline-block;
  line-height: 1.35em;
  vertical-align: top;
  white-space: pre;
}
</style>
