if (typeof (globalThis as any).setImmediate !== 'function') {
  ;(globalThis as any).setImmediate = (fn: (...args: any[]) => void, ...args: any[]) => window.setTimeout(fn, 0, ...args)
}
if (typeof (globalThis as any).clearImmediate !== 'function') {
  ;(globalThis as any).clearImmediate = (id: any) => window.clearTimeout(id)
}

import '@common/error'
import { createApp } from 'vue'
import { invoke } from '@tauri-apps/api/core'

import './core/globalData'

import '@renderer/event'

// Components
import mountComponents from './components'

// Plugins
import initPlugins from './plugins'
import { i18nPlugin } from './plugins/i18n'

import App from './App.vue'
import router from './router'

import { getSetting, updateSetting } from './utils/ipc'
import { langList } from '@root/lang'
import type { I18n } from '@root/lang/i18n'

import { initSetting } from './store/setting'
import { themeShouldUseDarkColors } from './store'

import { saveViewPrevState } from './utils/data'
import { recordForegroundActivity } from './core/windowLifecycle'

router.afterEach((to, from) => {
  if (to.path !== from.path) {
    recordForegroundActivity('route')
  }
  if (to.path != '/songList/detail' && to.path != '/album/detail' && to.path != '/singer/detail') {
    saveViewPrevState({
      url: to.path,
      query: { ...to.query },
    })
  }
})

interface InitStatePayload {
  os?: string
  shouldUseDarkColors?: boolean
  dt?: boolean
  theme?: {
    colors?: Record<string, string>
  }
}

const applyTauriInitState = async() => {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) return
  try {
    const state = await invoke<InitStatePayload>('get_init_state')
    if (state.os) {
      document.documentElement.classList.remove('win32', 'darwin', 'linux')
      document.documentElement.classList.add(state.os)
    }
    if (typeof state.shouldUseDarkColors === 'boolean') {
      window.shouldUseDarkColors = state.shouldUseDarkColors
      themeShouldUseDarkColors.value = state.shouldUseDarkColors
    }
    if (typeof state.dt === 'boolean') {
      window.dt = state.dt
      document.documentElement.classList.remove('transparent', 'disableTransparent')
      document.documentElement.classList.add(state.dt ? 'disableTransparent' : 'transparent')
    }
    if (state.theme?.colors) {
      window.setTheme(state.theme.colors)
    }
  } catch (err) {
    console.warn('[init] get_init_state failed:', err)
  }
}

void applyTauriInitState().then(() => getSetting()).then(setting => {
  if (!setting['common.langId'] || !window.i18n.availableLocales.includes(setting['common.langId'])) {
    let langId: I18n['locale'] | null = null
    const locale = window.navigator.language.toLocaleLowerCase() as I18n['locale']
    if (window.i18n.availableLocales.includes(locale)) {
      langId = locale
    } else {
      for (const lang of langList) {
        if (lang.alternate == locale) {
          langId = lang.locale
          break
        }
      }
      langId ??= 'en-us'
    }
    setting['common.langId'] = langId
    void updateSetting({ 'common.langId': langId })
    console.log('Set lang', setting['common.langId'])
  }
  window.setLang(setting['common.langId'])
  window.i18n.setLanguage(setting['common.langId'])

  if (!setting['common.startInFullscreen'] && (document.body.clientHeight > window.screen.availHeight || document.body.clientWidth > window.screen.availWidth) && setting['common.windowSizeId'] > 1) {
    void updateSetting({ 'common.windowSizeId': 1 })
  }

  initSetting(setting)

  const app = createApp(App)
  app
    .use(router)
    .use(i18nPlugin)
  initPlugins(app)
  mountComponents(app)
  app.mount('#root')
}).catch(err => {
  console.error('[main] bootstrap failed:', err)
})
