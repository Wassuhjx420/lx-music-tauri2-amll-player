<template>
  <section v-if="isVisible" :class="$style.bentoRoot">
    <div :class="$style.greetingBar">
      <div :class="$style.greetingLeft">
        <p :class="$style.dateLine">{{ formattedDate }}</p>
        <h1 :class="$style.greetingTitle">{{ greetingText }}</h1>
      </div>

      <button
        type="button"
        :class="$style.collapseToggle"
        :aria-expanded="!isCollapsed"
        @click="toggleCollapsed"
      >
        <component :is="isCollapsed ? ChevronDown : ChevronUp" :size="14" :stroke-width="2" aria-hidden="true" />
        <span>{{ isCollapsed ? $t('discover__bento_expand') : $t('discover__bento_collapse') }}</span>
      </button>
    </div>

    <transition
      :enter-active-class="$style.bentoBodyEnterActive"
      :enter-from-class="$style.bentoBodyEnterFrom"
      :leave-active-class="$style.bentoBodyLeaveActive"
      :leave-to-class="$style.bentoBodyLeaveTo"
    >
      <div v-if="!isCollapsed" :class="$style.bentoBody">
        <div :class="$style.heroGrid">
          <div :class="$style.mixCard" @click="handlePlayMix">
            <div :class="$style.mixContent">
              <span :class="$style.eyebrow">{{ mixMeta.eyebrow }}</span>
              <h2 :class="$style.heroTitle">{{ $t('discover__daily_mix') }}</h2>
              <p :class="$style.heroSub">{{ mixMeta.subtitle }}</p>
              <div :class="$style.ctaRow">
                <button type="button" :class="$style.ctaPill" @click.stop="handlePlayMix">
                  <Play :size="15" :stroke-width="2.3" fill="currentColor" aria-hidden="true" />
                  <span>{{ $t('player__play') }}</span>
                </button>
              </div>
            </div>

            <div :class="$style.fannedCovers" aria-hidden="true">
              <div
                v-for="(cover, idx) in mixCovers"
                :key="`${idx}:${cover}`"
                :class="[$style.fannedItem, $style[`fan${idx}`]]"
              >
                <img v-if="cover" :src="cover" :class="$style.fannedImg" alt="" decoding="async">
                <div v-else :class="$style.fannedFallback">
                  <Disc3 :size="24" :stroke-width="1.6" />
                </div>
              </div>
            </div>
          </div>

          <div
            :class="$style.radioCard"
            :style="radioCardStyle"
          >
            <div v-if="radioCoverUrl" :class="$style.radioBackdrop" aria-hidden="true">
              <img :src="radioCoverUrl" :class="$style.radioCoverBg" alt="" decoding="async">
              <div :class="$style.radioWash" />
            </div>

            <div :class="$style.radioContent">
              <span :class="$style.eyebrowWithIcon">
                <AudioLines :size="13" :stroke-width="2.1" aria-hidden="true" />
                <span>{{ $t('discover__personal_radio') }}</span>
              </span>
              <h2 :class="$style.heroTitle">{{ radioDisplay.title }}</h2>
              <p :class="$style.heroSub">{{ radioDisplay.subtitle }}</p>

              <div :class="$style.ctaRow">
                <button type="button" :class="$style.ctaPill" @click="handleRadioPrimary">
                  <span :class="$style.ctaIconStage" aria-hidden="true">
                    <span :class="[$style.ctaIconSlot, { [$style.ctaIconVisible]: isRadioPlayingNow }]">
                      <Pause :size="15" :stroke-width="2.3" fill="currentColor" />
                    </span>
                    <span :class="[$style.ctaIconSlot, $style.ctaIconOptical, { [$style.ctaIconVisible]: !isRadioPlayingNow }]">
                      <Play :size="15" :stroke-width="2.3" fill="currentColor" />
                    </span>
                  </span>
                  <span>{{ isRadioPlayingNow ? $t('player__pause') : $t('player__play') }}</span>
                </button>
                <button
                  type="button"
                  :class="$style.circleNextBtn"
                  :aria-label="$t('player__next')"
                  @click="handleRadioNext"
                >
                  <SkipForward :size="16" :stroke-width="2.2" fill="currentColor" aria-hidden="true" />
                </button>
              </div>
            </div>
          </div>
        </div>

        <div v-if="quickCards.length" :class="$style.quickGrid">
          <div
            v-for="card in quickCards"
            :key="card.key"
            :class="$style.quickCard"
            @click="card.onOpen()"
          >
            <div :class="$style.quickThumb">
              <img v-if="card.img" :src="card.img" :class="$style.quickImg" alt="" decoding="async">
              <div v-else :class="$style.quickIconFallback">
                <Trophy :size="18" :stroke-width="2" aria-hidden="true" />
              </div>
            </div>
            <div :class="$style.quickText">
              <span :class="$style.quickTitle">{{ card.title }}</span>
              <span :class="$style.quickSub">{{ card.subtitle }}</span>
            </div>
            <button
              type="button"
              :class="$style.quickPlayBtn"
              :aria-label="$t('player__play')"
              @click.stop="card.onPlay()"
            >
              <Play :size="13" :stroke-width="2.3" fill="currentColor" :class="$style.playShift" aria-hidden="true" />
            </button>
          </div>
        </div>
      </div>
    </transition>
  </section>
</template>

<script setup lang="ts">
import type { PropType } from 'vue'
import {
  computed,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import {
  AudioLines,
  ChevronDown,
  ChevronUp,
  Disc3,
  Pause,
  Play,
  SkipForward,
  Trophy,
} from '@lucide/vue'
import { playList, playNext, togglePlay } from '@renderer/core/player/action'
import { sourceNames } from '@renderer/store'
import { getBoardsList, setBoard } from '@renderer/store/leaderboard/action'
import { boards } from '@renderer/store/leaderboard/state'
import { getListMusics } from '@renderer/store/list/action'
import { defaultList, loveList } from '@renderer/store/list/state'
import { isPlay, musicInfo } from '@renderer/store/player/state'
import { appSetting } from '@renderer/store/setting'
import type { ListInfoItem } from '@renderer/store/songList/state'
import { useCoverTone } from '@renderer/utils/coverTone'
import { resolveYmIsDark, ymColorScheme } from '@renderer/utils/ymTheme'
import { playSongListDetail as playLeaderboardDetail } from '@renderer/views/Leaderboard/action'
import { playSongListDetail as playPlaylistDetail } from '@renderer/views/songList/Detail/action'
import { useI18n } from '@root/lang'

const props = defineProps({
  source: {
    type: String as PropType<LX.OnlineSource>,
    required: true,
  },
  tagId: {
    type: String,
    required: true,
  },
  page: {
    type: Number,
    required: true,
  },
  featuredPlaylists: {
    type: Array as PropType<ListInfoItem[]>,
    required: true,
  },
})

const COLLAPSE_KEY = 'ym_discover_bento_collapsed'

const t = useI18n()
const router = useRouter()
const route = useRoute()

const readCollapsed = (): boolean => {
  try {
    return window.localStorage.getItem(COLLAPSE_KEY) === '1'
  } catch {
    return false
  }
}

const isCollapsed = ref(readCollapsed())
const loveTracks = ref<LX.Music.MusicInfo[]>([])
const defaultTracks = ref<LX.Music.MusicInfo[]>([])

const isVisible = computed(() => props.page === 1 && !props.tagId)

const toggleCollapsed = () => {
  isCollapsed.value = !isCollapsed.value
  try {
    window.localStorage.setItem(COLLAPSE_KEY, isCollapsed.value ? '1' : '0')
  } catch {
    // ignore storage write error
  }
}

const loadLocalLibraryLists = async() => {
  try {
    const [love, def] = await Promise.all([
      getListMusics(loveList.id),
      getListMusics(defaultList.id),
    ])
    loveTracks.value = [...love]
    defaultTracks.value = [...def]
  } catch {
    // ignore local list load error
  }
}

const handleMyListUpdate = (ids: string[]) => {
  if (ids.includes(loveList.id) || ids.includes(defaultList.id)) {
    void loadLocalLibraryLists()
  }
}

watch(
  () => props.source,
  async(nextSource) => {
    if (!nextSource || boards[nextSource]) return
    try {
      const board = await getBoardsList(nextSource)
      if (board) setBoard(board, nextSource)
    } catch {
      // ignore board prefetch failure
    }
  },
  { immediate: true },
)

onMounted(() => {
  void loadLocalLibraryLists()
  window.app_event.on('myListUpdate', handleMyListUpdate)
})

onBeforeUnmount(() => {
  window.app_event.off('myListUpdate', handleMyListUpdate)
})

const formattedDate = computed(() => {
  try {
    const lang = appSetting['common.langId'] ?? 'zh-cn'
    const locale = lang === 'en-us' ? 'en-US' : lang === 'zh-tw' ? 'zh-TW' : 'zh-CN'
    return new Intl.DateTimeFormat(locale, {
      weekday: 'long',
      month: 'long',
      day: 'numeric',
    }).format(new Date())
  } catch {
    return new Date().toLocaleDateString()
  }
})

const greetingText = computed(() => {
  const hour = new Date().getHours()
  if (hour >= 5 && hour < 12) return t('discover__greeting_morning')
  if (hour >= 12 && hour < 18) return t('discover__greeting_afternoon')
  return t('discover__greeting_evening')
})

const activeSourceList = computed(() => {
  if (loveTracks.value.length) return { id: loveList.id, name: t(loveList.name), tracks: loveTracks.value }
  if (defaultTracks.value.length) return { id: defaultList.id, name: t(defaultList.name), tracks: defaultTracks.value }
  return null
})

const mixMeta = computed(() => {
  const local = activeSourceList.value
  if (local?.tracks.length) {
    const lead = local.tracks[0]
    return {
      eyebrow: `${local.name} · ${local.tracks.length}`,
      subtitle: t('discover__mix_starting_with', { name: lead.name }),
    }
  }
  const firstFeatured = props.featuredPlaylists[0]
  if (firstFeatured) {
    return {
      eyebrow: sourceNames.value[props.source] || props.source.toUpperCase(),
      subtitle: firstFeatured.name,
    }
  }
  return {
    eyebrow: sourceNames.value[props.source] || props.source.toUpperCase(),
    subtitle: t('discover__mix_fallback'),
  }
})

const mixCovers = computed(() => {
  const urls: string[] = []
  const local = activeSourceList.value?.tracks ?? []
  for (const item of local) {
    const pic = item.meta?.picUrl?.trim()
    if (pic && !urls.includes(pic)) urls.push(pic)
    if (urls.length >= 3) break
  }
  for (const pl of props.featuredPlaylists) {
    if (urls.length >= 3) break
    if (pl.img && !urls.includes(pl.img)) urls.push(pl.img)
  }
  while (urls.length < 3) urls.push('')
  return urls.slice(0, 3)
})

const handlePlayMix = () => {
  const local = activeSourceList.value
  if (local?.tracks.length) {
    const randomIdx = Math.floor(Math.random() * local.tracks.length)
    playList(local.id, randomIdx)
    return
  }
  const firstFeatured = props.featuredPlaylists[0]
  if (firstFeatured) {
    void playPlaylistDetail(firstFeatured.id, firstFeatured.source)
  }
}

const radioFallbackTrack = computed(() => {
  const tracks = activeSourceList.value?.tracks ?? []
  return tracks.find(m => !!m.meta?.picUrl) ?? tracks[0] ?? null
})

const radioCoverUrl = computed(() => {
  if (musicInfo.id && musicInfo.pic) return musicInfo.pic
  if (radioFallbackTrack.value?.meta?.picUrl) return radioFallbackTrack.value.meta.picUrl
  return props.featuredPlaylists[0]?.img ?? ''
})

const { tone: radioTone } = useCoverTone(radioCoverUrl)

const radioCardStyle = computed<Record<string, string> | undefined>(() => {
  if (!radioCoverUrl.value) return undefined
  const dark = resolveYmIsDark(ymColorScheme.value)
  return {
    '--radio-glow': dark ? radioTone.value.deep : radioTone.value.deepLight,
    '--radio-bg-opacity': dark ? '0.45' : '0.26',
  }
})

const isRadioPlayingNow = computed(() => !!musicInfo.id && isPlay.value)

const radioDisplay = computed(() => {
  if (musicInfo.id) {
    return {
      title: musicInfo.name,
      subtitle: musicInfo.singer || musicInfo.album || t('discover__personal_radio'),
    }
  }
  if (radioFallbackTrack.value) {
    return {
      title: radioFallbackTrack.value.name,
      subtitle: radioFallbackTrack.value.singer,
    }
  }
  const firstFeatured = props.featuredPlaylists[0]
  if (firstFeatured) {
    return {
      title: firstFeatured.name,
      subtitle: firstFeatured.author || (sourceNames.value[firstFeatured.source] ?? firstFeatured.source),
    }
  }
  return {
    title: t('discover__personal_radio'),
    subtitle: t('discover__mix_fallback'),
  }
})

const handleRadioPrimary = () => {
  if (musicInfo.id) {
    togglePlay()
    return
  }
  const local = activeSourceList.value
  if (local?.tracks.length) {
    playList(local.id, 0)
    return
  }
  const firstFeatured = props.featuredPlaylists[0]
  if (firstFeatured) {
    void playPlaylistDetail(firstFeatured.id, firstFeatured.source)
  }
}

const handleRadioNext = () => {
  if (musicInfo.id) {
    void playNext()
    return
  }
  handlePlayMix()
}

const openPlaylistDetail = (item: ListInfoItem) => {
  void router.push({
    path: '/songList/detail',
    query: {
      source: item.source,
      id: item.id,
      name: item.name,
      picUrl: item.img,
      fromName: route.name as string,
    },
  })
}

const quickCards = computed(() => {
  const cards: Array<{
    key: string
    title: string
    subtitle: string
    img: string
    onOpen: () => void
    onPlay: () => void
  }> = []

  const sourceBoardList = boards[props.source]?.list ?? []
  const topBoard = sourceBoardList[0]
  if (topBoard) {
    const boardFullId = `${props.source}__${topBoard.id}`
    cards.push({
      key: `board:${boardFullId}`,
      title: topBoard.name,
      subtitle: `${t('leaderboard')} · ${sourceNames.value[props.source] ?? props.source}`,
      img: props.featuredPlaylists[2]?.img ?? '',
      onOpen: () => {
        void router.push({
          path: '/leaderboard',
          query: {
            source: props.source,
            boardId: boardFullId,
          },
        })
      },
      onPlay: () => {
        void playLeaderboardDetail(boardFullId)
      },
    })
  }

  for (let i = 0; i < 2; i++) {
    const item = props.featuredPlaylists[i]
    if (!item) continue
    cards.push({
      key: `pl:${item.source}:${item.id}`,
      title: item.name,
      subtitle: item.author || (item.play_count ? `${t('song_list')} · ${item.play_count}` : sourceNames.value[item.source] ?? item.source),
      img: item.img,
      onOpen: () => {
        openPlaylistDetail(item)
      },
      onPlay: () => {
        void playPlaylistDetail(item.id, item.source)
      },
    })
  }

  return cards.slice(0, 3)
})
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.bentoRoot {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 2px 0 22px;
}

.greetingBar {
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 16px;
}

.greetingLeft {
  min-width: 0;
}

.dateLine {
  margin: 0 0 4px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ym-faint);
}

.greetingTitle {
  margin: 0;
  font-size: clamp(26px, 2.8vw, 34px);
  line-height: 1.12;
  font-weight: 800;
  letter-spacing: -0.028em;
  color: var(--ym-ink);
}

.collapseToggle {
  flex: none;
  height: 30px;
  padding: 0 12px;
  border-radius: @radius-pill;
  border: none;
  background-color: var(--ym-glass-surface);
  color: var(--ym-muted);
  font-size: 12px;
  font-weight: 500;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  cursor: pointer;
  transition: background-color var(--motion-dur-quick) var(--motion-ease-out),
    color var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    background-color: var(--ym-glass-raised);
    color: var(--ym-ink);
  }
}

.bentoBody {
  display: flex;
  flex-direction: column;
  gap: 14px;
  transform-origin: top center;
}

.bentoBodyEnterActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out-cubic);
}

.bentoBodyLeaveActive {
  pointer-events: none;
  transition: opacity var(--motion-dur-micro) var(--motion-ease-exit);
}

.bentoBodyEnterFrom,
.bentoBodyLeaveTo {
  opacity: 0;
}

.heroGrid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px;
}

.mixCard,
.radioCard {
  position: relative;
  min-height: 174px;
  border-radius: 20px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  padding: 20px 22px;
  box-sizing: border-box;
  overflow: hidden;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
}

.mixCard {
  cursor: pointer;
  transition: background-color 160ms ease;

  &:hover {
    background-color: var(--ym-raised);
  }
}

.mixContent,
.radioContent {
  position: relative;
  z-index: 2;
  min-width: 0;
  flex: 1 1 auto;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.eyebrow,
.eyebrowWithIcon {
  font-size: 11.5px;
  font-weight: 600;
  color: var(--ym-muted);
  letter-spacing: 0.01em;
}

.eyebrowWithIcon {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--color-primary);
}

.heroTitle {
  margin: 0;
  font-size: 24px;
  line-height: 1.18;
  font-weight: 800;
  letter-spacing: -0.025em;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.heroSub {
  margin: 0;
  font-size: 13px;
  font-weight: 500;
  color: var(--ym-muted);
  .mixin-ellipsis-1();
}

.ctaRow {
  margin-top: 10px;
  display: flex;
  align-items: center;
  gap: 10px;
}

.ctaPill {
  height: 36px;
  padding: 0 18px;
  border-radius: @radius-pill;
  border: none;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  font-size: 13px;
  font-weight: 700;
  display: inline-flex;
  align-items: center;
  gap: 7px;
  cursor: pointer;
  box-shadow: 0 6px 16px rgba(0, 0, 0, 0.22);
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);

  &:hover {
    opacity: 0.92;
  }
}

.collapseToggle,
.ctaPill {
  svg {
    will-change: transform;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
    transition: transform var(--motion-dur-micro) var(--motion-ease-press);
  }

  &:active svg {
    transform: translate3d(0, 0, 0) scale3d(0.9, 0.9, 1);
  }
}

.ctaIconStage {
  position: relative;
  width: 15px;
  height: 15px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.ctaIconSlot {
  position: absolute;
  inset: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  opacity: 0;
  transform: translate3d(0, 0, 0) scale3d(0.01, 0.01, 1);
  will-change: transform, opacity;
  .mixin-motion-crisp();
  transition:
    opacity 180ms cubic-bezier(0.4, 0, 0.2, 1),
    transform 180ms cubic-bezier(0.4, 0, 0.2, 1);

  svg {
    display: block;
  }

  &.ctaIconVisible {
    opacity: 1;
    transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  }
}

.ctaIconOptical {
  left: 1px;
  right: -1px;
}

.circleNextBtn {
  width: 36px;
  height: 36px;
  border-radius: @radius-pill;
  border: none;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition: background-color 140ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:hover {
    background-color: var(--ym-hover);
  }

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, var(--motion-ease-press-down);
  }
}

.fannedCovers {
  position: relative;
  flex: none;
  width: 178px;
  height: 120px;
  z-index: 1;
  isolation: isolate;
  transform: translateZ(0);
}

.fannedItem {
  position: absolute;
  width: 96px;
  height: 96px;
  border-radius: 11px;
  overflow: hidden;
  background-color: var(--ym-raised);
  box-shadow: 0 12px 26px rgba(0, 0, 0, 0.34);
  will-change: transform;
  .mixin-motion-crisp();
  transition: transform @spring-smooth;

  &.fan0 {
    left: 6px;
    top: 16px;
    transform: translate3d(0, 0, 0) rotate(-8deg);
    z-index: 1;
  }

  &.fan1 {
    left: 42px;
    top: 8px;
    transform: translate3d(0, 0, 0) rotate(-1deg);
    z-index: 2;
  }

  &.fan2 {
    left: 78px;
    top: 14px;
    transform: translate3d(0, 0, 0) rotate(7deg);
    z-index: 3;
  }
}

.mixCard:hover {
  .fan0 {
    transform: translate3d(-4px, 0, 0) rotate(-11deg);
  }

  .fan2 {
    transform: translate3d(4px, 0, 0) rotate(10deg);
  }
}

.fannedImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.fannedFallback {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--ym-faint);
}

.radioCard {
  background-color: var(--ym-surface);
  background-image: radial-gradient(
    ellipse 74% 120% at 88% 50%,
    var(--radio-glow, rgba(164, 128, 226, 0.28)) 0%,
    var(--ym-surface) 72%
  );
  background-origin: border-box;
  background-clip: padding-box;
  background-repeat: no-repeat;
}

.radioBackdrop {
  position: absolute;
  top: 0;
  right: 0;
  bottom: 0;
  width: 62%;
  pointer-events: none;
  z-index: 0;
  opacity: var(--radio-bg-opacity, 0.45);
  -webkit-mask-image: linear-gradient(to left, rgba(0, 0, 0, 0.92) 15%, rgba(0, 0, 0, 0) 100%);
  mask-image: linear-gradient(to left, rgba(0, 0, 0, 0.92) 15%, rgba(0, 0, 0, 0) 100%);
}

.radioCoverBg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.radioWash {
  position: absolute;
  inset: 0;
  background: linear-gradient(110deg, var(--ym-surface) 0%, transparent 72%);
}

.quickGrid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 12px;
}

.quickCard {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 12px;
  border-radius: 16px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  cursor: pointer;
  transition: background-color 140ms ease;

  &:hover {
    background-color: var(--ym-raised);

    .quickImg {
      transform: translate3d(0, 0, 0) scale3d(1.06, 1.06, 1);
    }

    .quickPlayBtn {
      background-color: var(--ym-cta-bg);
      color: var(--ym-cta-ink);
    }
  }
}

.quickThumb {
  flex: none;
  width: 44px;
  height: 44px;
  border-radius: 10px;
  overflow: hidden;
  isolation: isolate;
  transform: translateZ(0);
  background-color: var(--ym-raised);
}

.quickImg {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  backface-visibility: hidden;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition: transform var(--motion-dur-fast) var(--motion-ease-out);
}

.quickIconFallback {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--color-primary);
  background: linear-gradient(135deg, var(--ym-raised) 0%, var(--ym-glass-surface) 100%);
}

.quickText {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.quickTitle {
  font-size: 13.5px;
  font-weight: 700;
  color: var(--ym-ink);
  .mixin-ellipsis-1();
}

.quickSub {
  font-size: 11.5px;
  color: var(--ym-faint);
  .mixin-ellipsis-1();
}

.quickPlayBtn {
  flex: none;
  width: 30px;
  height: 30px;
  border-radius: @radius-pill;
  border: none;
  background-color: var(--ym-glass-raised);
  color: var(--ym-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  will-change: transform;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  .mixin-motion-crisp();
  transition: background-color 140ms ease, color 140ms ease,
    transform var(--motion-dur-press) var(--motion-spring-30);

  &:active:not([disabled]) {
    transform: translate3d(0, 0, 0) scale3d(0.92, 0.92, 1);
    transition-timing-function: ease, ease, var(--motion-ease-press-down);
  }
}

.playShift {
  transform: translateX(1px);
}

:global(:root.disableAnimation) .collapseToggle svg,
:global(:root.disableAnimation) .collapseToggle:active svg,
:global(:root.disableAnimation) .ctaPill svg,
:global(:root.disableAnimation) .ctaPill:active svg {
  will-change: auto;
  transform: none;
  transition: none;
}

:global(:root.disableAnimation) .ctaIconSlot {
  transition: none;
}

@media (prefers-reduced-motion: reduce) {
  .collapseToggle svg,
  .collapseToggle:active svg,
  .ctaPill svg,
  .ctaPill:active svg {
    will-change: auto;
    transform: none;
    transition: none;
  }

  .ctaIconSlot {
    transition: none;
  }
}

@media (max-width: 920px) {
  .heroGrid {
    grid-template-columns: 1fr;
  }

  .quickGrid {
    grid-template-columns: 1fr;
  }
}
</style>
