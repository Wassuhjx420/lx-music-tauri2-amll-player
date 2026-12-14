import { getLastStartInfo, saveLastStartInfo } from '@renderer/utils/ipc'
import { isShowChangeLog, versionInfo } from '@renderer/store'
import { appSetting } from '@renderer/store/setting'
import { appUpdateLogText } from '@renderer/utils/updateLog'

export default () => {
  versionInfo.status = 'idle'
  versionInfo.isLatest = true
  versionInfo.isUnknown = false
  versionInfo.showModal = false
  isShowChangeLog.value = false
  versionInfo.newVersion = {
    version: versionInfo.version,
    desc: appUpdateLogText,
  }

  void getLastStartInfo().then((lastVersion) => {
    const currentVersion = process.versions.app
    // Not first startup of this version -> do not show modal
    if (lastVersion == currentVersion) return

    // First startup of this new version! Record immediately so it only pops up once.
    saveLastStartInfo(currentVersion)

    if (appSetting['common.showChangeLog']) {
      setTimeout(() => {
        isShowChangeLog.value = true
      }, 500)
    }
  })
}
