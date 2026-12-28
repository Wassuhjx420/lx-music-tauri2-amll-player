<template>
  <div :class="$style.container">
    <div v-show="!props.listInfo.noItemLabel" ref="dom_list_ref" v-scroll-edge-fade :class="$style.listContent" class="scroll">
      <slot name="header" />
      <slot name="grid-header" />
      <ul :class="$style.grid">
        <li v-for="item in props.listInfo.list" :key="item.id" :class="$style.item" @click="toDetail(item)">
          <div :class="$style.image">
            <img :class="$style.img" loading="lazy" decoding="async" :src="item.img">
            <div :class="$style.playBadge" aria-hidden="true">
              <Play :size="13" :stroke-width="2.2" fill="currentColor" />
            </div>
          </div>
          <div :class="$style.desc">
            <h4>{{ item.name }}<common-explicit-badge v-if="item.explicit" /></h4>
            <div :class="$style.metaRow">
              <p v-if="item.author" :class="$style.author">{{ item.author }}</p>
              <span v-if="visibleSource && item.source" :class="$style.sourceBadge">{{ item.source }}</span>
            </div>
            <div v-if="item.play_count != null || item.total != null || item.time" :class="$style.statsRow">
              <span v-if="item.play_count != null"><Headphones :size="11" :stroke-width="2" aria-hidden="true" />{{ item.play_count }}</span>
              <span v-if="item.total != null"><Music :size="11" :stroke-width="2" aria-hidden="true" />{{ item.total }}</span>
              <span v-if="item.time">{{ item.time }}</span>
            </div>
          </div>
        </li>
      </ul>
      <div :class="$style.pagination">
        <material-pagination :count="props.listInfo.total" :limit="props.listInfo.limit" :page="props.listInfo.page" @btn-click="togglePage" />
      </div>
    </div>
    <transition
      :enter-active-class="$style.noitemEnterActive"
      :enter-from-class="$style.noitemHidden"
      :leave-active-class="$style.noitemLeaveActive"
      :leave-to-class="$style.noitemHidden"
    >
      <div v-show="props.listInfo.noItemLabel" :class="$style.noitem">
        <p v-text="props.listInfo.noItemLabel" />
      </div>
    </transition>
  </div>
</template>

<script setup lang="ts">
import { ref } from '@common/utils/vueTools'
import { Headphones, Music, Play } from '@lucide/vue'
import type { ListInfo, ListInfoItem } from '@renderer/store/songList/state'
import { useRoute, useRouter } from '@common/utils/vueRouter'

const props = withDefaults(defineProps<{
  listInfo: ListInfo
  visibleSource?: boolean
  detailPath?: string
}>(), {
  visibleSource: false,
  detailPath: '/songList/detail',
})

const router = useRouter()
const route = useRoute()

const dom_list_ref = ref<HTMLElement | null>(null)

const emit = defineEmits(['toggle-page'])

const togglePage = (page: number) => {
  emit('toggle-page', page)
}

const toDetail = (info: ListInfoItem) => {
  void router.push({
    path: props.detailPath,
    query: {
      source: info.source,
      id: info.id,
      name: info.name,
      picUrl: info.img,
      fromName: route.name as string,
    },
  })
}

defineExpose({
  scrollTo(top: number) {
    dom_list_ref.value?.scrollTo({
      top,
    })
  },
  getScrollTop() {
    return dom_list_ref.value?.scrollTop ?? 0
  },
})

</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  overflow: hidden;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  position: relative;
}

.listContent {
  position: absolute;
  left: 0;
  top: 0;
  width: 100%;
  height: 100%;
  display: flex;
  flex-flow: column nowrap;
  font-size: 14px;
  box-sizing: border-box;
  padding: 18px 20px 8px;
  scrollbar-gutter: stable;
}

.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
  gap: 14px;
}

.item {
  width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  cursor: pointer;
  padding: 8px;
  border-radius: @radius-lg;
  background-color: transparent;
  border: none;
  box-shadow: none;
  contain: layout style;
  content-visibility: auto;
  contain-intrinsic-size: auto 244px;
  .mixin-motion-crisp();
  transition:
    background-color var(--motion-dur-fast-xs) ease;

  &:hover {
    background-color: var(--ym-glass-surface);

    .img {
      transform: translate3d(0, 0, 0) scale3d(1.045, 1.045, 1);
    }

    .playBadge {
      opacity: 1;
      transform: translate3d(0, 0, 0) scale(1);
    }
  }

  &:active .image {
    transform: translate3d(0, 0, 0) scale3d(0.975, 0.975, 1);
    transition-timing-function: var(--motion-ease-press-down);
  }
}

.image {
  position: relative;
  width: 100%;
  border-radius: @radius-md;
  overflow: hidden;
  isolation: isolate;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  aspect-ratio: 1 / 1;
  background-color: var(--ym-surface);
  box-shadow: 0 10px 24px -4px rgba(0, 0, 0, 0.22);
  .mixin-motion-crisp();
  transition: transform var(--motion-dur-press) var(--motion-spring-30);
}

.img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  backface-visibility: hidden;
  transform: translate3d(0, 0, 0) scale3d(1, 1, 1);
  transition: transform 400ms var(--motion-ease-out-quart);
}

.statsRow {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  margin-top: 2px;
  font-size: 11.5px;
  line-height: 1.25;
  color: var(--ym-faint);
  .mixin-tabular-nums();

  span {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    .mixin-ellipsis-1();
  }
}

.playBadge {
  position: absolute;
  right: 10px;
  bottom: 10px;
  width: 36px;
  height: 36px;
  border-radius: @radius-pill;
  background-color: var(--ym-cta-bg);
  color: var(--ym-cta-ink);
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 6px 16px rgba(0, 0, 0, 0.3);
  opacity: 0;
  transform: translate3d(0, 6px, 0) scale(0.92);
  transition:
    opacity var(--motion-dur-quick) var(--motion-ease-out),
    transform var(--motion-dur-fast) var(--motion-ease-out);

  svg {
    margin-left: 1.5px;
  }
}

.desc {
  flex: auto;
  padding: 10px 2px 2px;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  gap: 4px;

  h4 {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.38;
    font-weight: 600;
    color: var(--color-font);
    .mixin-ellipsis-2();
  }
}

.metaRow {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-width: 0;
}

.sourceBadge {
  flex: none;
  padding: 1px 6px;
  border-radius: @radius-xs;
  background-color: var(--ui-surface-muted);
  color: var(--color-font-label);
  font-size: 10.5px;
  font-weight: 600;
  text-transform: uppercase;
}

.author {
  flex: 1 1 auto;
  min-width: 0;
  margin: 0;
  font-size: 12px;
  .mixin-ellipsis-1();
  line-height: 1.35;
  color: var(--color-font-label);
}

.time {
  margin: 0;
  font-size: 11.5px;
  .mixin-ellipsis-1();
  line-height: 1.3;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}

.pagination {
  text-align: center;
  padding: 15px 0 110px;
}

.noitem {
  position: absolute;
  top: 0;
  left: 0;
  height: 100%;
  width: 100%;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  align-items: center;

  p {
    font-size: 24px;
    color: var(--color-font-label);
  }
}

.noitemEnterActive {
  transition: opacity var(--motion-dur-fast) var(--motion-ease-out-cubic);
}

.noitemLeaveActive {
  transition: opacity var(--motion-dur-quick) var(--motion-ease-in-cubic);
}

.noitemHidden {
  opacity: 0;
}
</style>
