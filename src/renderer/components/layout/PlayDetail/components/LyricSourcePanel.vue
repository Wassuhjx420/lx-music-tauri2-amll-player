<template>
  <section :class="$style.panel">
    <header :class="$style.header">
      <div>
        <h2 :class="$style.title">{{ $t('lyric_source__title') }}</h2>
        <p :class="$style.current">
          <span>{{ targetMusicInfo?.name || $t('lyric_source__no_song') }}</span>
          <span v-if="targetMusicInfo?.singer">{{ targetMusicInfo.singer }}</span>
          <span :class="[$style.provider, { [$style.override]: musicInfo.isLyricOverride }]">{{ currentProviderText }}</span>
        </p>
      </div>
      <div :class="$style.headerActions">
        <button type="button" :class="$style.close" :aria-label="$t('cover_picker__title')" @click="$emit('open-cover')">
          <ImageIcon :size="16" :stroke-width="2" aria-hidden="true" />
        </button>
        <button type="button" :class="$style.close" :aria-label="$t('btn_close')" @click="$emit('close')">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </div>
    </header>

    <div :class="$style.controls">
      <label :class="$style.field">
        <span>{{ $t('lyric_source__song_name') }}</span>
        <base-input :model-value="queryName" @update:model-value="queryName = $event" @submit="handleManualSearch" />
      </label>
      <label :class="$style.field">
        <span>{{ $t('lyric_source__artist') }}</span>
        <base-input :model-value="querySinger" @update:model-value="querySinger = $event" @submit="handleManualSearch" />
      </label>
      <div :class="[$style.actions, $style.searchActions]">
        <base-btn min :disabled="isSearching || !targetMusicInfo" @click="handleManualSearch">{{ isSearching ? $t('lyric_source__searching') : $t('lyric_source__search') }}</base-btn>
        <base-btn min :disabled="isSaving || !targetMusicInfo" @click="importLyric">{{ $t('lyric_source__import') }}</base-btn>
        <base-btn min :disabled="isSaving || !musicInfo.isLyricOverride || !targetMusicInfo" @click="restoreAutomatic">{{ $t('lyric_source__restore_auto') }}</base-btn>
        <base-btn min :class="[$style.autoMatchBtn, { [$style.autoMatchBtnActive]: isAutoMatchTranslation }]" @click="toggleAutoMatchTranslation">{{ isAutoMatchTranslation ? $t('lyric_source__auto_match_translation_on') : $t('lyric_source__auto_match_translation_off') }}</base-btn>
      </div>
      <div :class="$style.mapping">
        <label :class="$style.field">
          <span>{{ $t('lyric_source__artist_mapping') }}</span>
          <base-input :model-value="artistMapping" @update:model-value="artistMapping = $event" />
        </label>
        <base-btn min :disabled="!targetMusicInfo" @click="saveArtistMapping">{{ $t('btn_save') }}</base-btn>
      </div>
    </div>

    <p v-if="message" :class="[$style.message, { [$style.error]: messageType == 'error' }]">{{ message }}</p>

    <div :class="['scroll', $style.results]">
      <div v-if="isSearching" :class="$style.searchingBar">
        <span :class="$style.searchingText">{{ $t('lyric_source__searching') }}</span>
      </div>

      <template v-if="validGroups.length">
        <section v-for="group in validGroups" :key="group.provider" :class="$style.group">
          <header :class="$style.groupHeader">
            <h3>{{ group.label }}</h3>
            <span :class="$style.groupCount">{{ group.results.length }}</span>
          </header>
          <div :class="$style.resultList">
            <div v-for="result in group.results" :key="`${result.provider}:${result.id}`" :class="[$style.result, { [$style.selected]: selectedKey == `${result.provider}:${result.id}` }]">
              <div :class="$style.resultMeta">
                <strong>{{ result.name }}</strong>
                <span>{{ result.singer || '-' }}</span>
                <span v-if="result.album">{{ result.album }}</span>
                <span v-if="result.duration">{{ formatDuration(result.duration) }}</span>
              </div>
              <base-btn min :disabled="isSaving || !targetMusicInfo" @click="selectResult(result)">
                {{ (isSaving && selectedKey == `${result.provider}:${result.id}`) ? $t('loading') : $t('lyric_source__use') }}
              </base-btn>
            </div>
          </div>
        </section>
      </template>

      <p v-else-if="!isSearching && searched" :class="$style.empty">{{ $t('lyric_source__no_results') }}</p>
    </div>
  </section>
</template>

<script>
import { computed, ref, watch, onBeforeUnmount } from '@common/utils/vueTools'
import { Image as ImageIcon, X } from '@lucide/vue'
import { formatPlayTime } from '@common/utils/common'
import { getLyricInfo } from '@renderer/core/music'
import { buildLyricInfo } from '@renderer/core/music/utils'
import {
  getLyricFromSearchResult,
  getLyricQueryFromMusicInfo,
  parseImportedLyric,
  searchAllLyricProvidersStream,
  getCachedLyricSourceGroups,
  setCachedLyricSourceGroups,
  clearLyricSourceSearchCache,
  getLyricSearchCacheKey,
  getInFlightLyricSourcePromise,
  addLyricSourceListener,
  lyricProviderPriority,
  hasAnyLyric,
  hasLyricTranslation,
  hasBorrowedTtmlTranslation,
  stripBorrowedTranslationFromTtml,
  extractTlyricFromEmbeddedTtml,
  findBestAutomaticLyricResult,
  borrowTranslationFromLyric,
} from '@renderer/core/music/lyricProvider'
import { setMusicInfo } from '@renderer/store/player/action'
import { musicInfo, playMusicInfo } from '@renderer/store/player/state'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { removeLyricEdited, saveLyricEdited, showSelectDialog } from '@renderer/utils/ipc'
import {
  getLyricArtistMapping,
  getLyricArtistMappingKey,
  getLyricArtistMappings,
} from '@renderer/utils/lyricSettings'

const getPlayableMusicInfo = item => {
  if (!item) return null
  return 'progress' in item ? item.metadata.musicInfo : item
}

export default {
  components: {
    ImageIcon,
    X,
  },
  emits: ['close', 'open-cover'],
  setup() {
    const queryName = ref('')
    const querySinger = ref('')
    const artistMapping = ref('')
    const groups = ref([])
    const searched = ref(false)
    const isSearching = ref(false)
    const isSaving = ref(false)
    const selectedKey = ref('')
    const message = ref('')
    const messageType = ref('info')

    const borrowTranslationFromGroups = async(baseLyric, excludeProvider) => {
      if (!appSetting['lyric.autoMatchTranslation'] || !baseLyric || hasLyricTranslation(baseLyric)) return baseLyric
      const currentQuery = createSearchQuery()
      for (const pId of ['amll', 'apple', 'tx', 'wy', 'kg', 'kw', 'mg']) {
        if (pId === excludeProvider) continue
        let otherGroup = null
        for (const g of groups.value) {
          if (g.provider === pId) {
            otherGroup = g
            break
          }
        }
        const candidate = currentQuery && otherGroup?.results?.length
          ? findBestAutomaticLyricResult(currentQuery, otherGroup.results)
          : null
        if (!candidate) continue
        try {
          const otherLyric = await getLyricFromSearchResult(candidate)
          const borrowed = borrowTranslationFromLyric(baseLyric, otherLyric)
          if (borrowed) return borrowed.lyric
        } catch {}
      }
      return baseLyric
    }

    const findCurrentManualResult = () => {
      if (selectedKey.value) {
        for (const group of groups.value) {
          for (const item of group.results || []) {
            if (`${item.provider}:${item.id}` === selectedKey.value) return item
          }
        }
      }
      const provider = musicInfo.lyricProvider
      if (!provider) return null
      let providerGroup = null
      for (const g of groups.value) {
        if (g.provider === provider) {
          providerGroup = g
          break
        }
      }
      const currentQuery = createSearchQuery()
      if (!currentQuery || !providerGroup?.results?.length) return null
      return findBestAutomaticLyricResult(currentQuery, providerGroup.results)
    }

    const isAutoMatchTranslation = computed(() => appSetting['lyric.autoMatchTranslation'])
    const toggleAutoMatchTranslation = async() => {
      const next = !appSetting['lyric.autoMatchTranslation']
      updateSetting({ 'lyric.autoMatchTranslation': next })
      const item = playMusicInfo.musicInfo
      const target = targetMusicInfo.value
      if (!item || !target) return

      if (!musicInfo.isLyricOverride) {
        try {
          const lyricInfo = await getLyricInfo({ musicInfo: item, isRefresh: true })
          if (target.id === targetMusicInfo.value?.id) {
            applyLyricInfo(lyricInfo, false)
          }
        } catch {}
        return
      }

      // Manual override: handle toggling off/on immediately without losing the chosen source.
      const provider = musicInfo.lyricProvider
      if (!next) {
        if (musicInfo.ttml && hasBorrowedTtmlTranslation(musicInfo.ttml)) {
          const cleanedTtml = stripBorrowedTranslationFromTtml(musicInfo.ttml)
          const remainingTlyric = extractTlyricFromEmbeddedTtml(cleanedTtml) || null
          await saveOverride(target, {
            lyric: musicInfo.lrc ?? '',
            tlyric: remainingTlyric,
            rlyric: musicInfo.rlrc ?? null,
            lxlyric: musicInfo.lxlrc ?? null,
            ttml: cleanedTtml,
          }, provider)
          return
        }
        // Legacy manual override saved before borrowed tagging: re-fetch the manual provider cleanly.
        const matchedResult = findCurrentManualResult()
        if (matchedResult) {
          isSaving.value = true
          try {
            const freshLyric = await getLyricFromSearchResult(matchedResult)
            if (target.id === targetMusicInfo.value?.id && freshLyric && hasAnyLyric(freshLyric)) {
              await saveOverride(target, freshLyric, matchedResult.provider)
            }
          } catch {} finally {
            isSaving.value = false
          }
        }
      } else {
        const currentLyric = {
          lyric: musicInfo.lrc ?? '',
          tlyric: musicInfo.tlrc ?? null,
          rlyric: musicInfo.rlrc ?? null,
          lxlyric: musicInfo.lxlrc ?? null,
          ttml: musicInfo.ttml ?? null,
          provider,
        }
        if (!hasLyricTranslation(currentLyric)) {
          isSaving.value = true
          try {
            const enriched = await borrowTranslationFromGroups(currentLyric, provider)
            if (target.id === targetMusicInfo.value?.id && hasLyricTranslation(enriched)) {
              await saveOverride(target, enriched, provider)
            }
          } catch {} finally {
            isSaving.value = false
          }
        }
      }
    }

    const targetMusicInfo = computed(() => getPlayableMusicInfo(playMusicInfo.musicInfo))
    const validGroups = computed(() => groups.value.filter(g => g.results && g.results.length > 0))

    const currentProviderText = computed(() => {
      const provider = musicInfo.lyricProvider
      if (!provider) return window.i18n.t('lyric_source__no_source')
      const label = {
        local: 'Local',
        amll: 'AMLL TTML DB',
        apple: 'Apple Music',
        tx: 'QQ Music',
        wy: 'NetEase Cloud Music',
        kg: 'Kugou Music',
        kw: 'Kuwo Music',
        mg: 'Migu Music',
        legacy: 'Legacy cache',
      }[provider] || provider
      return musicInfo.isLyricOverride ? `${label} (${window.i18n.t('lyric_source__manual')})` : label
    })

    const upsertGroup = (group) => {
      if (!group.results || group.results.length === 0) return
      const idx = groups.value.findIndex(g => g.provider === group.provider)
      if (idx >= 0) {
        groups.value[idx] = group
      } else {
        groups.value.push(group)
        groups.value.sort((a, b) => {
          const ia = lyricProviderPriority.indexOf(a.provider)
          const ib = lyricProviderPriority.indexOf(b.provider)
          return (ia >= 0 ? ia : 999) - (ib >= 0 ? ib : 999)
        })
      }
    }

    const createSearchQuery = () => {
      const target = targetMusicInfo.value
      if (!target) return null
      return {
        ...getLyricQueryFromMusicInfo(target),
        name: queryName.value.trim(),
        singer: querySinger.value.trim(),
        appleSinger: artistMapping.value.trim() || querySinger.value.trim(),
      }
    }

    let activeUnsubscribe = null

    const loadLyrics = async(force = false) => {
      if (activeUnsubscribe) {
        activeUnsubscribe()
        activeUnsubscribe = null
      }

      const target = targetMusicInfo.value
      if (!target) return
      const query = createSearchQuery()
      if (!query?.name) return

      const isDefaultQuery = query.name === target.name && query.singer === target.singer
      const cacheKey = isDefaultQuery ? getLyricSearchCacheKey(target) : null

      message.value = ''

      if (!force && cacheKey) {
        const cached = getCachedLyricSourceGroups(cacheKey)
        const inFlight = getInFlightLyricSourcePromise(cacheKey)

        if (cached && !inFlight) {
          groups.value = [...cached]
          searched.value = true
          isSearching.value = false
          return
        }

        if (inFlight) {
          if (cached?.length) {
            groups.value = [...cached]
          } else {
            groups.value = []
          }
          isSearching.value = true
          searched.value = false

          activeUnsubscribe = addLyricSourceListener(cacheKey, (group) => {
            if (targetMusicInfo.value?.id !== target.id) return
            upsertGroup(group)
          })

          try {
            const finalGroups = await inFlight
            if (targetMusicInfo.value?.id !== target.id) return
            groups.value = [...finalGroups]
            searched.value = true
          } catch {
            searched.value = true
          } finally {
            if (targetMusicInfo.value?.id === target.id) {
              isSearching.value = false
            }
            if (activeUnsubscribe) {
              activeUnsubscribe()
              activeUnsubscribe = null
            }
          }
          return
        }
      }

      // No in-flight prefetch or force search
      isSearching.value = true
      message.value = ''
      groups.value = []
      searched.value = false

      const currentTargetId = target.id
      try {
        await searchAllLyricProvidersStream(query, (group) => {
          if (targetMusicInfo.value?.id !== currentTargetId) return
          upsertGroup(group)
        })
        if (targetMusicInfo.value?.id !== currentTargetId) return
        searched.value = true
        if (cacheKey) {
          setCachedLyricSourceGroups(cacheKey, groups.value.filter(g => g.results && g.results.length > 0))
        }
      } catch (error) {
        if (targetMusicInfo.value?.id === currentTargetId) {
          messageType.value = 'error'
          message.value = error instanceof Error ? error.message : window.i18n.t('lyric_source__search_failed')
        }
      } finally {
        if (targetMusicInfo.value?.id === currentTargetId) {
          isSearching.value = false
        }
      }
    }

    const resetForCurrentSong = () => {
      const target = targetMusicInfo.value
      queryName.value = target?.name ?? ''
      querySinger.value = target?.singer ?? ''
      artistMapping.value = target ? getLyricArtistMapping(target) : ''
      groups.value = []
      searched.value = false
      selectedKey.value = ''
      message.value = ''
      if (target) {
        void loadLyrics()
      }
    }

    watch(() => targetMusicInfo.value?.id, resetForCurrentSong, { immediate: true })

    onBeforeUnmount(() => {
      if (activeUnsubscribe) {
        activeUnsubscribe()
        activeUnsubscribe = null
      }
      groups.value = []
      clearLyricSourceSearchCache()
    })

    const handleManualSearch = () => {
      void loadLyrics(true)
    }

    const applyLyricInfo = (lyricInfo, isOverride) => {
      const rawlrcInfo = lyricInfo.rawlrcInfo
      const overrideFlag = lyricInfo.isOverride ?? isOverride
      setMusicInfo({
        lrc: lyricInfo.lyric ?? null,
        tlrc: lyricInfo.tlyric ?? null,
        rlrc: lyricInfo.rlyric ?? null,
        lxlrc: lyricInfo.lxlyric ?? null,
        ttml: lyricInfo.ttml ?? null,
        rawlrc: overrideFlag ? (rawlrcInfo?.lyric || musicInfo.rawlrc) : null,
        lyricProvider: lyricInfo.provider ?? null,
        isLyricOverride: overrideFlag,
      })
      window.app_event.lyricUpdated()
    }

    const saveOverride = async(target, lyricInfo, provider) => {
      if (!target || target.id !== targetMusicInfo.value?.id) return
      const targetId = target.id
      isSaving.value = true
      try {
        const info = {
          ...lyricInfo,
          provider,
        }
        await saveLyricEdited(target, info)
        if (targetId != targetMusicInfo.value?.id) return
        const displayInfo = await buildLyricInfo({
          ...info,
          isOverride: true,
        })
        if (targetId != targetMusicInfo.value?.id) return
        applyLyricInfo(displayInfo, true)
        messageType.value = 'info'
        message.value = window.i18n.t('lyric_source__saved')
      } catch (error) {
        if (targetId !== targetMusicInfo.value?.id) return
        messageType.value = 'error'
        message.value = error instanceof Error ? error.message : window.i18n.t('lyric_source__save_failed')
      } finally {
        isSaving.value = false
      }
    }

    const selectResult = async(result) => {
      const target = targetMusicInfo.value
      const targetId = target?.id
      if (!target) return
      selectedKey.value = `${result.provider}:${result.id}`
      isSaving.value = true
      message.value = ''
      try {
        let lyricInfo
        try {
          lyricInfo = await getLyricFromSearchResult(result)
        } catch (fetchError) {
          if (targetId !== targetMusicInfo.value?.id) return
          // If an apple music track returns 404 (e.g. Tha Carter III standard edition),
          // check if another result in the same group has the same name (e.g. Deluxe Revised)
          if (result.provider == 'apple') {
            let appleGroup = null
            for (const g of groups.value) {
              if (g.provider == 'apple') {
                appleGroup = g
                break
              }
            }
            const cleanTitle = (str) => String(str || '').toLowerCase().replace(/\s*\(.*?\)\s*/g, '').trim()
            const baseTitle = cleanTitle(result.name)
            const alternatives = []
            for (const r of appleGroup?.results || []) {
              if (r.id != result.id && cleanTitle(r.name) == baseTitle) {
                alternatives.push(r)
              }
            }
            let fallbackSuccess = false
            for (const alt of alternatives) {
              try {
                const altLyric = await getLyricFromSearchResult(alt)
                if (targetId !== targetMusicInfo.value?.id) return
                if (altLyric && hasAnyLyric(altLyric)) {
                  lyricInfo = altLyric
                  fallbackSuccess = true
                  selectedKey.value = `${alt.provider}:${alt.id}`
                  break
                }
              } catch {}
            }
            if (!fallbackSuccess) throw fetchError
          } else {
            throw fetchError
          }
        }
        if (targetId !== targetMusicInfo.value?.id) return
        lyricInfo = await borrowTranslationFromGroups(lyricInfo, result.provider)
        if (targetId !== targetMusicInfo.value?.id) return
        await saveOverride(target, lyricInfo, result.provider)
      } catch (error) {
        if (targetId !== targetMusicInfo.value?.id) return
        messageType.value = 'error'
        message.value = error instanceof Error ? error.message : window.i18n.t('lyric_source__load_failed')
      } finally {
        isSaving.value = false
      }
    }

    const importLyric = async() => {
      const target = targetMusicInfo.value
      const targetId = target?.id
      if (!target) return
      isSaving.value = true
      try {
        const result = await showSelectDialog({
          title: window.i18n.t('lyric_source__import'),
          properties: ['openFile'],
          filters: [
            { name: 'Lyric', extensions: ['lrc', 'ttml', 'xml', 'txt'] },
            { name: 'All Files', extensions: ['*'] },
          ],
        })
        const filePath = result?.filePaths?.[0]
        if (result?.canceled || !filePath || targetId !== targetMusicInfo.value?.id) return

        const text = await window.lx.worker.main.readLyricTextFile(filePath)
        if (targetId !== targetMusicInfo.value?.id) return
        if (typeof text != 'string' || !text.trim()) {
          throw new Error(window.i18n.t('lyric_source__import_failed'))
        }
        await saveOverride(target, parseImportedLyric(text), 'local')
      } catch (error) {
        if (targetId !== targetMusicInfo.value?.id) return
        messageType.value = 'error'
        message.value = error instanceof Error ? error.message : window.i18n.t('lyric_source__import_failed')
      } finally {
        isSaving.value = false
      }
    }

    const restoreAutomatic = async() => {
      const item = playMusicInfo.musicInfo
      const target = targetMusicInfo.value
      if (!item || !target) return
      const targetId = target.id
      isSaving.value = true
      try {
        await removeLyricEdited(target)
        const lyricInfo = await getLyricInfo({ musicInfo: item, isRefresh: true })
        if (targetId != targetMusicInfo.value?.id) return
        applyLyricInfo(lyricInfo, false)
        selectedKey.value = ''
        messageType.value = 'info'
        message.value = window.i18n.t('lyric_source__restored')
      } catch (error) {
        messageType.value = 'error'
        message.value = error instanceof Error ? error.message : window.i18n.t('lyric_source__restore_failed')
      } finally {
        isSaving.value = false
      }
    }

    const saveArtistMapping = () => {
      const target = targetMusicInfo.value
      if (!target) return
      const mappings = getLyricArtistMappings()
      const key = getLyricArtistMappingKey(target)
      const value = artistMapping.value.trim()
      const nextMappings = {}
      for (const [mappingKey, mappingValue] of Object.entries(mappings)) {
        if (mappingKey != key) nextMappings[mappingKey] = mappingValue
      }
      if (value) nextMappings[key] = value
      updateSetting({ 'lyric.artistMappings': JSON.stringify(nextMappings) })
      messageType.value = 'info'
      message.value = window.i18n.t('lyric_source__mapping_saved')
    }

    return {
      musicInfo,
      targetMusicInfo,
      queryName,
      querySinger,
      artistMapping,
      groups,
      validGroups,
      searched,
      isSearching,
      isSaving,
      selectedKey,
      message,
      messageType,
      currentProviderText,
      searchLyrics: handleManualSearch,
      handleManualSearch,
      selectResult,
      importLyric,
      restoreAutomatic,
      isAutoMatchTranslation,
      toggleAutoMatchTranslation,
      saveArtistMapping,
      formatDuration: formatPlayTime,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.panel {
  width: min(760px, calc(100vw - 32px));
  max-width: 100%;
  max-height: min(720px, calc(100vh - 48px));
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
}

.header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  border-bottom: 1px solid var(--color-list-header-border-bottom);
}

.title {
  margin: 0;
  font-size: 16px;
  line-height: 1.25;
}

.current {
  display: flex;
  flex-wrap: wrap;
  gap: 5px 10px;
  margin: 6px 0 0;
  color: var(--color-font-label);
  font-size: 12px;
}

.provider {
  color: var(--color-primary);
}

.override {
  font-weight: bold;
}

.close {
  width: 30px;
  height: 30px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  svg { display: block; flex: none; }
  &:hover { background: var(--ym-raised); }
}

.headerActions { display: flex; gap: 6px; }

.controls {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 10px;
  padding: 14px 20px;
  border-bottom: 1px solid var(--color-list-header-border-bottom);
}

.field {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 5px;
  color: var(--color-font-label);
  font-size: 12px;

  :global(.input) { width: 100%; box-sizing: border-box; }
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 7px;
}

.searchActions { grid-column: 1 / -1; }

.autoMatchBtn {
  transition: background-color 0.2s ease, color 0.2s ease, opacity 0.2s ease;

  &.autoMatchBtnActive {
    background-color: var(--color-primary);
    color: var(--color-main-font, #fff);

    &:hover {
      background-color: var(--color-primary);
      opacity: 0.9;
    }
  }
}

.mapping {
  grid-column: 1 / -1;
  display: flex;
  align-items: flex-end;
  gap: 8px;

  .field { flex: 1; }
}

.message {
  margin: 0;
  padding: 9px 20px 0;
  color: var(--color-primary);
  font-size: 12px;
}

.error { color: var(--color-danger, #d35959); }

.results {
  min-height: 120px;
  overflow: auto;
  padding: 8px 20px 18px;
}

.searchingBar {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 0;
  color: var(--color-primary);
  font-size: 12px;
}

.searchingText {
  display: inline-flex;
  align-items: center;
}

.group { padding: 10px 0; border-bottom: 1px solid var(--color-list-header-border-bottom); }
.group:last-child { border-bottom: 0; }

.groupHeader {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  align-items: baseline;

  h3 { margin: 0; font-size: 13px; }
}

.groupCount {
  display: inline-block;
  padding: 1px 6px;
  border-radius: 10px;
  font-size: 11px;
  color: var(--color-font-label);
  background: var(--color-button-background-hover);
}

.groupError { color: var(--color-font-label); font-size: 11px; text-align: right; }
.resultList { display: flex; flex-direction: column; gap: 2px; margin-top: 7px; }

.result {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border-radius: 10px;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover, &.selected { background: var(--color-button-background-hover); }
}

.resultMeta {
  min-width: 0;
  flex: 1;
  display: grid;
  grid-template-columns: minmax(110px, 1.1fr) minmax(90px, .9fr) minmax(90px, 1fr) auto;
  gap: 5px 10px;
  align-items: baseline;
  font-size: 12px;

  strong, span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  span { color: var(--color-font-label); }
}

.empty { margin: 9px 0 3px; color: var(--color-font-label); font-size: 12px; }

@media (max-width: 620px) {
  .controls { grid-template-columns: 1fr; }
  .resultMeta { grid-template-columns: minmax(0, 1fr); gap: 2px; }
  .result { align-items: flex-start; }
}
</style>
