<template>
  <div :class="$style.container">
    <div v-show="!props.listInfo.noItemLabel" ref="dom_list_ref" :class="$style.listContent" class="scroll">
      <ul>
        <li v-for="item in props.listInfo.list" :key="item.id" :class="$style.item" @click="toDetail(item)">
          <div :class="$style.image">
            <img :class="$style.img" loading="lazy" decoding="async" :src="item.img">
          </div>
          <div :class="$style.desc">
            <h4>{{ item.name }}<common-explicit-badge v-if="item.explicit" /></h4>
            <div>
              <p :class="$style.author">{{ item.author }}</p>
              <p v-if="item.time" :class="$style.time">{{ item.time }}</p>
              <div :class="$style.songlist_info">
                <span v-if="item.total != null"><svg-icon name="music" />{{ item.total }}</span>
                <span v-if="item.play_count != null"><svg-icon name="headphones" />{{ item.play_count }}</span>
                <span v-if="visibleSource">{{ item.source }}</span>
              </div>
            </div>
          </div>
        </li>
        <li v-for="(i, index) in 6" :key="index" :class="$style.item" style="margin-bottom: 0;height: 0;" />
      </ul>
      <div :class="$style.pagination">
        <material-pagination :count="props.listInfo.total" :limit="props.listInfo.limit" :page="props.listInfo.page" @btn-click="togglePage" />
      </div>
    </div>
    <transition enter-active-class="animated fadeIn" leave-active-class="animated fadeOut">
      <div v-show="props.listInfo.noItemLabel" :class="$style.noitem">
        <p v-text="props.listInfo.noItemLabel" />
      </div>
    </transition>
  </div>
</template>

<script setup lang="ts">
import { ref } from '@common/utils/vueTools'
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
  padding: 15px 15px 0;

  ul {
    display: flex;
    flex-flow: row wrap;
    justify-content: space-between;
  }
}

.item {
  max-width: 360px;
  width: 32%;
  box-sizing: border-box;
  display: flex;
  margin-bottom: 16px;
  cursor: pointer;
  padding: 6px;
  border-radius: @radius-md;
  contain: layout style;
  content-visibility: auto;
  contain-intrinsic-size: auto 130px;
  transition: background-color @transition-fast;

  &:hover {
    background-color: var(--color-primary-alpha-900);
  }

  &:active {
    transform: translateY(-1px) scale(0.98);
    transition-duration: 80ms;
  }
}

.image {
  flex: none;
  width: 40%;
  display: flex;
  background-position: center;
  background-size: cover;
  border-radius: @radius-md;
  overflow: hidden;
  aspect-ratio: 1 / 1;
  box-shadow: 0 2px 8px -1px rgba(0, 0, 0, 0.14);
  transition: box-shadow @spring-smooth;
}

.img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  transition: transform @spring-smooth;
}

.desc {
  flex: auto;
  padding: 4px 12px 4px 8px;
  overflow: hidden;

  h4 {
    font-size: 13.5px;
    text-align: justify;
    line-height: 1.35;
    font-weight: 500;
    .mixin-ellipsis-2();
  }
}

.songlist_info {
  display: flex;
  flex-flow: row nowrap;
  gap: 12px;
  margin-top: 6px;
  font-size: 12px;
  .mixin-ellipsis-1();
  text-align: justify;
  line-height: 1.2;
  color: var(--color-font-label);
  .mixin-tabular-nums();

  svg {
    margin-right: 3px;
  }
}

.author {
  margin-top: 5px;
  font-size: 12px;
  .mixin-ellipsis-1();
  text-align: justify;
  line-height: 1.3;
  color: var(--color-font-label);
}

.time {
  margin-top: 3px;
  font-size: 12px;
  .mixin-ellipsis-1();
  text-align: justify;
  line-height: 1.3;
  color: var(--color-font-label);
  .mixin-tabular-nums();
}

.pagination {
  text-align: center;
  padding: 15px 0;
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
</style>
