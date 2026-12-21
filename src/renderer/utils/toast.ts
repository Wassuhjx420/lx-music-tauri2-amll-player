import { reactive } from '@common/utils/vueTools'

export const toastState = reactive<{
  visible: boolean
  message: string
  seq: number
}>({
  visible: false,
  message: '',
  seq: 0,
})

let dismissTimer: ReturnType<typeof setTimeout> | null = null

export function showToast(message: string, duration = 1800): void {
  const text = message.trim()
  if (!text) return
  if (dismissTimer != null) {
    clearTimeout(dismissTimer)
    dismissTimer = null
  }
  toastState.message = text
  toastState.seq++
  toastState.visible = true
  dismissTimer = setTimeout(() => {
    dismissTimer = null
    toastState.visible = false
  }, duration)
}

export function hideToast(): void {
  if (dismissTimer != null) {
    clearTimeout(dismissTimer)
    dismissTimer = null
  }
  toastState.visible = false
}
