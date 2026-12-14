import { debounce } from '@common/utils/common'
let isAutoHide = false
let isCursorHidden = false
let event = null
let isMouseDown = false

const CURSOR_HIDE_CLASS = 'lx-cursor-hidden'
const CURSOR_HIDE_STYLE_ID = 'lx-cursor-hide-style'

const ensureCursorHideStyle = () => {
  if (document.getElementById(CURSOR_HIDE_STYLE_ID)) return
  const style = document.createElement('style')
  style.id = CURSOR_HIDE_STYLE_ID
  style.textContent = `body.${CURSOR_HIDE_CLASS}, body.${CURSOR_HIDE_CLASS} * { cursor: none !important; }`
  document.head.appendChild(style)
}

const isControl = dom => {
  if (!dom || dom === document.body) return false
  if (dom.getAttribute('aria-label') || dom.tagName == 'BUTTON') return true
  return isControl(dom.parentNode)
}

const hideCursor = () => {
  if (!isAutoHide || isMouseDown) return
  if (event && isControl(document.elementFromPoint(event.clientX, event.clientY))) return

  ensureCursorHideStyle()
  document.body.classList.add(CURSOR_HIDE_CLASS)
  isCursorHidden = true
}
const showCursor = () => {
  if (!isCursorHidden) return
  document.body.classList.remove(CURSOR_HIDE_CLASS)
  isCursorHidden = false
}

const startTimeout = debounce(hideCursor, 3000)

const handleMouseMove = (_event) => {
  event = _event
  startTimeout()
  showCursor()
}

const handleMouseDown = () => {
  isMouseDown = true
  showCursor()
}
const handleMouseUp = () => {
  isMouseDown = false
  startTimeout()
}

export const registerAutoHideMounse = () => {
  if (isAutoHide) return
  isAutoHide = true
  ensureCursorHideStyle()
  document.body.addEventListener('mousemove', handleMouseMove)
  document.body.addEventListener('mousedown', handleMouseDown)
  document.body.addEventListener('mouseup', handleMouseUp)
  startTimeout()
}

export const unregisterAutoHideMounse = () => {
  if (!isAutoHide) return
  isAutoHide = false
  document.body.removeEventListener('mousemove', handleMouseMove)
  document.body.removeEventListener('mousedown', handleMouseDown)
  document.body.removeEventListener('mouseup', handleMouseUp)
  showCursor()
}
