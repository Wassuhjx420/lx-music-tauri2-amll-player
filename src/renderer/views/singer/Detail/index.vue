<template>
  <div :class="$style.container">
    <div :class="$style.singerHeader">
      <div :class="$style.singerHeaderLeft" :style="{ backgroundImage: 'url('+(singerDetailInfo.info.avatar || picUrl)+')' }" />
      <div :class="$style.singerHeaderMiddle">
        <h3 :title="singerDetailInfo.info.name || name">{{ singerDetailInfo.info.name || name }}</h3>
        <div :class="$style.meta">
          <span v-if="singerDetailInfo.info.country" :title="$t('singer__country')">{{ singerDetailInfo.info.country }}</span>
          <span v-if="singerDetailInfo.info.songCount">{{ $t('singer__song_count', { num: singerDetailInfo.info.songCount }) }}</span>
          <span v-if="singerDetailInfo.info.albumCount">{{ $t('singer__album_count', { num: singerDetailInfo.info.albumCount }) }}</span>
        </div>
        <p :title="singerDetailInfo.info.desc">{{ singerDetailInfo.info.desc }}</p>
      </div>
      <div :class="$style.singerHeaderRight">
        <base-btn
          :class="$style.headerRightBtn"
          :disabled="!singerDetailInfo.songList.length"
          @click="handlePlayList(0)"
        >
          {{ $t('list__play') }}
        </base-btn>
        <base-btn
          :class="$style.headerRightBtn"
          :disabled="!singerDetailInfo.songList.length"
          @click="addSingerDetail(singerDetailInfo.id, singerDetailInfo.source, singerDetailInfo.info.name || name, singerDetailInfo.songList)"
        >
          {{ $t('list__collect') }}
        </base-btn>
        <base-btn :class="$style.headerRightBtn" @click="handleBack">{{ $t('back') }}</base-btn>
      </div>
    </div>
    <div :class="$style.tabs">
      <base-tab v-model="tab" :list="tabs" />
    </div>
    <div :class="$style.list">
      <!--
        两个板块都是各自的滚动容器，必须互斥渲染。material-online-list 是虚拟列表，
        要量到容器高度才填充行，堆在同一个滚动流里会一行都渲染不出来。
      -->
      <material-online-list
        v-if="tab == 'song'"
        ref="listRef"
        :page="1"
        :limit="singerDetailInfo.songList.length || 50"
        :total="singerDetailInfo.songList.length"
        :list="singerDetailInfo.songList"
        :explicit-ids="singerDetailInfo.songExplicitIds"
        :no-item="singerDetailInfo.songNoItemLabel"
        @play-list="handlePlayList"
      />
      <song-list
        v-else
        ref="albumListRef"
        :list-info="singerDetailInfo.albumInfo"
        detail-path="/album/detail"
        @toggle-page="getAlbumPage"
      />
    </div>
  </div>
</template>

<script lang="ts">
import { ref, computed, watch } from '@common/utils/vueTools'
import { singerDetailInfo } from '@renderer/store/singer/state'
import { setVisibleSingerDetail } from '@renderer/store/singer/action'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { addSingerDetail } from './action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'
import SongList from '@renderer/views/songList/List/components/SongList.vue'


// 必须声明在 setup 外：View.vue 没有 keep-alive，路由守卫又在 setup 之前跑，
// 只有模块级 ref 才能把守卫读到的参数带进来。
const source = ref<LX.OnlineSource>('kw')
const name = ref<string>('')
const id = ref<string>('')
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)


interface Query {
  source?: string
  name?: string
  id?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _name = to.query.name
  let _id = to.query.id
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  // 名字和 id 至少要有一个：名字能解析出 id，id 也能反查出名字
  if (_source == null || (_name == null && _id == null)) {
    if (singerDetailInfo.key) {
      _source = singerDetailInfo.source
      _name = singerDetailInfo.name
      _id = singerDetailInfo.id
      _picUrl = singerDetailInfo.info.avatar
    } else {
      setVisibleSingerDetail(false)
      next({ path: '/search', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, name: _name, id: _id, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleSingerDetail(true)
  source.value = _source as LX.OnlineSource
  name.value = _name ?? ''
  id.value = _id ?? ''
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}


export default {
  components: {
    SongList,
  },
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  setup() {
    const router = useRouter()
    const route = useRoute()
    const tab = ref<'song' | 'album'>('song')

    const {
      listRef,
      albumListRef,
      singerDetailInfo,
      getListData,
      getAlbumPage,
      handlePlayList,
    } = useList()

    const tabs = computed(() => [
      { label: window.i18n.t('singer__hot_songs'), id: 'song' },
      { label: window.i18n.t('singer__albums'), id: 'album' },
    ])

    const handleBack = () => {
      setVisibleSingerDetail(false)
      if (window.lx.songListInfo.fromName && window.lx.songListInfo.fromName != route.name) void router.replace({ name: window.lx.songListInfo.fromName })
      else router.back()
    }

    useKeyBack(handleBack)

    watch([source, name, id, refresh], async([_source, _name, _id, _refresh]) => {
      if (!_source || (!_name && !_id)) return router.replace({ path: '/search' })
      // 换歌手时回到热门歌曲，否则会停在上一个歌手的专辑 tab 上
      tab.value = 'song'
      void getListData(_source, _name, _id, _refresh)
    }, {
      immediate: true,
    })

    return {
      source,
      name,
      id,
      picUrl,
      tab,
      tabs,
      singerDetailInfo,
      listRef,
      albumListRef,
      getAlbumPage,
      addSingerDetail,
      handlePlayList,
      handleBack,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  display: flex;
  flex-flow: column nowrap;
}

.singerHeader {
  flex: none;
  display: flex;
  flex-flow: row nowrap;
  height: 100px;
  padding: 8px 0;
  box-sizing: border-box;
}
.singerHeaderLeft {
  flex: none;
  margin-left: 15px;
  height: 100%;
  aspect-ratio: 1 / 1;
  position: relative;
  overflow: hidden;
  // 歌手用圆形头像，和专辑的方形封面区分开
  border-radius: 50%;
  background-position: center;
  background-size: cover;
  background-color: var(--color-primary-light-900-alpha-200);
  opacity: .9;
  box-shadow: 0 0 2px 0 rgba(0, 0, 0, .2);
}

.singerHeaderMiddle {
  flex: auto;
  padding: 2px 7px;
  min-width: 0;
  display: flex;
  flex-flow: column nowrap;

  h3 {
    .mixin-ellipsis-1();
    line-height: 1.2;
    padding-bottom: 4px;
    color: var(--color-font);
  }
  p {
    .mixin-ellipsis(2);
    font-size: 12px;
    line-height: 1.3;
    color: var(--color-font-label);
  }
}
.meta {
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  overflow: hidden;
  font-size: 12px;
  line-height: 1.2;
  padding-bottom: 4px;
  color: var(--color-font-label);

  // 限定直接子元素，和专辑页保持一致（内层可能嵌 span）
  > span {
    .mixin-ellipsis-1();
    flex: none;
    max-width: 40%;
  }
  // 用分隔点串起各项，源没给的字段整段不渲染，也就不会留下孤立的点
  > span + span {
    &::before {
      content: '·';
      padding: 0 6px;
      opacity: .6;
    }
  }
}
.singerHeaderRight {
  flex: none;
  display: flex;
  align-items: center;
  padding-right: 15px;

  .headerRightBtn {
    border-radius: 0;
    &:first-child {
      border-top-left-radius: @radius-border;
      border-bottom-left-radius: @radius-border;
    }
    &:last-child {
      border-top-right-radius: @radius-border;
      border-bottom-right-radius: @radius-border;
    }
  }
}

.tabs {
  flex: none;
  padding: 0 15px;
}

.list {
  position: relative;
  width: 100%;
  min-height: 0;
  flex: auto;
  height: 100%;
}
</style>
