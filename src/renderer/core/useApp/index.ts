import { LIST_IDS } from '@common/constants'
import { onBeforeUnmount } from '@common/utils/vueTools'
import { getEnvParams, getViewPrevState, sendInited } from '@renderer/utils/ipc'
import { warmupNavSettings } from '@renderer/utils/data'
import { initWindowLifecycle, onForegroundMemoryTrim, onWindowDeepSleep, setPlaybackActiveGetter } from '@renderer/core/windowLifecycle'
import { isPlay, isShowPlayList, isShowPlayerDetail, playInfo } from '@renderer/store/player/state'
import { setShowPlayComment } from '@renderer/store/player/action'
import { closeSourceModal } from '@renderer/utils/sourceModal'
import { trimInactiveMusicLists } from '@renderer/store/list/listManage/action'

import { proxy, isFullscreen, themeId } from '@renderer/store'
import { appSetting } from '@renderer/store/setting'

import useSync from './useSync'
import useOpenAPI from './useOpenAPI'
import useLocalWatcher from './useLocalWatcher'
import useStatusbarLyric from './useStatusbarLyric'
import useUpdate from './useUpdate'
import useDataInit from './useDataInit'
import useHandleEnvParams from './useHandleEnvParams'
import useEventListener from './useEventListener'
import useDeeplink from './useDeeplink'
import usePlayer from './usePlayer'
import useSettingSync from './useSettingSync'
import { useRouter } from '@common/utils/vueRouter'
import handleListAutoUpdate from './listAutoUpdate'
import { loadWakeTrackMedia, setQueueSyncEnabled, syncQueueToRust } from '@renderer/core/player'


export default () => {
  setPlaybackActiveGetter(() => isPlay.value && isShowPlayerDetail.value)
  const uninitLifecycle = initWindowLifecycle()
  onBeforeUnmount(() => {
    uninitLifecycle()
  })
  // apiSource.value = appSetting['common.apiSource']
  proxy.enable = appSetting['network.proxy.enable']
  proxy.host = appSetting['network.proxy.host']
  proxy.port = appSetting['network.proxy.port']
  isFullscreen.value = appSetting['common.startInFullscreen']
  themeId.value = appSetting['theme.id']

  const router = useRouter()
  const trimUnusedLists = (includeViewedList: boolean) => {
    const keepIds = new Set<string>()
    // 音乐库“我喜欢的音乐”始终保留在内存中，避免前台内存回收 / 深度休眠后列表消失
    keepIds.add(LIST_IDS.LOVE)
    if (playInfo.playerListId) keepIds.add(playInfo.playerListId)
    if (includeViewedList) {
      const path = router.currentRoute.value.path
      if (path === '/list' || path === '/playlist/detail') {
        const viewedId = router.currentRoute.value.query.id
        if (typeof viewedId === 'string' && viewedId) keepIds.add(viewedId)
      }
    }
    trimInactiveMusicLists(keepIds)
  }
  const offTrimListsForeground = onForegroundMemoryTrim(() => {
    trimUnusedLists(true)
  })
  const offTrimListsDeepSleep = onWindowDeepSleep(() => {
    trimUnusedLists(false)
    isShowPlayList.value = false
    setShowPlayComment(false)
    closeSourceModal()
  })
  onBeforeUnmount(() => {
    offTrimListsForeground()
    offTrimListsDeepSleep()
  })
  const initSyncService = useSync()
  const initOpenAPI = useOpenAPI()
  const initLocalWatcher = useLocalWatcher()
  const initStatusbarLyric = useStatusbarLyric()
  useEventListener()
  const initPlayer = usePlayer()
  const handleEnvParams = useHandleEnvParams()
  const initData = useDataInit()
  const initDeeplink = useDeeplink()
  // const handleListAutoUpdate = useListAutoUpdate()

  useUpdate()
  useSettingSync()

  void getEnvParams().then(envParams => {
    // 移除代理相关的环境变量设置，防止请求库自动应用它们
    // eslint-disable-next-line no-undef
    // const processEnv = ENVIRONMENT
    // for (const key of Object.keys(processEnv)) {
    //   // eslint-disable-next-line @typescript-eslint/no-dynamic-delete
    //   if (/^(?:http_proxy|https_proxy|NO_PROXY)$/i.test(key)) delete processEnv[key]
    // }
    const envProxy = envParams.cmdParams['proxy-server']
    if (envProxy && typeof envProxy == 'string') {
      const [host, port = ''] = envProxy.split(':')
      proxy.envProxy = {
        host,
        port,
      }
    }

    void getViewPrevState().then(state => {
      void router.push({ path: state.url, query: state.query })
    })

    // 初始化我的列表、下载列表等数据
    void initData().then(() => {
      setQueueSyncEnabled(true)
      syncQueueToRust(true)
      loadWakeTrackMedia()
      initPlayer()
      void initLocalWatcher()
      handleEnvParams(envParams) // 处理传入的启动参数
      void initDeeplink(envParams)
      void initSyncService()
      void initOpenAPI()
      void initStatusbarLyric()
      sendInited()

      handleListAutoUpdate()
      const scheduleWarmup = window.requestIdleCallback ?? ((cb: () => void) => setTimeout(cb, 300))
      scheduleWarmup(() => {
        void warmupNavSettings()
      })
    })
  })
}
