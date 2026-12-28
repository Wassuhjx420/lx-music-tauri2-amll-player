<template>
  <div :class="[$style.tagList, {[$style.active]: popupVisible}]">
    <button ref="dom_btn" type="button" :class="$style.label" @click.stop="handleShow">
      <span>{{ tagName }}</span>
      <ChevronDown :size="14" :stroke-width="2" :class="$style.icon" aria-hidden="true" />
    </button>
    <div :class="$style.popup" :style="popupStyle" :aria-hidden="!popupVisible" @click.stop>
      <div :class="$style.list" class="scroll">
        <button type="button" :class="[$style.tag, { [$style.activeTag]: !props.tagId }]" @click="handleToggleTag('')">{{ $t('default') }}</button>
        <dl v-for="tagInfo in list" :key="tagInfo.name">
          <dt :class="$style.type">{{ tagInfo.name }}</dt>
          <dd
            v-for="tag in tagInfo.list"
            :key="tag.id"
            :class="[$style.tag, { [$style.activeTag]: tag.id == props.tagId }]"
            @click="handleToggleTag(tag.id)"
          >
            {{ tag.name }}
          </dd>
        </dl>
      </div>
    </div>
  </div>
</template>

<script setup>
import { watch, shallowReactive, ref, onMounted, onBeforeUnmount, computed, reactive } from '@common/utils/vueTools'
import { ChevronDown } from '@lucide/vue'
import { setTags, getTags } from '@renderer/store/songList/action'
import { tags } from '@renderer/store/songList/state'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { useI18n } from '@renderer/plugins/i18n'

const props = defineProps({
  source: {
    type: String,
    required: true,
  },
  tagId: {
    type: String,
    required: true,
  },
  sortId: {
    type: [String, undefined],
    default: undefined,
  },
})

const router = useRouter()
const route = useRoute()
const t = useI18n()

const list = shallowReactive([])
const handleToggleTag = (id) => {
  void router.replace({
    path: route.path,
    query: {
      source: props.source,
      tagId: id,
      sortId: props.sortId,
    },
  })
  handleHide()
}
watch(() => props.source, async(source) => {
  if (!source) return
  // const source = (await getLeaderboardSetting()).source as LX.OnlineSource
  let tagInfo = tags[source]
  // console.log(await getTags(source))
  if (tagInfo == null) setTags(tagInfo = await getTags(source), source)

  list.splice(0, list.length, ...[{ name: window.i18n.t('songlist__tag_info_hot_tag'), list: [...tagInfo.hotTag] }, ...tagInfo.tags])
}, {
  immediate: true,
})
const tagName = computed(() => {
  if (!props.tagId) return t('default')
  for (const tags of list) {
    const tag = tags.list.find(t => t.id == props.tagId)
    if (tag) return tag.name
  }
  return props.tagId
})

const popupStyle = reactive({
  width: '645px',
  maxHeight: '250px',
})

let tagPopupWidthTimer = null
const setTagPopupWidth = () => {
  if (tagPopupWidthTimer != null) {
    window.clearTimeout(tagPopupWidthTimer)
    tagPopupWidthTimer = null
  }
  tagPopupWidthTimer = window.setTimeout(() => {
    tagPopupWidthTimer = null
    const dom_view = document.getElementById('view')
    if (!dom_view) return
    popupStyle.width = dom_view.clientWidth * 0.96 + 'px'
    popupStyle.maxHeight = dom_view.clientHeight * 0.65 + 'px'
  }, 50)
}

const dom_btn = ref<HTMLElement | null>(null)
const popupVisible = ref(false)
const handleShow = () => popupVisible.value = !popupVisible.value
const handleHide = (evt) => {
  // if (e && e.target.parentNode != this.$refs.dom_popup && this.show) return this.show = false
  // console.log(this.$refs)
  if (evt && (evt.target == dom_btn.value || dom_btn.value?.contains(evt.target))) return
  popupVisible.value = false
}


onMounted(() => {
  setTagPopupWidth()
  document.addEventListener('click', handleHide)
  window.addEventListener('resize', setTagPopupWidth)
})

onBeforeUnmount(() => {
  if (tagPopupWidthTimer != null) {
    window.clearTimeout(tagPopupWidthTimer)
    tagPopupWidthTimer = null
  }
  document.removeEventListener('click', handleHide)
  window.removeEventListener('resize', setTagPopupWidth)
})

</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.tagList {
  flex: none;
  font-size: 13px;
  position: relative;

  &.active {
    .label {
      border-color: var(--ym-line-strong);
      background-color: var(--ym-raised);
      color: var(--ym-ink);

      .icon {
        transform: rotate(180deg);
      }
    }
    .popup {
      opacity: 1;
      pointer-events: initial;
    }
  }
}

.label {
  height: 32px;
  padding: 0 12px 0 14px;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  border-radius: @radius-pill;
  transition: color @transition-fast, border-color @transition-fast, background-color @transition-fast;
  box-sizing: border-box;
  color: var(--ym-ink);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
  flex-shrink: 0;
  outline: none;

  &:hover {
    background-color: var(--ym-raised);
    border-color: var(--ym-line-strong);
  }
}

.icon {
  flex: none;
  transition: transform var(--motion-dur-fast) var(--motion-ease-out);
}

.popup {
  position: absolute;
  top: 100%;
  width: 645px;
  left: 0;
  margin-top: 8px;
  border-radius: 16px;
  background-color: var(--ui-popover-bg);
  border: 1px solid var(--ym-line-strong);
  box-shadow: 0 16px 40px rgba(0, 0, 0, 0.16);
  opacity: 0;
  transition: opacity var(--motion-dur-quick) var(--motion-ease-out);
  max-height: 280px;
  z-index: 50;
  pointer-events: none;
  display: flex;
  overflow: hidden;
}

.list {
  padding: 12px 14px;
  box-sizing: border-box;
  width: 100%;
}

.type {
  padding: 10px 4px 4px;
  font-size: 11.5px;
  font-weight: 600;
  color: var(--color-font-label);
}

.tag {
  display: inline-flex;
  align-items: center;
  margin: 4px;
  background-color: var(--ym-surface);
  border: none;
  padding: 5px 12px;
  border-radius: @radius-pill;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--ym-ink);
  transition: background-color @transition-fast, color @transition-fast;
  cursor: pointer;

  &:hover {
    background-color: var(--ym-raised);
  }

  &.activeTag {
    background-color: var(--ym-cta-bg);
    color: var(--ym-cta-ink);
    font-weight: 600;
  }
}

</style>
