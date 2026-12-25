import tips from './Tips'

let instance
let prevTips
let prevX = 0
let prevY = 0
let isDraging = false
let showTimer = null

const NON_TIP_TAGS = new Set([
  'NAV',
  'INPUT',
  'TEXTAREA',
  'SELECT',
  'FORM',
  'SECTION',
  'HEADER',
  'FOOTER',
  'MAIN',
  'ASIDE',
  'UL',
  'OL',
  'TABLE',
  'DIALOG',
])

const NON_TIP_ROLES = new Set([
  'tablist',
  'radiogroup',
  'group',
  'slider',
  'navigation',
  'listbox',
  'menu',
  'menubar',
  'dialog',
  'alertdialog',
  'toolbar',
  'region',
  'search',
  'tabpanel',
  'scrollbar',
])

const isNonTipElement = el => {
  if (!el || el.nodeType !== 1) return true
  if (NON_TIP_TAGS.has(el.tagName)) return true
  const role = el.getAttribute('role')
  if (role && NON_TIP_ROLES.has(role)) return true
  return false
}

const isRedundantVisibleText = (el, text) => {
  if (!el || !text) return false
  const visible = (el.textContent || '').trim()
  if (!visible || visible !== text) return false
  return el.scrollWidth <= el.clientWidth + 1 && el.scrollHeight <= el.clientHeight + 1
}

const sanitizeTipElement = el => {
  if (!el || typeof el.getAttribute !== 'function') return
  if (el.hasAttribute('title')) {
    const titleVal = el.getAttribute('title')
    el.removeAttribute('title')
    if (titleVal && !el.getAttribute('aria-label') && el.getAttribute('ignore-tip') == null) {
      el.setAttribute('aria-label', titleVal)
    }
  }
}

const isIgnoredScope = el => {
  if (!el || typeof el.closest !== 'function') return false
  return Boolean(el.closest('[ignore-tip], [data-tooltip-group]'))
}

const getTipText = el => {
  if (!el || typeof el.getAttribute !== 'function') return null
  sanitizeTipElement(el)
  if (el.getAttribute('ignore-tip') != null || isNonTipElement(el)) return null
  const text = el.getAttribute('aria-label')?.trim()
  if (!text || isRedundantVisibleText(el, text)) return null
  return text
}

const getTips = el => {
  if (!el || el.nodeType !== 1 || isIgnoredScope(el)) return null
  let curr = el
  while (curr && curr !== document.documentElement && curr !== document.body) {
    const text = getTipText(curr)
    if (text) return text
    curr = curr.parentNode
  }
  return null
}

const clearShowTimer = () => {
  if (showTimer != null) {
    clearTimeout(showTimer)
    showTimer = null
  }
}

const scheduleShowTips = (targetRef, x, y) => {
  clearShowTimer()
  showTimer = setTimeout(() => {
    showTimer = null
    if (isDraging) return
    const target = targetRef?.deref()
    if (!target || !target.isConnected) return
    const msg = getTips(target)?.trim()
    if (!msg) return
    prevTips = msg
    instance = tips({
      message: msg,
      autoCloseTime: 10000,
      position: {
        top: y + 12,
        left: x + 8,
      },
    }, {
      beforeClose(closeInstance) {
        if (instance !== closeInstance) return
        prevTips = null
        instance = null
      },
    })
  }, 400)
}

const hideTips = () => {
  clearShowTimer()
  if (!instance) return
  instance.cancel()
}

const setTips = msg => {
  if (!instance) return
  instance.setTips(msg)
}

const toWeakTarget = el => (typeof WeakRef !== 'undefined' && el ? new WeakRef(el) : null)

const updateTips = event => {
  if (isDraging) return
  const targetRef = toWeakTarget(event.target)
  const x = event.x
  const y = event.y
  if (!instance) {
    scheduleShowTips(targetRef, x, y)
    return
  }
  setTimeout(() => {
    const target = targetRef?.deref()
    if (!target || !target.isConnected) return
    const msg = getTips(target)
    if (!msg || prevTips === msg) return
    setTips(msg)
    prevTips = msg
  })
}

setTimeout(() => {
  const sanitizeTree = target => {
    let curr = target
    while (curr && curr !== document.documentElement && curr !== document.body) {
      if (curr.nodeType === 1) sanitizeTipElement(curr)
      curr = curr.parentNode
    }
  }

  document.body.addEventListener('pointerover', event => {
    sanitizeTree(event.target)
  }, { capture: true, passive: true })

  document.body.addEventListener('mouseover', event => {
    sanitizeTree(event.target)
  }, { capture: true, passive: true })

  document.body.addEventListener('mousemove', event => {
    if ((event.x == prevX && event.y == prevY) || isDraging) return
    prevX = event.x
    prevY = event.y
    hideTips()
    scheduleShowTips(toWeakTarget(event.target), event.x, event.y)
  })

  document.body.addEventListener('pointerdown', hideTips, { capture: true, passive: true })
  document.body.addEventListener('click', updateTips)
  document.body.addEventListener('contextmenu', updateTips)

  window.addEventListener('blur', hideTips)
  window.app_event.on('focus', () => {
    hideTips()
  })
  window.app_event.on('dragStart', () => {
    isDraging = true
    hideTips()
  })
  window.app_event.on('dragEnd', () => {
    isDraging = false
  })
})
