<template>
  <div :class="$style.root" data-amll-apple-cover>
    <img
      v-if="staticCover"
      :class="$style.staticCover"
      :src="staticCover"
      alt=""
      decoding="async"
      @error="handleStaticCoverError"
    >
    <video
      ref="video"
      :class="[$style.motionCover, { [$style.visible]: motionVisible }]"
      :poster="staticCover"
      data-amll-apple-motion
      muted
      loop
      playsinline
      preload="metadata"
      aria-hidden="true"
      @loadeddata="handleVideoReady"
      @canplay="handleVideoCanPlay"
      @playing="handleVideoPlaying"
      @error="handleVideoError"
    />
  </div>
</template>

<script setup lang="ts">
import type Hls from 'hls.js'
import type { PropType } from 'vue'
import { onBeforeUnmount, onMounted, ref, watch } from '@common/utils/vueTools'
import { resolveAppleMusicArtwork } from '@renderer/core/music/appleMusicArtwork'
import { isWindowVisible, onWindowDeepSleep, onWindowSleep, onWindowWake } from '@renderer/core/windowLifecycle'
import type { CoverOverride } from '@renderer/utils/coverSettings'

interface Props {
  musicInfo: LX.Music.MusicInfo | LX.Download.ListItem | null
  fallbackSrc: string | null
  isPlaying: boolean
  coverOverride: CoverOverride | null
}

const props = defineProps({
  musicInfo: {
    type: Object as PropType<Exclude<Props['musicInfo'], null>>,
    default: null,
  },
  fallbackSrc: {
    type: String as PropType<string | null>,
    default: null,
  },
  isPlaying: {
    type: Boolean,
    required: true,
  },
  coverOverride: {
    type: Object as PropType<CoverOverride | null>,
    default: null,
  },
})
const staticCover = ref('')
const motionVisible = ref(false)
const motionReady = ref(false)
const video = ref<HTMLVideoElement | null>(null)
let hls: Hls | null = null
let currentMotionUrl: string | null = null
let loadId = 0
let artworkLookupTimer: ReturnType<typeof setTimeout> | null = null
let isReducedMotion = false
let isDisposingMedia = false

const getMusicKey = (musicInfo: Props['musicInfo']) => {
  if (!musicInfo) return ''
  const currentMusicInfo = 'progress' in musicInfo ? musicInfo.metadata.musicInfo : musicInfo
  return `${currentMusicInfo.source}:${currentMusicInfo.id}`
}

let hlsModulePromise: Promise<typeof Hls> | null = null
const loadHlsConstructor = async() => {
  hlsModulePromise ??= import(/* webpackChunkName: 'hls-vendor' */ 'hls.js').then(m => m.default)
  return hlsModulePromise
}

const disposeMedia = () => {
  isDisposingMedia = true
  if (hls) {
    try { hls.detachMedia() } catch {}
    hls.destroy()
    hls = null
  }

  const media = video.value
  if (media) {
    if (!media.paused) media.pause()
    if (media.hasAttribute('src') || media.currentSrc) {
      media.src = ''
      media.removeAttribute('src')
      media.load()
    }
  }
  motionReady.value = false
  motionVisible.value = false
  isDisposingMedia = false
}

const syncPlayback = () => {
  const media = video.value
  if (!media || !motionReady.value) return
  if (!props.isPlaying || !isWindowVisible.value) {
    media.pause()
    return
  }
  void media.play().catch(() => {
    // The static cover remains visible until the browser permits muted video playback.
  })
}

const disableMotion = () => {
  motionReady.value = false
  motionVisible.value = false
  disposeMedia()
}

const handleVideoCanPlay = () => {
  motionReady.value = true
  handleVideoReady()
  syncPlayback()
}

const handleVideoReady = () => {
  const media = video.value
  if (!media || media.readyState < HTMLMediaElement.HAVE_CURRENT_DATA) return
  // Keep the decoded first frame visible while paused. The video will start
  // moving only after syncPlayback observes active playback.
  motionVisible.value = true
}

const handleVideoPlaying = () => {
  motionVisible.value = true
}

const handleVideoError = () => {
  if (isDisposingMedia) return
  disableMotion()
}

const handleStaticCoverError = () => {
  if (staticCover.value == props.fallbackSrc) return
  staticCover.value = props.fallbackSrc ?? ''
}

const capHlsLevelTo720p = (instance: Hls) => {
  const levels = instance.levels
  if (!levels?.length) return
  const getLevelSize = (level: { height?: number, width?: number }) => Math.max(level.height ?? 0, level.width ?? 0)
  let capIdx = -1
  let smallestIdx = -1
  let smallestSize = Number.POSITIVE_INFINITY
  for (let index = 0; index < levels.length; index++) {
    const size = getLevelSize(levels[index])
    if (size <= 0) continue
    if (size <= 720) capIdx = index
    if (size < smallestSize) {
      smallestSize = size
      smallestIdx = index
    }
  }
  // If every rendition exceeds 720p, fall back to the smallest available one.
  if (capIdx < 0) capIdx = smallestIdx
  if (capIdx < 0) return
  instance.autoLevelCapping = capIdx
  if (instance.currentLevel > capIdx) instance.currentLevel = capIdx
  if (instance.nextLevel > capIdx) instance.nextLevel = capIdx
}

const attachMotionArtwork = async(url: string, currentLoadId: number) => {
  currentMotionUrl = url
  const media = video.value
  if (!media || currentLoadId != loadId || isReducedMotion) return

  const HlsCtor = await loadHlsConstructor().catch(() => null)
  if (!HlsCtor || currentLoadId != loadId || !video.value || isReducedMotion) return

  if (HlsCtor.isSupported()) {
    const instance = new HlsCtor({
      backBufferLength: 0,
      capLevelToPlayerSize: true,
      enableWorker: true,
      lowLatencyMode: false,
      maxBufferLength: 6,
      maxMaxBufferLength: 10,
      maxBufferSize: 6 * 1024 * 1024,
    })
    hls = instance
    instance.on(HlsCtor.Events.MANIFEST_PARSED, () => {
      if (currentLoadId != loadId || hls != instance) return
      capHlsLevelTo720p(instance)
      motionReady.value = true
      syncPlayback()
    })
    instance.on(HlsCtor.Events.ERROR, (_event, data) => {
      if (currentLoadId != loadId || hls != instance || !data.fatal) return
      disableMotion()
    })
    instance.loadSource(url)
    instance.attachMedia(video.value)
    return
  }

  if (video.value.canPlayType('application/vnd.apple.mpegurl') || video.value.canPlayType('application/x-mpegURL')) {
    video.value.src = url
    video.value.load()
  }
}

const refreshArtwork = () => {
  const currentLoadId = ++loadId
  if (artworkLookupTimer) {
    clearTimeout(artworkLookupTimer)
    artworkLookupTimer = null
  }
  currentMotionUrl = null
  disposeMedia()
  const fallbackSrc = props.fallbackSrc ?? null

  const coverOverride = props.coverOverride
  if (coverOverride) {
    staticCover.value = coverOverride.staticUrl ?? fallbackSrc ?? ''
    if (coverOverride.motionUrl) void attachMotionArtwork(coverOverride.motionUrl, currentLoadId)
    return
  }

  // The source cover is the synchronous default for every track. Do not let
  // Apple metadata lookup delay it or replace it with unrelated static art.
  staticCover.value = fallbackSrc ?? ''
  const currentMusicInfo = props.musicInfo
  if (!currentMusicInfo) return

  // Defer Apple Music motion lookup briefly so audio, static cover, and lyrics
  // finish switching cleanly first and rapid skips cancel stale lookups early.
  artworkLookupTimer = setTimeout(() => {
    artworkLookupTimer = null
    if (currentLoadId != loadId) return
    void (async() => {
      let artwork = null
      try {
        artwork = await resolveAppleMusicArtwork(currentMusicInfo)
      } catch (error) {
        console.warn('[AppleArtwork] Artwork resolution failed', error)
      }
      if (currentLoadId != loadId) return

      // Automatic lookup may only upgrade the source cover to motion artwork.
      // A static match remains a manual selection in the cover picker.
      if (artwork?.motionUrl) void attachMotionArtwork(artwork.motionUrl, currentLoadId)
    })()
  }, 180)
}

let removeWindowSleepListener: (() => void) | null = null
let removeWindowDeepSleepListener: (() => void) | null = null
let removeWindowWakeListener: (() => void) | null = null

onMounted(() => {
  isReducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false
  removeWindowSleepListener = onWindowSleep(() => {
    video.value?.pause()
    hls?.stopLoad()
  })
  removeWindowDeepSleepListener = onWindowDeepSleep(() => {
    if (hls != null || Boolean(video.value?.getAttribute('src'))) {
      disposeMedia()
    }
  })
  removeWindowWakeListener = onWindowWake(() => {
    if (!hls && currentMotionUrl && !isReducedMotion) {
      void attachMotionArtwork(currentMotionUrl, loadId)
      return
    }
    hls?.startLoad()
    syncPlayback()
  })
  refreshArtwork()
})

watch(() => [
  getMusicKey(props.musicInfo),
  props.fallbackSrc,
  props.coverOverride?.staticUrl,
  props.coverOverride?.motionUrl,
], refreshArtwork)
watch(() => props.isPlaying, syncPlayback)

onBeforeUnmount(() => {
  if (removeWindowSleepListener) {
    removeWindowSleepListener()
    removeWindowSleepListener = null
  }
  if (removeWindowDeepSleepListener) {
    removeWindowDeepSleepListener()
    removeWindowDeepSleepListener = null
  }
  if (removeWindowWakeListener) {
    removeWindowWakeListener()
    removeWindowWakeListener = null
  }
  loadId++
  if (artworkLookupTimer) {
    clearTimeout(artworkLookupTimer)
    artworkLookupTimer = null
  }
  currentMotionUrl = null
  motionReady.value = false
  staticCover.value = ''
  disposeMedia()
})
</script>

<style lang="less" module>
.root {
  position: relative;
  overflow: hidden;
  border-radius: inherit;
  background-color: rgba(0, 0, 0, .16);
}

.staticCover,
.motionCover {
  display: block;
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.motionCover {
  opacity: 0;
  transition: opacity .18s ease;

  &.visible {
    opacity: 1;
  }
}
</style>
