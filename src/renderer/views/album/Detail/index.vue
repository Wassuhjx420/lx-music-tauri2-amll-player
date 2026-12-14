<template>
  <div :class="$style.container">
    <div :class="$style.albumHeader">
      <div :class="$style.albumHeaderLeft" :style="{ backgroundImage: 'url('+(picUrl || albumDetailInfo.info.img)+')' }" />
      <div :class="$style.albumHeaderMiddle">
        <h3 :title="albumDetailInfo.info.name">
          <span :class="$style.titleText">{{ albumDetailInfo.info.name }}</span>
          <common-explicit-badge v-if="albumDetailInfo.info.explicit" />
        </h3>
        <div :class="$style.meta">
          <span v-if="albumDetailInfo.info.author">
            <common-singer-links :source="albumDetailInfo.source" :singer="albumDetailInfo.info.author" />
          </span>
          <span v-if="albumDetailInfo.info.publishTime" :title="$t('album__publish_time')">{{ albumDetailInfo.info.publishTime }}</span>
          <span v-if="albumDetailInfo.info.songCount">{{ $t('album__song_count', { num: albumDetailInfo.info.songCount }) }}</span>
          <span v-if="albumDetailInfo.info.company" :title="$t('album__company')">{{ albumDetailInfo.info.company }}</span>
          <span v-if="albumDetailInfo.info.genre" :title="$t('album__genre')">{{ albumDetailInfo.info.genre }}</span>
          <span v-if="albumDetailInfo.info.lan" :title="$t('album__lan')">{{ albumDetailInfo.info.lan }}</span>
        </div>
        <p :title="albumDetailInfo.info.desc">{{ albumDetailInfo.info.desc }}</p>
      </div>
      <div :class="$style.albumHeaderRight">
        <base-btn
          :class="$style.headerRightBtn"
          :disabled="!!albumDetailInfo.noItemLabel"
          @click="playAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.list)"
        >
          {{ $t('list__play') }}
        </base-btn>
        <base-btn
          :class="$style.headerRightBtn"
          :disabled="!!albumDetailInfo.noItemLabel"
          @click="addAlbumDetail(albumDetailInfo.id, albumDetailInfo.source, albumDetailInfo.info.name)"
        >
          {{ $t('list__collect') }}
        </base-btn>
        <base-btn :class="$style.headerRightBtn" @click="handleBack">{{ $t('back') }}</base-btn>
      </div>
    </div>
    <div :class="$style.list">
      <material-online-list
        ref="listRef"
        :page="albumDetailInfo.page"
        :limit="albumDetailInfo.limit"
        :total="albumDetailInfo.total"
        :list="albumDetailInfo.list"
        :explicit-ids="albumDetailInfo.explicitIds"
        :fallback-pic="picUrl || albumDetailInfo.info.img"
        :no-item="albumDetailInfo.noItemLabel"
        @play-list="handlePlayList"
        @toggle-page="togglePage"
      />
    </div>
  </div>
</template>

<script lang="ts">
import { ref, watch } from '@common/utils/vueTools'
import { albumDetailInfo } from '@renderer/store/album/state'
import { setVisibleAlbumDetail } from '@renderer/store/album/action'
import { useRouter, useRoute } from '@common/utils/vueRouter'
import { addAlbumDetail, playAlbumDetail } from './action'
import useList from './useList'
import useKeyBack from '@renderer/views/songList/Detail/useKeyBack'


// 必须声明在 setup 外：View.vue 没有 keep-alive，路由守卫又在 setup 之前跑，
// 只有模块级 ref 才能把守卫读到的参数带进来。
const source = ref<LX.OnlineSource>('kw')
const id = ref<string>('')
const page = ref<number>(1)
const picUrl = ref<string>('')
const refresh = ref<boolean>(false)


interface Query {
  source?: string
  id?: string
  page?: string
  picUrl?: string
  refresh?: 'true'
  fromName?: string
}

const verifyQueryParams = async function(this: any, to: { query: Query, path: string }, from: any, next: (route?: { path: string, query: Query }) => void) {
  let _source = to.query.source
  let _id = to.query.id
  let _page: string | undefined = to.query.page
  let _picUrl: string | undefined = to.query.picUrl
  let _refresh: 'true' | undefined = to.query.refresh

  // 参数缺失（应用重启、无 query 的 back 等）时用 store 里的值自愈，都没有就退回搜索页
  if (_source == null || _id == null) {
    if (albumDetailInfo.key) {
      _source = albumDetailInfo.source
      _id = albumDetailInfo.id
      _page = albumDetailInfo.page.toString()
      _picUrl = albumDetailInfo.info.img
    } else {
      setVisibleAlbumDetail(false)
      next({ path: '/search', query: {} })
      return
    }

    next({
      path: to.path,
      query: { ...to.query, source: _source, id: _id, page: _page, picUrl: _picUrl, refresh: _refresh },
    })
    return
  }
  next()
  setVisibleAlbumDetail(true)
  source.value = _source as LX.OnlineSource
  id.value = _id
  page.value = _page ? parseInt(_page) : 1
  picUrl.value = _picUrl ?? ''
  refresh.value = _refresh ? _refresh == 'true' : false
  if (to.query.fromName) window.lx.songListInfo.fromName = to.query.fromName
}


export default {
  beforeRouteEnter: verifyQueryParams,
  beforeRouteUpdate: verifyQueryParams,
  setup() {
    const router = useRouter()
    const route = useRoute()

    const {
      listRef,
      albumDetailInfo,
      getListData,
      handlePlayList,
    } = useList()


    const togglePage = (page: number) => {
      void getListData(source.value, id.value, page, refresh.value)
    }

    const handleBack = () => {
      setVisibleAlbumDetail(false)
      if (window.lx.songListInfo.fromName && window.lx.songListInfo.fromName != route.name) void router.replace({ name: window.lx.songListInfo.fromName })
      else router.back()
    }

    useKeyBack(handleBack)

    watch([source, id, page, refresh], async([_source, _id, _page, _refresh]) => {
      if (!_source || !_id) return router.replace({ path: '/search' })
      void getListData(_source, _id, _page, _refresh)
    }, {
      immediate: true,
    })

    return {
      source,
      id,
      page,
      picUrl,
      albumDetailInfo,
      listRef,
      togglePage,
      addAlbumDetail,
      playAlbumDetail,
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

.albumHeader {
  flex: none;
  display: flex;
  flex-flow: row nowrap;
  height: 100px;
  padding: 8px 0;
  box-sizing: border-box;
}
.albumHeaderLeft {
  flex: none;
  margin-left: 15px;
  height: 100%;
  aspect-ratio: 1 / 1;
  position: relative;
  overflow: hidden;
  border-radius: @radius-border;
  background-position: center;
  background-size: cover;
  opacity: .9;
  box-shadow: 0 0 2px 0 rgba(0, 0, 0, .2);
}

.albumHeaderMiddle {
  flex: auto;
  padding: 2px 7px;
  min-width: 0;
  display: flex;
  flex-flow: column nowrap;

  // 改成 flex：小标要固定在标题右边，不能跟着标题一起被省略号截掉
  h3 {
    display: flex;
    align-items: center;
    min-width: 0;
    line-height: 1.2;
    padding-bottom: 4px;
    color: var(--color-font);
  }
  .titleText {
    .mixin-ellipsis-1();
    min-width: 0;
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

  // 必须限定直接子元素：歌手名那一项里嵌着多个 span（多歌手各自可点），
  // 用后代选择器的话每个内层 span 都会被塞一个分隔点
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
.albumHeaderRight {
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

.list {
  position: relative;
  width: 100%;
  min-height: 0;
  flex: auto;
  height: 100%;
}
</style>
