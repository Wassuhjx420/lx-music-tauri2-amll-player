import { nextTick, onMounted, onBeforeUnmount, watch, reactive, ref } from '@common/utils/vueTools'


export default ({ visible, location, onHide }) => {
  const transition1 = 'transform, opacity'
  const transition2 = 'transform, opacity, top, left'
  let show = false
  const dom_menu = ref(null)
  const menuStyles = reactive({
    left: 0,
    top: 0,
    opacity: 0,
    transitionProperty: 'transform, opacity',
    transform: 'scale(.8, .7) translate(0,0)',
    pointerEvents: 'none',
  })

  const setPositionXY = (left, top) => {
    menuStyles.left = left - window.lx.rootOffset + 2 + 'px'
    menuStyles.top = top - window.lx.rootOffset + 'px'
  }

  const applyOffsetXY = (left, top) => {
    if (!show) return
    setPositionXY(left, top)
    const offset = dom_menu.value ? handleGetOffsetXY(left, top) : '0px, 0px'
    menuStyles.opacity = 1
    menuStyles.transform = `scale(1) translate(${offset})`
    menuStyles.pointerEvents = 'auto'
  }

  const handleShow = () => {
    show = true
    if (dom_menu.value) {
      applyOffsetXY(location.value.x, location.value.y)
      return
    }
    nextTick(() => {
      if (show) applyOffsetXY(location.value.x, location.value.y)
    })
  }
  const handleHide = () => {
    menuStyles.opacity = 0
    menuStyles.transform = 'scale(.8, .7) translate(0, 0)'
    menuStyles.pointerEvents = 'none'
    show = false
  }
  const handleGetOffsetXY = (left, top) => {
    const menuEl = dom_menu.value
    if (!menuEl) return '0px, 0px'
    const listWidth = menuEl.clientWidth
    const listHeight = menuEl.clientHeight
    const dom_container_parant = menuEl.offsetParent ?? document.getElementById('root') ?? document.body
    if (!dom_container_parant) return '0px, 0px'
    const containerWidth = dom_container_parant.clientWidth
    const containerHeight = dom_container_parant.clientHeight
    const offsetWidth = containerWidth - left - listWidth
    const offsetHeight = containerHeight - top - listHeight
    let x = 0
    let y = 0
    if (containerWidth > listWidth && offsetWidth < 12) {
      x = offsetWidth - 12
    }
    if (containerHeight > listHeight && offsetHeight < 5) {
      y = offsetHeight - 5
    }
    return `${x}px, ${y}px`
  }
  const handleDocumentClick = (event) => {
    if (!show) return

    const menuEl = dom_menu.value
    if (menuEl && (event.target == menuEl || menuEl.contains(event.target))) return

    if (show && menuStyles.transitionProperty != transition1) menuStyles.transitionProperty = transition1

    onHide()
  }

  watch(visible, visible => {
    visible ? handleShow() : handleHide()
  }, { immediate: true })

  watch(location, location => {
    setPositionXY(location.x, location.y)
    // nextTick(() => {
    if (show) {
      if (menuStyles.transitionProperty != transition2) menuStyles.transitionProperty = transition2
      menuStyles.transform = `scale(1) translate(${handleGetOffsetXY(location.x, location.y)})`
    }
    // })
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
