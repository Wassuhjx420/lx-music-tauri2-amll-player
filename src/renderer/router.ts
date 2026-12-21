import { createRouter, createWebHashHistory } from 'vue-router'

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    {
      path: '/search',
      name: 'Search',
      component: async() => import(/* webpackChunkName: 'view-search' */ './views/Search/index.vue'),
      meta: {
        name: 'Search',
      },
    },
    {
      path: '/songList/list',
      name: 'SongList',
      component: async() => import(/* webpackChunkName: 'view-songlist' */ './views/songList/List/index.vue'),
      meta: {
        name: 'SongList',
      },
    },
    {
      path: '/songList/detail',
      name: 'SongListDetail',
      component: async() => import(/* webpackChunkName: 'view-songlist-detail' */ './views/songList/Detail/index.vue'),
      meta: {
        name: 'SongList',
      },
    },
    {
      // 专辑页可从我的列表 / 搜索 / 排行榜等多处进入，
      // 钉死任何一个 meta.name 都会让侧栏高亮错位，所以不设
      path: '/album/detail',
      name: 'AlbumDetail',
      component: async() => import(/* webpackChunkName: 'view-album-detail' */ './views/album/Detail/index.vue'),
    },
    {
      // 同上，歌手页也可从多处进入，不设 meta.name
      path: '/singer/detail',
      name: 'SingerDetail',
      component: async() => import(/* webpackChunkName: 'view-singer-detail' */ './views/singer/Detail/index.vue'),
    },
    {
      path: '/leaderboard',
      name: 'Leaderboard',
      component: async() => import(/* webpackChunkName: 'view-leaderboard' */ './views/Leaderboard/index.vue'),
      meta: {
        name: 'Leaderboard',
      },
    },
    {
      path: '/list',
      name: 'List',
      component: async() => import(/* webpackChunkName: 'view-list' */ './views/List/index.vue'),
      meta: {
        name: 'List',
      },
    },
    {
      path: '/playlist/detail',
      name: 'PlaylistDetail',
      component: async() => import(/* webpackChunkName: 'view-playlist-detail' */ './views/playlist/Detail/index.vue'),
      meta: {
        name: 'List',
      },
    },
    {
      path: '/download',
      name: 'Download',
      component: async() => import(/* webpackChunkName: 'view-download' */ './views/Download/index.vue'),
      meta: {
        name: 'Download',
      },
    },
    {
      path: '/setting',
      name: 'Setting',
      component: async() => import(/* webpackChunkName: 'view-setting' */ './views/Setting/index.vue'),
      meta: {
        name: 'Setting',
      },
    },
    { path: '/:pathMatch(.*)*', redirect: '/search' },
  ],
  linkActiveClass: 'active-link',
  linkExactActiveClass: 'exact-active-link',
})

export default router
