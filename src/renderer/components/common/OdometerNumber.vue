<template>
  <span ref="odometerRef" :class="$style.odometer">
    <template v-for="token in tokens" :key="token.key">
      <span
        v-if="token.isDigit"
        :class="[$style.digitViewport, { [$style.rolling]: activeRolls.has(token.key) }]"
      >
        <span
          v-if="activeRolls.has(token.key)"
          :data-odo-out="token.key"
          :class="$style.digitOutgoing"
          aria-hidden="true"
        >
          {{ activeRolls.get(token.key)?.prev }}
        </span>
        <span
          :data-odo-in="token.key"
          :class="$style.digitCurrent"
        >
          {{ token.digit }}
        </span>
      </span>
      <span v-else :class="$style.staticChar">{{ token.char }}</span>
    </template>
  </span>
</template>

<script setup lang="ts">
/**
 * Zero-drift WAAPI odometer digit roller.
 * Resting digits stay as plain untransformed inline-flex faces (no 11-row em-accumulation
 * or permanent will-change compositor layer), so settled digits share the exact baseline
 * with static characters across every DPI and font-size scaling factor.
 */
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from '@common/utils/vueTools'
import { animateElement, isMotionEnabled } from '@renderer/utils/springMotion'

interface Token {
  key: string
  isDigit: boolean
  char: string
  digit: number
}

interface RollEntry {
  prev: number
  seq: number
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
const activeRolls = reactive(new Map<string, RollEntry>())
const activeAnimations = new Map<string, Animation[]>()
const prevRaw = ref(String(props.value))
let rollSeq = 0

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

const cancelSlotAnimations = (key: string) => {
  const anims = activeAnimations.get(key)
  if (anims) {
    for (const anim of anims) {
      anim.onfinish = null
      anim.oncancel = null
      anim.cancel()
    }
    activeAnimations.delete(key)
  }
  activeRolls.delete(key)
}

const cancelAllAnimations = () => {
  for (const key of Array.from(activeAnimations.keys())) {
    cancelSlotAnimations(key)
  }
  activeRolls.clear()
}

watch(() => props.instant, (instant) => {
  if (instant) cancelAllAnimations()
})

watch(() => String(props.value), (nextStr, oldStr) => {
  const prevStr = oldStr ?? prevRaw.value
  prevRaw.value = nextStr

  const shouldAnimate = !props.instant && isMotionEnabled()
  if (!shouldAnimate) {
    cancelAllAnimations()
    return
  }

  const prevTokens = tokenize(prevStr)
  const nextTokens = tokenize(nextStr)
  const prevDigitMap = new Map<string, number>()
  for (const t of prevTokens) {
    if (t.isDigit) prevDigitMap.set(t.key, t.digit)
  }

  const prevNum = parseSortableNumber(prevStr)
  const nextNum = parseSortableNumber(nextStr)
  const rising = Number.isFinite(prevNum) && Number.isFinite(nextNum)
    ? nextNum >= prevNum
    : nextStr >= prevStr

  const changed: Array<{ key: string, prev: number, seq: number }> = []
  const nextKeys = new Set<string>()

  for (const token of nextTokens) {
    if (!token.isDigit) continue
    nextKeys.add(token.key)
    const prevDigit = prevDigitMap.get(token.key)
    if (prevDigit == null || prevDigit === token.digit) continue
    cancelSlotAnimations(token.key)
    const seq = ++rollSeq
    activeRolls.set(token.key, { prev: prevDigit, seq })
    changed.push({ key: token.key, prev: prevDigit, seq })
  }

  for (const key of Array.from(activeRolls.keys())) {
    if (!nextKeys.has(key)) cancelSlotAnimations(key)
  }

  if (!changed.length) return

  const duration = props.overshoot ? 320 : 210
  const easing = props.overshoot
    ? 'cubic-bezier(0.25, 1.28, 0.45, 1)'
    : 'cubic-bezier(0.22, 1, 0.36, 1)'
  const enterFrom = rising ? '100%' : '-100%'
  const leaveTo = rising ? '-100%' : '100%'

  void nextTick(() => {
    const rootEl = odometerRef.value
    if (!rootEl) {
      cancelAllAnimations()
      return
    }

    for (const item of changed) {
      const currentEntry = activeRolls.get(item.key)
      if (!currentEntry || currentEntry.seq !== item.seq) continue

      const inEl = rootEl.querySelector<HTMLElement>(`[data-odo-in="${item.key}"]`)
      const outEl = rootEl.querySelector<HTMLElement>(`[data-odo-out="${item.key}"]`)
      if (!inEl || !outEl) {
        activeRolls.delete(item.key)
        continue
      }

      const animIn = animateElement(
        inEl,
        [
          { transform: `translate3d(0, ${enterFrom}, 0)`, opacity: 0.15 },
          { transform: 'translate3d(0, 0%, 0)', opacity: 1 },
        ],
        { duration, easing },
      )
      const animOut = animateElement(
        outEl,
        [
          { transform: 'translate3d(0, 0%, 0)', opacity: 1 },
          { transform: `translate3d(0, ${leaveTo}, 0)`, opacity: 0 },
        ],
        { duration, easing },
      )

      if (!animIn || !animOut) {
        animIn?.cancel()
        animOut?.cancel()
        activeRolls.delete(item.key)
        continue
      }

      activeAnimations.set(item.key, [animIn, animOut])
      const finish = () => {
        if (activeRolls.get(item.key)?.seq === item.seq) {
          activeRolls.delete(item.key)
          activeAnimations.delete(item.key)
        }
      }
      animIn.onfinish = finish
      animIn.oncancel = finish
    }
  })
})

onBeforeUnmount(() => {
  cancelAllAnimations()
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
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 1.35em;
  width: 0.62em;
  overflow: hidden;
  text-align: center;
}

.rolling {
  -webkit-mask-image: linear-gradient(to bottom, transparent 0%, #000 12%, #000 88%, transparent 100%);
  mask-image: linear-gradient(to bottom, transparent 0%, #000 12%, #000 88%, transparent 100%);
}

.digitCurrent,
.digitOutgoing {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 100%;
  height: 100%;
  line-height: 1;
}

.digitOutgoing {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.staticChar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 1.35em;
  line-height: 1;
  white-space: pre;
}
</style>
