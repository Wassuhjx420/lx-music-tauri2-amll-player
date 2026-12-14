import { ref } from '@common/utils/vueTools'

export const isShowSourceModal = ref(false)
export const sourceModalPage = ref<'lyric' | 'cover'>('lyric')

export const openLyricSourceModal = () => {
  sourceModalPage.value = 'lyric'
  isShowSourceModal.value = true
}

export const openCoverSourceModal = () => {
  sourceModalPage.value = 'cover'
  isShowSourceModal.value = true
}

export const closeSourceModal = () => {
  isShowSourceModal.value = false
}
