import { getFontSizeWithScreen } from '@renderer/utils'
import {
  isWindowFullscreen,
  maxWindow,
  minWindow,
  onFocus,
  onSettingChanged,
  onThemeChange,
  onWindowFullscreenChange,
  openDevTools,
  quitApp,
  setFullScreen,
  showHideWindowToggle,
  startWindowDragging,
} from '@renderer/utils/ipc'
import {
  appWindowWidth,
  isFullscreen,
  themeShouldUseDarkColors,
} from '@renderer/store'
import {
  appSetting,
  isShowAnimation,
  mergeSetting,
} from '@renderer/store/setting'
import {
  isShowPlayerDetail,
} from '@renderer/store/player/state'
import {
  setShowPlayerDetail,
} from '@renderer/store/player/action'

import {
  onBeforeUnmount,
  watch,
} from '@common/utils/vueTools'
// import { isLinux, isProd } from '@common/utils'
import { openUrl } from '@common/utils/electron'
import { HOTKEY_COMMON } from '@common/hotKey'
import { useRouter } from '@common/utils/vueRouter'
import { applyYmTheme } from '@renderer/utils/ymTheme'
import { clearDownKeys } from '@renderer/event'

const handle_key_down = ({ event, type, key }: LX.KeyDownEevent) => {
  // console.log(key)
  if (key != 'escape' || !event || event.repeat || type == 'up' || window.lx.isEditingHotKey || (event.target as HTMLElement)?.classList.contains('ignore-esc') || event.lx_handled) return
  if ((event.target as HTMLElement).tagName != 'INPUT') {
    if (isFullscreen.value) {
      event.lx_handled = true
      void setFullScreen(false).then(fullscreen => {
        isFullscreen.value = fullscreen
      })
    } else if (isShowPlayerDetail.value) {
      event.lx_handled = true
      setShowPlayerDetail(false)
    }
    return
  }
  (event.target as HTMLInputElement).value = ''
  ;(event.target as HTMLInputElement).blur()
  event.lx_handled = true
}

const handleBodyClick = (event: MouseEvent) => {
  if ((event?.target as HTMLElement)?.tagName != 'A') return
  if ((event?.target as HTMLAnchorElement).host == window.location.host) return
  event.preventDefault()
  if (/^https?:\/\//.test((event?.target as HTMLAnchorElement).href)) void openUrl((event?.target as HTMLAnchorElement).href)
}
const handle_open_devtools = () => {
  openDevTools()
}
const handle_fullscreen = (event: LX.KeyDownEevent) => {
  let fullscreen = !isFullscreen.value
  if (typeof event == 'boolean') {
    fullscreen = event
  } else if (event.event?.repeat) return
  void setFullScreen(fullscreen).then(fullscreen => {
    isFullscreen.value = fullscreen
  })
}
const handle_selection = (event: LX.KeyDownEevent) => {
  event.event?.preventDefault()
}

const handleGlobalContextMenu = (event: MouseEvent) => {
  // Suppress WebView2's native browser menu while keeping capture/bubble propagation for custom Vue menus.
  event.preventDefault()
}

const DRAG_CLICKABLE_TAGS = new Set([
  'A',
  'BUTTON',
  'INPUT',
  'SELECT',
  'TEXTAREA',
  'LABEL',
  'SUMMARY',
  'VIDEO',
  'AUDIO',
])
const DRAG_INTERACTIVE_ROLES = new Set([
  'button',
  'link',
  'menuitem',
  'tab',
  'checkbox',
  'radio',
  'switch',
  'option',
  'slider',
])

const isDragBlockedElement = (el: HTMLElement): boolean => {
  if (DRAG_CLICKABLE_TAGS.has(el.tagName)) return true
  if (el.hasAttribute('contenteditable') && el.getAttribute('contenteditable') !== 'false') return true
  if (el.hasAttribute('tabindex') && el.getAttribute('tabindex') !== '-1') return true
  const role = el.getAttribute('role')
  if (role && DRAG_INTERACTIVE_ROLES.has(role)) return true
  if (el.classList.contains('select')) return true
  return false
}

const resolveDragAction = (event: MouseEvent): { allowDrag: boolean, allowDblClick: boolean } => {
  const path = event.composedPath()
  const target = path[0]
  let allowDblClick = true
  let hasDblClickOverride = false

  for (const node of path) {
    if (!(node instanceof HTMLElement)) continue
    if (!hasDblClickOverride) {
      const dblAttr = node.getAttribute('data-tauri-drag-dblclick')
      if (dblAttr === 'false') {
        allowDblClick = false
        hasDblClickOverride = true
      } else if (dblAttr === 'true') {
        allowDblClick = true
        hasDblClickOverride = true
      }
    }

    const attr = node.getAttribute('data-tauri-drag-region')
    if (attr === 'false') return { allowDrag: false, allowDblClick: false }
    if (isDragBlockedElement(node) && attr === null) return { allowDrag: false, allowDblClick: false }
    if (node.classList.contains('scroll') && node.scrollHeight > node.clientHeight) {
      const rect = node.getBoundingClientRect()
      if (event.clientX >= rect.right - 14) return { allowDrag: false, allowDblClick: false }
    }
    if (attr === 'deep') return { allowDrag: true, allowDblClick }
    if ((attr === '' || attr === 'true') && node === target) return { allowDrag: true, allowDblClick }
  }
  return { allowDrag: false, allowDblClick: false }
}

const handleWindowDragMouseDown = (event: MouseEvent) => {
  if (event.button !== 0 || isFullscreen.value) return
  if (event.detail !== 1 && event.detail !== 2) return
  // Preserve 5px outer resize edge in non-fullscreen windowed mode
  if (
    event.clientX <= 5 ||
    event.clientY <= 5 ||
    event.clientX >= window.innerWidth - 5 ||
    event.clientY >= window.innerHeight - 5
  ) {
    return
  }
  const { allowDrag, allowDblClick } = resolveDragAction(event)
  if (!allowDrag) return

  event.preventDefault()
  event.stopImmediatePropagation()
  if (event.detail === 2) {
    if (allowDblClick) maxWindow()
    return
  }
  startWindowDragging()
}

export default () => {
  const router = useRouter()
  let lastWindowWidth = 0
  let lastFontSizeStr = ''
  let fontSizeRaf = 0

  const handleFocusSearch = () => {
    const focusInput = () => {
      document.querySelector<HTMLInputElement>('[data-ym-search-input]')?.focus()
    }
    if (router.currentRoute.value.path !== '/search') {
      void router.push('/search').then(() => {
        setTimeout(focusInput, 80)
      })
    } else {
      focusInput()
    }
  }

  const applyFontSize = () => {
    const winW = window.innerWidth
    if (winW === lastWindowWidth) return
    lastWindowWidth = winW
    appWindowWidth.value = winW
    const fontSize = getFontSizeWithScreen(winW, appSetting['common.fontSize'])
    const nextStr = `${fontSize}px`
    if (nextStr !== lastFontSizeStr) {
      lastFontSizeStr = nextStr
      document.documentElement.style.fontSize = nextStr
    }
  }

  const scheduleFontSize = () => {
    if (!lastFontSizeStr) {
      applyFontSize()
      return
    }
    if (fontSizeRaf) return
    fontSizeRaf = requestAnimationFrame(() => {
      fontSizeRaf = 0
      applyFontSize()
    })
  }

  watch(isFullscreen, val => {
    if (val) {
      document.documentElement.classList.remove(window.dt ? 'disableTransparent' : 'transparent')
      document.documentElement.classList.add('fullscreen')
    } else {
      document.documentElement.classList.remove('fullscreen')
      document.documentElement.classList.add(window.dt ? 'disableTransparent' : 'transparent')
    }
    scheduleFontSize()
  }, {
    immediate: true,
  })
  void isWindowFullscreen().then(fullscreen => {
    if (isFullscreen.value !== fullscreen) isFullscreen.value = fullscreen
  })

  watch(isShowAnimation, val => {
    if (val) {
      if (document.documentElement.classList.contains('disableAnimation')) {
        document.documentElement.classList.remove('disableAnimation')
      }
    } else {
      if (!document.documentElement.classList.contains('disableAnimation')) {
        document.documentElement.classList.add('disableAnimation')
      }
    }
  }, {
    immediate: true,
  })

  const rFullscreen = onWindowFullscreenChange(({ params: fullscreen }) => {
    if (isFullscreen.value !== fullscreen) isFullscreen.value = fullscreen
  })

  const rSetConfig = onSettingChanged(({ params: setting }) => {
    // console.log(config)
    mergeSetting(setting)
    window.app_event.configUpdate(setting)
  })

  const rFocus = onFocus(() => {
    clearDownKeys()
  })

  applyYmTheme()

  const rThemeChange = onThemeChange(({ params: setting }) => {
    themeShouldUseDarkColors.value = setting.shouldUseDarkColors
    window.shouldUseDarkColors = setting.shouldUseDarkColors
    applyYmTheme()
  })

  window.key_event.on(HOTKEY_COMMON.min.action, minWindow)
  window.key_event.on(HOTKEY_COMMON.hide_toggle.action, showHideWindowToggle)
  window.key_event.on(HOTKEY_COMMON.close.action, quitApp)
  window.key_event.on(HOTKEY_COMMON.focusSearchInput.action, handleFocusSearch)

  window.app_event.on('keyDown', handle_key_down)
  window.key_event.on('key_mod+f12_down', handle_open_devtools)
  window.key_event.on('key_f11_down', handle_fullscreen)
  window.key_event.on('key_mod+a_down', handle_selection)
  document.body.addEventListener('click', handleBodyClick, true)
  window.addEventListener('contextmenu', handleGlobalContextMenu, true)
  window.addEventListener('mousedown', handleWindowDragMouseDown, true)
  window.addEventListener('resize', scheduleFontSize)

  onBeforeUnmount(() => {
    if (fontSizeRaf) {
      cancelAnimationFrame(fontSizeRaf)
      fontSizeRaf = 0
    }
    window.key_event.off(HOTKEY_COMMON.min.action, minWindow)
    window.key_event.off(HOTKEY_COMMON.hide_toggle.action, showHideWindowToggle)
    window.key_event.off(HOTKEY_COMMON.close.action, quitApp)
    window.key_event.off(HOTKEY_COMMON.focusSearchInput.action, handleFocusSearch)

    window.app_event.off('keyDown', handle_key_down)
    window.key_event.off('key_mod+f12_down', handle_open_devtools)
    window.key_event.off('key_f11_down', handle_fullscreen)
    window.key_event.off('key_mod+a_down', handle_selection)
    document.body.removeEventListener('click', handleBodyClick, true)
    window.removeEventListener('contextmenu', handleGlobalContextMenu, true)
    window.removeEventListener('mousedown', handleWindowDragMouseDown, true)
    window.removeEventListener('resize', scheduleFontSize)
    rFullscreen()
    rSetConfig()
    rFocus()
    rThemeChange()
  })
}
