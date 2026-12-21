import { nextTick, onMounted, onBeforeUnmount, watch, reactive, ref } from '@common/utils/vueTools'

const OPEN_TRANSITION = 'transform var(--motion-dur-fast) var(--motion-ease-snappy), opacity var(--motion-dur-fast) var(--motion-ease-out)'
const CLOSE_TRANSITION = 'transform var(--motion-dur-quick) var(--motion-ease-exit), opacity var(--motion-dur-quick) var(--motion-ease-exit)'

export default ({ visible, location, onHide }) => {
  let show = false
  let lastOffset = '0px, 0px'
  const dom_menu = ref(null)
  const menuStyles = reactive({
    left: '0px',
    top: '0px',
    opacity: 0,
    transform: 'scale(var(--motion-scale-popover)) translate3d(0px, 0px, 0)',
    transformOrigin: '0% 0%',
    transition: OPEN_TRANSITION,
    pointerEvents: 'none',
  })

  const setPositionXY = (left, top) => {
    menuStyles.left = left - window.lx.rootOffset + 2 + 'px'
    menuStyles.top = top - window.lx.rootOffset + 'px'
  }

  const computeOffsetAndOrigin = (left, top) => {
    const menuEl = dom_menu.value
    if (!menuEl) return { offset: '0px, 0px', origin: '0% 0%' }
    const listWidth = menuEl.clientWidth
    const listHeight = menuEl.clientHeight
    const dom_container_parant = menuEl.offsetParent ?? document.getElementById('root') ?? document.body
    if (!dom_container_parant) return { offset: '0px, 0px', origin: '0% 0%' }
    const containerWidth = dom_container_parant.clientWidth
    const containerHeight = dom_container_parant.clientHeight
    const offsetWidth = containerWidth - left - listWidth
    const offsetHeight = containerHeight - top - listHeight
    let x = 0
    let y = 0
    let originX = '0%'
    let originY = '0%'
    if (containerWidth > listWidth && offsetWidth < 12) {
      x = offsetWidth - 12
      originX = '100%'
    }
    if (containerHeight > listHeight && offsetHeight < 5) {
      y = offsetHeight - 5
      originY = '100%'
    }
    return {
      offset: `${x}px, ${y}px`,
      origin: `${originX} ${originY}`,
    }
  }

  const applyOffsetXY = (left, top, snapOrigin = true) => {
    if (!show) return
    const menuEl = dom_menu.value
    setPositionXY(left, top)
    const { offset, origin } = computeOffsetAndOrigin(left, top)
    lastOffset = offset
    menuStyles.transformOrigin = origin

    if (snapOrigin && menuEl) {
      // Commit pre-open anchor offset synchronously so the menu grows smoothly from its final edge
      menuEl.style.transition = 'none'
      menuEl.style.transformOrigin = origin
      menuEl.style.transform = `scale(var(--motion-scale-popover)) translate3d(${offset}, 0)`
      menuEl.style.opacity = '0'
      menuEl.getBoundingClientRect()
      menuEl.style.transition = ''
    }

    menuStyles.transition = OPEN_TRANSITION
    menuStyles.opacity = 1
    menuStyles.transform = `scale(1) translate3d(${offset}, 0)`
    menuStyles.pointerEvents = 'auto'
  }

  const handleShow = () => {
    show = true
    if (dom_menu.value) {
      applyOffsetXY(location.value.x, location.value.y, true)
      return
    }
    nextTick(() => {
      if (show) applyOffsetXY(location.value.x, location.value.y, true)
    })
  }

  const handleHide = () => {
    show = false
    menuStyles.transition = CLOSE_TRANSITION
    menuStyles.opacity = 0
    // Keep final translation during exit so edge-flipped menus never jump back across screen
    menuStyles.transform = `scale(var(--motion-scale-close)) translate3d(${lastOffset}, 0)`
    menuStyles.pointerEvents = 'none'
  }

  const handleDocumentClick = (event) => {
    if (!show) return

    const menuEl = dom_menu.value
    if (menuEl && (event.target == menuEl || menuEl.contains(event.target))) return

    onHide()
  }

  watch(visible, val => {
    val ? handleShow() : handleHide()
  }, { immediate: true })

  watch(location, loc => {
    if (!show) {
      setPositionXY(loc.x, loc.y)
      return
    }
    applyOffsetXY(loc.x, loc.y, true)
  }, { deep: true })

  onMounted(() => {
    document.addEventListener('click', handleDocumentClick)
  })

  onBeforeUnmount(() => {
    document.removeEventListener('click', handleDocumentClick)
  })

  return {
    dom_menu,
    menuStyles,
  }
}
