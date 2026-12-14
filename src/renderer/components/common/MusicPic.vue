<template>
  <div :class="$style.pic" class="no-select">
    <img v-if="url" :class="$style.img" :src="url" decoding="async" draggable="false" @error="handleError">
    <div v-else :class="$style.emptyPic">L<span>X</span></div>
  </div>
</template>

<script>
import { ref, onMounted, onBeforeUnmount } from '@common/utils/vueTools'
import { getCachedPic, loadPic } from './musicPicLoader'

export default {
  props: {
    musicInfo: { type: Object, required: true },
    listId: { type: String, default: null },
    fallbackPic: { type: String, default: '' },
  },
  setup(props) {
    const cached = getCachedPic(props.musicInfo)
    const url = ref(cached ?? (props.fallbackPic || null))

    let delayTimer = null
    let isUnmounted = false

    const handleError = () => { url.value = null }

    onMounted(() => {
      if (cached !== undefined) return
      delayTimer = setTimeout(() => {
        delayTimer = null
        void loadPic(props.musicInfo, props.listId).then(pic => {
          if (isUnmounted || !pic) return
          url.value = pic
        })
      }, 150)
    })

    onBeforeUnmount(() => {
      isUnmounted = true
      if (delayTimer != null) clearTimeout(delayTimer)
    })

    return { url, handleError }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.pic {
  flex: none;
  width: 38px;
  height: 38px;
  margin-right: 8px;
  border-radius: @radius-border;
  overflow: hidden;
  display: flex;
  box-shadow: 0 0 2px 0 rgba(0, 0, 0, .2);
}

.img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  opacity: .9;
}

.emptyPic {
  width: 100%;
  height: 100%;
  display: flex;
  align-items: center;
  justify-content: center;
  background-color: var(--color-primary-light-900-alpha-200);
  color: var(--color-primary-light-400-alpha-200);
  font-size: 13px;
  font-family: Consolas, "Courier New", monospace;
  line-height: 1;

  span {
    padding-left: 1px;
  }
}
</style>
