<template>
  <section :class="$style.panel">
    <header :class="$style.header">
      <button type="button" :class="$style.headerButton" :aria-label="$t('cover_picker__back')" @click="$emit('back')">
        <ChevronLeft :size="17" :stroke-width="2.1" aria-hidden="true" />
      </button>
      <div :class="$style.heading">
        <h2 :class="$style.title">{{ $t('cover_picker__title') }}</h2>
        <p :class="$style.current">{{ targetMusicInfo?.name || $t('lyric_source__no_song') }}<span v-if="targetMusicInfo?.singer">{{ targetMusicInfo.singer }}</span></p>
      </div>
      <button type="button" :class="$style.headerButton" :aria-label="$t('btn_close')" @click="$emit('close')">
        <X :size="16" :stroke-width="2.1" aria-hidden="true" />
      </button>
    </header>

    <div class="scroll" :class="$style.content">
      <section :class="$style.section">
        <header :class="$style.sectionHeader">
          <h3>{{ $t('cover_picker__motion') }}</h3>
          <span v-if="isSearching" :class="$style.loading">{{ $t('cover_picker__searching') }}</span>
        </header>
        <div :class="$style.grid">
          <button
            type="button"
            :class="[$style.card, $style.noMotion, { [$style.selected]: isNoMotionSelected }]"
            :aria-label="$t('cover_picker__no_motion')"
            @click="selectNoMotion"
          >
            <span :class="$style.emptyArtwork"><Ban :size="28" :stroke-width="1.7" aria-hidden="true" /></span>
            <span :class="$style.cardLabel">{{ $t('cover_picker__no_motion') }}</span>
            <span v-if="isNoMotionSelected" :class="$style.check" aria-hidden="true"><Check :size="12" :stroke-width="2.6" /></span>
          </button>
          <button
            v-for="cover in motionCovers"
            :key="cover.motionUrl"
            type="button"
            :class="[$style.card, { [$style.selected]: selectedOverride?.motionUrl == cover.motionUrl }]"
            :aria-label="`${cover.label} ${$t('cover_picker__motion')}`"
            @click="selectMotionCover(cover)"
          >
            <img :class="$style.artwork" :src="cover.staticUrl" alt="" decoding="async">
            <span :class="$style.motionBadge">{{ $t('cover_picker__motion') }}</span>
            <span :class="$style.cardLabel">{{ cover.label }}</span>
            <span v-if="selectedOverride?.motionUrl == cover.motionUrl" :class="$style.check" aria-hidden="true"><Check :size="12" :stroke-width="2.6" /></span>
          </button>
        </div>
        <p v-if="!isSearching && !motionCovers.length" :class="$style.empty">{{ $t('cover_picker__no_motion_found') }}</p>
      </section>

      <section :class="$style.section">
        <header :class="$style.sectionHeader"><h3>{{ $t('cover_picker__static') }}</h3></header>
        <div :class="$style.grid">
          <button
            type="button"
            :class="[$style.card, { [$style.selected]: isSourceStaticSelected }]"
            :aria-label="$t('cover_picker__source_cover')"
            @click="selectSourceCover"
          >
            <img v-if="sourceCover" :class="$style.artwork" :src="sourceCover" alt="" decoding="async">
            <span v-else :class="$style.emptyArtwork"><Disc3 :size="28" :stroke-width="1.7" aria-hidden="true" /></span>
            <span :class="$style.cardLabel">{{ $t('cover_picker__source_cover') }}</span>
            <span v-if="isSourceStaticSelected" :class="$style.check" aria-hidden="true"><Check :size="12" :stroke-width="2.6" /></span>
          </button>
          <button
            v-for="cover in staticCovers"
            :key="`${cover.provider}:${cover.staticUrl}`"
            type="button"
            :class="[$style.card, { [$style.selected]: selectedOverride?.staticUrl == cover.staticUrl && !selectedOverride?.motionUrl }]"
            :aria-label="cover.label"
            @click="selectStaticCover(cover)"
          >
            <img :class="$style.artwork" :src="cover.staticUrl" alt="" decoding="async">
            <span :class="$style.cardLabel">{{ cover.label }}</span>
            <span v-if="selectedOverride?.staticUrl == cover.staticUrl && !selectedOverride?.motionUrl" :class="$style.check" aria-hidden="true"><Check :size="12" :stroke-width="2.6" /></span>
          </button>
        </div>
        <p v-if="!isSearching && !staticCovers.length && !sourceCover" :class="$style.empty">{{ $t('cover_picker__no_static_found') }}</p>
      </section>
    </div>

    <footer :class="$style.footer">
      <base-btn min :disabled="!selectedOverride || !targetMusicInfo" @click="restoreAutomatic">{{ $t('cover_picker__restore_auto') }}</base-btn>
    </footer>
  </section>
</template>

<script>
import { computed, ref, watch } from '@common/utils/vueTools'
import { Ban, Check, ChevronLeft, Disc3, X } from '@lucide/vue'
import { getPicPath } from '@renderer/core/music'
import { resolveAppleMusicArtwork } from '@renderer/core/music/appleMusicArtwork'
import {
  findBestAutomaticLyricResult,
  getCachedLyricSourceGroups,
  getLyricQueryFromMusicInfo,
  getLyricSearchCacheKey,
  searchAllLyricProviders,
} from '@renderer/core/music/lyricProvider'
import { setMusicInfo } from '@renderer/store/player/action'
import { playMusicInfo } from '@renderer/store/player/state'
import {
  getCoverOverride,
  getOriginalCoverUrl,
  removeCoverOverride,
  saveCoverOverride,
} from '@renderer/utils/coverSettings'

const providerLabels = {
  amll: 'AMLL TTML DB',
  apple: 'Apple Music',
  tx: 'QQ Music',
  wy: 'NetEase Cloud Music',
  kg: 'Kugou Music',
  kw: 'Kuwo Music',
  mg: 'Migu Music',
}

const getPlayableMusicInfo = item => {
  if (!item) return null
  return 'progress' in item ? item.metadata.musicInfo : item
}

export default {
  components: {
    Ban,
    Check,
    ChevronLeft,
    Disc3,
    X,
  },
  emits: ['back', 'close'],
  setup() {
    const motionCovers = ref([])
    const staticCovers = ref([])
    const isSearching = ref(false)
    let searchId = 0

    const targetMusicInfo = computed(() => getPlayableMusicInfo(playMusicInfo.musicInfo))
    const sourceCover = computed(() => {
      const target = targetMusicInfo.value
      return target ? getOriginalCoverUrl(target) : null
    })
    const selectedOverride = computed(() => {
      const target = targetMusicInfo.value
      return target ? getCoverOverride(target) : null
    })
    const isNoMotionSelected = computed(() => Boolean(selectedOverride.value && !selectedOverride.value.motionUrl))
    const isSourceStaticSelected = computed(() => selectedOverride.value?.provider == 'source')

    const setCurrentCover = url => {
      setMusicInfo({ pic: url })
      window.app_event.picUpdated()
    }

    const addStaticCover = (covers, urls, cover) => {
      if (!cover?.staticUrl || urls.has(cover.staticUrl)) return
      urls.add(cover.staticUrl)
      covers.push(cover)
    }

    const getResultArtwork = async(result) => {
      if (!result?.musicInfo) return null
      if (result.musicInfo.meta.picUrl) return result.musicInfo.meta.picUrl
      try {
        return await getPicPath({ musicInfo: result.musicInfo })
      } catch {
        return null
      }
    }

    const searchCovers = async() => {
      const target = targetMusicInfo.value
      if (!target) {
        motionCovers.value = []
        staticCovers.value = []
        return
      }

      const currentSearchId = ++searchId
      const query = getLyricQueryFromMusicInfo(target)
      isSearching.value = true

      try {
        const cacheKey = getLyricSearchCacheKey(target)
        const cached = cacheKey ? getCachedLyricSourceGroups(cacheKey) : null
        const groupsPromise = cached?.length ? Promise.resolve(cached) : searchAllLyricProviders(query)
        const [groups, appleArtwork] = await Promise.all([
          groupsPromise,
          resolveAppleMusicArtwork(target).catch(() => null),
        ])
        if (currentSearchId != searchId) return

        const nextMotionCovers = []
        const nextStaticCovers = []
        const staticUrls = new Set(sourceCover.value ? [sourceCover.value] : [])
        if (appleArtwork?.staticUrl) {
          addStaticCover(nextStaticCovers, staticUrls, {
            staticUrl: appleArtwork.staticUrl,
            provider: 'apple',
            label: providerLabels.apple,
          })
          if (appleArtwork.motionUrl) {
            nextMotionCovers.push({
              staticUrl: appleArtwork.staticUrl,
              motionUrl: appleArtwork.motionUrl,
              provider: 'apple',
              label: providerLabels.apple,
            })
          }
        }

        const staticResults = await Promise.all(groups
          .filter(group => group.provider != 'apple')
          .map(async group => {
            const result = findBestAutomaticLyricResult(query, group.results)
            if (!result) return null
            const staticUrl = await getResultArtwork(result)
            return staticUrl ? {
              staticUrl,
              provider: group.provider,
              label: providerLabels[group.provider],
            } : null
          }))
        if (currentSearchId != searchId) return
        for (const cover of staticResults) addStaticCover(nextStaticCovers, staticUrls, cover)

        motionCovers.value = nextMotionCovers
        staticCovers.value = nextStaticCovers
      } finally {
        if (currentSearchId == searchId) isSearching.value = false
      }
    }

    const selectNoMotion = () => {
      const target = targetMusicInfo.value
      if (!target) return
      const currentOverride = getCoverOverride(target)
      const staticUrl = currentOverride?.staticUrl ?? null
      saveCoverOverride(target, {
        staticUrl,
        motionUrl: null,
        provider: currentOverride?.provider ?? 'source',
      })
      setCurrentCover(staticUrl ?? getOriginalCoverUrl(target))
    }

    const selectSourceCover = () => {
      const target = targetMusicInfo.value
      if (!target) return
      saveCoverOverride(target, {
        staticUrl: null,
        motionUrl: null,
        provider: 'source',
      })
      setCurrentCover(getOriginalCoverUrl(target))
    }

    const selectStaticCover = cover => {
      const target = targetMusicInfo.value
      if (!target) return
      saveCoverOverride(target, {
        staticUrl: cover.staticUrl,
        motionUrl: null,
        provider: cover.provider,
      })
      setCurrentCover(cover.staticUrl)
    }

    const selectMotionCover = cover => {
      const target = targetMusicInfo.value
      if (!target) return
      saveCoverOverride(target, {
        staticUrl: cover.staticUrl,
        motionUrl: cover.motionUrl,
        provider: cover.provider,
      })
      setCurrentCover(cover.staticUrl)
    }

    const restoreAutomatic = () => {
      const target = targetMusicInfo.value
      if (!target) return
      removeCoverOverride(target)
      setCurrentCover(getOriginalCoverUrl(target))
    }

    watch(() => targetMusicInfo.value ? `${targetMusicInfo.value.source}:${targetMusicInfo.value.id}` : '', () => {
      void searchCovers()
    }, { immediate: true })

    return {
      targetMusicInfo,
      sourceCover,
      motionCovers,
      staticCovers,
      isSearching,
      selectedOverride,
      isNoMotionSelected,
      isSourceStaticSelected,
      selectNoMotion,
      selectSourceCover,
      selectStaticCover,
      selectMotionCover,
      restoreAutomatic,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.panel {
  width: min(840px, calc(100vw - 32px));
  max-width: 100%;
  max-height: min(720px, calc(100vh - 48px));
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
}

.header {
  display: grid;
  grid-template-columns: 34px minmax(0, 1fr) 34px;
  align-items: center;
  gap: 10px;
  min-height: 62px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--color-list-header-border-bottom);
}

.headerButton {
  width: 30px;
  height: 30px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  svg { display: block; flex: none; }
  &:hover { background: var(--ym-raised); }
}

.heading { min-width: 0; text-align: center; }
.title { margin: 0; font-size: 18px; line-height: 1.25; }
.current {
  display: flex;
  justify-content: center;
  gap: 7px;
  margin: 4px 0 0;
  overflow: hidden;
  color: var(--color-font-label);
  font-size: 12px;
  white-space: nowrap;
  text-overflow: ellipsis;
}

.content {
  min-height: 220px;
  overflow: auto;
  padding: 20px;
}

.section + .section { margin-top: 28px; }
.sectionHeader {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 11px;

  h3 { margin: 0; font-size: 15px; }
}
.loading, .empty { color: var(--color-font-label); font-size: 12px; }
.empty { margin: 10px 0 0; }

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
  gap: 14px;
}

.card {
  position: relative;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
  padding: 0;
  border: 1.5px solid transparent;
  border-radius: 12px;
  background: var(--ym-surface);
  color: var(--color-font);
  cursor: pointer;
  text-align: left;
  transition: border-color @transition-fast, background-color @transition-fast;

  &:hover { background: var(--ym-raised); }
  &:focus-visible { outline: 2px solid var(--ym-ink); outline-offset: 2px; }
  &.selected { border-color: var(--ym-ink, var(--color-primary)); }
}

.artwork, .emptyArtwork {
  display: block;
  width: 100%;
  aspect-ratio: 1;
  object-fit: cover;
  background: var(--color-button-background);
}

.emptyArtwork {
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--color-font-label);

  svg { display: block; opacity: 0.6; }
}

.noMotion .emptyArtwork {
  background: var(--color-button-background-hover);
}

.cardLabel {
  display: block;
  min-height: 34px;
  padding: 7px 8px 8px;
  overflow: hidden;
  color: var(--color-font-label);
  font-size: 12px;
  line-height: 1.35;
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.motionBadge {
  position: absolute;
  top: 7px;
  left: 7px;
  padding: 3px 7px;
  border-radius: 999px;
  background: rgba(0, 0, 0, .68);
  color: #fff;
  font-size: 10.5px;
  font-weight: 600;
  line-height: 1;
}

.check {
  position: absolute;
  top: 7px;
  right: 7px;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  background: var(--ym-ink, #fff);
  color: var(--color-content-background, #101014);
}

.footer {
  display: flex;
  justify-content: flex-end;
  padding: 12px 20px 16px;
  border-top: 1px solid var(--color-list-header-border-bottom);
}

@media (max-width: 520px) {
  .panel { width: calc(100vw - 20px); max-height: calc(100vh - 20px); }
  .content { padding: 16px; }
  .grid { grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 11px; }
}
</style>
