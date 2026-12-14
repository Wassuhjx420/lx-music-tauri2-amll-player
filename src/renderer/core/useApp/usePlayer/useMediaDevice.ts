import {
  onBeforeUnmount,
  watch,
} from '@common/utils/vueTools'
import { pause } from '@renderer/core/player/action'
import { dialog } from '@renderer/plugins/Dialog'
import { listAudioDevices, onAudioDeviceChanged, setMediaDeviceId } from '@renderer/plugins/player'
import { isPlay } from '@renderer/store/player/state'
import { appSetting, saveMediaDeviceId } from '@renderer/store/setting'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

const getDevices = async(): Promise<Array<{ deviceId: string, label: string }>> => {
  if (hasTauri()) {
    const devices = await listAudioDevices()
    return devices.map(d => ({ deviceId: d.deviceId, label: d.label }))
  }
  const devices = await navigator.mediaDevices.enumerateDevices()
  return devices.filter(({ kind }) => kind == 'audiooutput')
}

let isShowingTipAlert = false

export default () => {
  let prevDeviceLabel: string | null = null
  let prevDeviceId = ''

  const getMediaDevice = async(deviceId: string) => {
    const devices = await getDevices()
    let device = devices.find(device => device.deviceId === deviceId)
    if (!device) {
      deviceId = 'default'
      device = devices.find(device => device.deviceId === deviceId)
    }

    if (!device && !devices.length && !isShowingTipAlert) {
      isShowingTipAlert = true
      void dialog({
        message: window.i18n.t('media_device__empty_device_tip'),
        confirmButtonText: window.i18n.t('ok'),
      }).finally(() => {
        isShowingTipAlert = false
      })
    }
    return device ? { label: device.label, deviceId: device.deviceId } : { label: '', deviceId: '' }
  }
  const setMediaDevice = async(deviceId: string, label: string) => {
    prevDeviceLabel = label
    // console.log(device)
    setMediaDeviceId(deviceId).then(() => {
      prevDeviceId = deviceId
      saveMediaDeviceId(deviceId)
    }).catch((err: any) => {
      console.log(err)
      setMediaDeviceId('default').finally(() => {
        prevDeviceId = 'default'
        saveMediaDeviceId('default')
      })
    })
  }

  const handleDeviceChange = (label: string) => {
    // console.log(device)
    // console.log(appSetting['player.isMediaDeviceRemovedStopPlay'], isPlay.value, label, prevDeviceLabel)
    if (label != prevDeviceLabel) {
      window.app_event.playerDeviceChanged()

      if (appSetting['player.isMediaDeviceRemovedStopPlay'] && isPlay.value) {
        window.lx.isPlayedStop = true
        pause()
      }
    }
  }

  const handleMediaListChange = async() => {
    const mediaDeviceId = appSetting['player.mediaDeviceId']
    const device = await getMediaDevice(mediaDeviceId)

    handleDeviceChange(device.label)

    if (device.deviceId == mediaDeviceId) prevDeviceLabel = device.label
    else void setMediaDevice(device.deviceId, device.label)
  }

  let isListeningDeviceChange = false

  const shouldInspectDevices = () => {
    return (
      appSetting['player.mediaDeviceId'] !== 'default' ||
      appSetting['player.isMediaDeviceRemovedStopPlay']
    )
  }

  let offRustDeviceChange: (() => void) | null = null

  const startListenDeviceChange = () => {
    if (isListeningDeviceChange) return
    isListeningDeviceChange = true
    if (hasTauri()) {
      offRustDeviceChange = onAudioDeviceChanged(() => {
        void handleMediaListChange()
      })
    } else {
      // eslint-disable-next-line @typescript-eslint/no-misused-promises
      navigator.mediaDevices.addEventListener('devicechange', handleMediaListChange)
    }
  }

  const stopListenDeviceChange = () => {
    if (!isListeningDeviceChange) return
    isListeningDeviceChange = false
    if (offRustDeviceChange) {
      offRustDeviceChange()
      offRustDeviceChange = null
    }
    if (!hasTauri()) {
      // eslint-disable-next-line @typescript-eslint/no-misused-promises
      navigator.mediaDevices.removeEventListener('devicechange', handleMediaListChange)
    }
  }

  const syncDeviceInspection = (forceInspect = false) => {
    if (shouldInspectDevices()) {
      startListenDeviceChange()
      if (forceInspect || prevDeviceId !== appSetting['player.mediaDeviceId']) {
        void getMediaDevice(appSetting['player.mediaDeviceId']).then(async({ deviceId, label }) => setMediaDevice(deviceId, label))
      }
    } else {
      stopListenDeviceChange()
    }
  }

  watch(() => appSetting['player.mediaDeviceId'], (id) => {
    if (prevDeviceId == id) {
      syncDeviceInspection()
      return
    }
    if (id === 'default') {
      void setMediaDevice('default', '')
      syncDeviceInspection()
      return
    }
    syncDeviceInspection(true)
  })

  watch(() => appSetting['player.isMediaDeviceRemovedStopPlay'], () => {
    syncDeviceInspection(true)
  })

  if (shouldInspectDevices()) {
    syncDeviceInspection(true)
  }

  onBeforeUnmount(() => {
    stopListenDeviceChange()
  })
}
