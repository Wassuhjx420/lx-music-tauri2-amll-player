<template>
  <div :class="$style.pic" class="no-select">
    <img v-if="displayUrl" :class="$style.img" :src="displayUrl" decoding="async" draggable="false" @error="handleError">
    <div v-else :class="$style.emptyPic">
      <Disc3 :size="16" :stroke-width="1.8" aria-hidden="true" />
    </div>
  </div>
</template>

<script>
import { computed, ref, watch, onMounted, onBeforeUnmount } from '@common/utils/vueTools'
import { Disc3 } from '@lucide/vue'
import { getCachedPic, loadPic, toThumbPicUrl } from './musicPicLoader'

export default {
  components: {
    Disc3,
  },
  props: {
    musicInfo: { type: Object, required: true },
    listId: { type: String, default: null },
    fallbackPic: { type: String, default: '' },
  },
  setup(props) {
    const initialCached = getCachedPic(props.musicInfo)
    const url = ref(initialCached ?? (props.fallbackPic || null))
    const useRawUrl = ref(false)
    const displayUrl = computed(() => {
      if (!url.value) return null
      return useRawUrl.value ? url.value : toThumbPicUrl(url.value, 150)
    })

    let delayTimer = null
    let isUnmounted = false

    const handleError = () => {
      if (url.value && !useRawUrl.value && displayUrl.value !== url.value) {
        useRawUrl.value = true
        return
      }
      url.value = null
    }

    const scheduleLoad = () => {
      if (delayTimer != null) {
        clearTimeout(delayTimer)
        delayTimer = null
      }
      useRawUrl.value = false
      const targetInfo = props.musicInfo
      const cached = getCachedPic(targetInfo)
      const nextUrl = cached ?? (props.fallbackPic || null)
      if (url.value !== nextUrl) url.value = nextUrl
      if (cached !== undefined) return

      delayTimer = setTimeout(() => {
        delayTimer = null
        void loadPic(targetInfo, props.listId).then(pic => {
          if (isUnmounted || !pic || props.musicInfo?.id !== targetInfo?.id) return
          url.value = pic
        })
      }, 50)
    }

    onMounted(scheduleLoad)

    watch(() => [props.musicInfo?.id, props.fallbackPic], () => {
      scheduleLoad()
    })

    onBeforeUnmount(() => {
      isUnmounted = true
      if (delayTimer != null) clearTimeout(delayTimer)
    })

    return { displayUrl, handleError }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.pic {
  flex: none;
  width: 38px;
  height: 38px;
  margin-right: 10px;
  border-radius: 8px;
  overflow: hidden;
  display: flex;
  background-color: var(--ym-surface);
  box-shadow: none;
}

.img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.emptyPic {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--color-primary-alpha-900);
  color: var(--color-primary);
}
</style>
