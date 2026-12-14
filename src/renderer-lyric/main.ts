import { createApp } from 'vue'
import { webFrame } from 'electron'

import { i18nPlugin } from './plugins/i18n'

import mountComponents from './components'

import App from './App.vue'

import '@root/common/error'
import { getSetting, onMainWindowInited, onSettingChanged, sendConnectMainWindowEvent } from './utils/ipc'
import { initSetting, mergeSetting } from './store/action'
import { init as initMainWindowChannel } from './core/mainWindowChannel'

window.ELECTRON_DISABLE_SECURITY_WARNINGS = process.env.ELECTRON_DISABLE_SECURITY_WARNINGS

let lyricTrimTimer: ReturnType<typeof setTimeout> | null = null
const trimLyricMemory = () => {
  try {
    webFrame.clearCache()
  } catch {}
  const gcFn = (window as unknown as { gc?: () => void }).gc
  if (typeof gcFn === 'function') {
    try { gcFn() } catch {}
  }
}
document.addEventListener('visibilitychange', () => {
  if (lyricTrimTimer != null) {
    clearTimeout(lyricTrimTimer)
    lyricTrimTimer = null
  }
  if (document.hidden) {
    lyricTrimTimer = setTimeout(() => {
      lyricTrimTimer = null
      if (document.hidden) trimLyricMemory()
    }, 3_000)
  }
})

void getSetting().then((setting) => {
  // window.lx.appSetting = setting
  // Set language automatically
  const languageId = setting['common.langId']
  if (window.i18n.locale !== languageId && languageId != null) {
    window.i18n.setLanguage(languageId)
    window.setLang(languageId)
  }

  // store.commit('setSetting', setting)
  initSetting(setting)

  onSettingChanged(({ params: setting }) => {
    // console.log('onSettingChanged', setting)
    mergeSetting(setting)
  })
  onMainWindowInited(() => {
    sendConnectMainWindowEvent()
  })
  initMainWindowChannel()

  const app = createApp(App)
  app.use(i18nPlugin)
  mountComponents(app)
  app.mount('#root')
})
