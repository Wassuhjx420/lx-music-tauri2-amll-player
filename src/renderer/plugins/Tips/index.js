import tips from './Tips'
import { debounce } from '@common/utils'

let instance
let prevTips
let prevX = 0
let prevY = 0
let isDraging = false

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

const getTipText = el => {
  if (!el || typeof el.getAttribute !== 'function') return null
  sanitizeTipElement(el)
  return el.getAttribute('ignore-tip') == null ? el.getAttribute('aria-label') : null
}

const getTips = el => {
  let curr = el
  while (curr && curr !== document.documentElement && curr !== document.body) {
    const text = getTipText(curr)
    if (text) return text
    curr = curr.parentNode
  }
  return null
}

const showTips = debounce((targetRef, x, y) => {
  if (isDraging) return
  const target = targetRef?.deref()
  if (!target || !target.isConnected) return
  let msg = getTips(target)?.trim()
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

const hideTips = () => {
  if (!instance) return
  instance.cancel()
}

const setTips = tips => {
  if (!instance) return
  instance.setTips(tips)
}

const toWeakTarget = el => (typeof WeakRef !== 'undefined' && el ? new WeakRef(el) : null)

const updateTips = event => {
  if (isDraging) return
  const targetRef = toWeakTarget(event.target)
  const x = event.x
  const y = event.y
  if (!instance) return showTips(targetRef, x, y)
  setTimeout(() => {
    const target = targetRef?.deref()
    if (!target || !target.isConnected) return
    let msg = getTips(target)
    if (!msg || prevTips === msg) return
    setTips(msg)
    prevTips = msg
  })
}

setTimeout(() => {
  document.body.addEventListener('mouseover', event => {
    const el = event.target
    if (el && el.nodeType === 1) sanitizeTipElement(el)
  }, { capture: true, passive: true })

  document.body.addEventListener('mousemove', event => {
    if ((event.x == prevX && event.y == prevY) || isDraging) return
    prevX = event.x
    prevY = event.y
    hideTips()
    showTips(toWeakTarget(event.target), event.x, event.y)
  })

  document.body.addEventListener('click', updateTips)

  document.body.addEventListener('contextmenu', updateTips)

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
