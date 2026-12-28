<template>
  <material-modal :show="false" max-width="60%" @close="handleClose">
    <main v-if="versionInfo.isLatest" :class="$style.main">
      <h2>🎉 已是最新版本 🎉</h2>
      <div class="scroll select" :class="$style.info">
        <div :class="$style.current">
          <h3>最新版本：{{ versionInfo.newVersion?.version }}</h3>
          <h3>当前版本：{{ versionInfo.version }}</h3>
          <h3>版本变化：</h3>
          <pre :class="$style.desc" v-text="versionInfo.newVersion?.desc"></pre>
        </div>
      </div>
      <div :class="$style.footer">
        <div :class="$style.btns">
          <base-btn v-if="versionInfo.status == 'checking'" :class="$style.btn" disabled>检查更新中...</base-btn>
          <base-btn v-else :class="$style.btn" @click="handleCheckUpdate">重新检查更新</base-btn>
        </div>
      </div>
    </main>
    <main v-else-if="versionInfo.isUnknown" :class="$style.main">
      <h2>❓ 获取最新版本信息失败 ❓</h2>
      <div class="scroll select" :class="$style.info">
        <div :class="$style.current">
          <h3>当前版本：{{ versionInfo.version }}</h3>
          <div :class="$style.desc">
            <p>更新信息获取失败，可能是无法访问 GitHub 导致的，请手动检查更新！</p>
            <p>检查方法：打开<base-btn min aria-label="点击打开" @click="handleOpenUrl('https://github.com/lyswhut/lx-music-desktop/releases')">软件发布页</base-btn>，查看「Latest」发布的<strong>版本号</strong>与当前版本({{ versionInfo.version }})对比是否一致。</p>
            <p>若一致则不必理会该弹窗，直接关闭即可；否则请手动下载新版本更新。</p>
          </div>
        </div>
      </div>
      <div :class="$style.footer">
        <div :class="$style.btns">
          <base-btn v-if="versionInfo.status == 'error'" :class="$style.btn2" @click="handleCheckUpdate">重新检查更新</base-btn>
          <base-btn v-else :class="$style.btn2" disabled>检查更新中...</base-btn>
          <base-btn :disabled="disabledIgnoreFailBtn" :class="$style.btn2" @click="handleIgnoreFailTipClick">一个星期内不再提醒</base-btn>
        </div>
      </div>
    </main>
    <main v-else-if="versionInfo.status == 'downloaded'" :class="$style.main">
      <h2>🚀程序更新🚀</h2>
      <div class="scroll select" :class="$style.info">
        <div :class="$style.current">
          <h3>最新版本：{{ versionInfo.newVersion?.version }}</h3>
          <h3>当前版本：{{ versionInfo.version }}</h3>
          <h3>版本变化：</h3>
          <pre :class="$style.desc" v-text="versionInfo.newVersion?.desc"></pre>
        </div>
        <div v-if="history.length" :class="[$style.history, $style.desc]">
          <h3>历史版本：</h3>
          <div v-for="(ver, index) in history" :key="index" :class="$style.item">
            <h4>v{{ ver.version }}</h4>
            <pre v-text="ver.desc"></pre>
          </div>
        </div>
      </div>
      <div :class="$style.footer">
        <div :class="$style.desc">
          <p>新版本已下载完毕，</p>
          <p>你可以选择<strong>立即重启更新</strong>或稍后<strong>关闭程序时</strong>自动更新~</p>
        </div>
        <div :class="$style.btns">
          <base-btn :class="$style.btn" @click="handleRestartClick">立即重启更新</base-btn>
        </div>
      </div>
    </main>
    <main v-else :class="$style.main">
      <h2>🌟发现新版本🌟</h2>
      <div class="scroll select" :class="$style.info">
        <div :class="$style.current">
          <h3>最新版本：{{ versionInfo.newVersion?.version }}</h3>
          <h3>当前版本：{{ versionInfo.version }}</h3>
          <h3>版本变化：</h3>
          <pre :class="$style.desc" v-text="versionInfo.newVersion?.desc"></pre>
        </div>
        <div v-if="history.length" :class="[$style.history, $style.desc]">
          <h3>历史版本：</h3>
          <div v-for="(ver, index) in history" :key="index" :class="$style.item">
            <h4>v{{ ver.version }}</h4>
            <pre v-text="ver.desc"></pre>
          </div>
        </div>
      </div>
      <div :class="$style.footer">
        <div :class="$style.desc">
          <p>发现有新版本啦，你可以选择自动更新或手动更新。</p>
          <p>手动更新可以去&nbsp;<strong class="hover underline" aria-label="点击打开" @click="handleOpenUrl('https://github.com/lyswhut/lx-music-desktop/releases')">软件发布页</strong>下载。</p>
          <p>若遇到问题可以阅读<strong class="hover underline" aria-label="点击打开" @click="handleOpenUrl('https://lyswhut.github.io/lx-music-doc/desktop/faq')">桌面版常见问题</strong>。</p>
          <p v-if="progress">当前下载进度：{{ progress }}</p>
          <p v-else>&nbsp;</p>
        </div>
        <div :class="$style.btns">
          <base-btn :class="$style.btn2" @click="handleIgnoreClick">{{ isIgnored ? '取消忽略' : '忽略更新该版本' }}</base-btn>
          <base-btn v-if="versionInfo.status == 'downloading'" :class="$style.btn2" disabled>下载更新中...</base-btn>
          <base-btn v-else :class="$style.btn2" @click="handleDownloadClick">下载更新</base-btn>
        </div>
      </div>
    </main>
  </material-modal>
</template>

<script>
import { compareVer, sizeFormate } from '@common/utils'
import { openUrl, clipboardWriteText } from '@common/utils/electron'
import { dialog } from '@renderer/plugins/Dialog'
import { versionInfo } from '@renderer/store'
import { getIgnoreVersion, saveIgnoreVersion, quitUpdate, downloadUpdate, checkUpdate } from '@renderer/utils/ipc'

export default {
  setup() {
    return {
      versionInfo,
    }
  },
  data() {
    return {
      ignoreVersion: null,
      disabledIgnoreFailBtn: true,
    }
  },
  computed: {
    history() {
      if (!this.versionInfo.newVersion?.history) return []
      let arr = []
      let currentVer = this.versionInfo.version
      this.versionInfo.newVersion?.history.forEach(ver => {
        if (compareVer(currentVer, ver.version) < 0) arr.push(ver)
      })

      return arr
    },
    progress() {
      return this.versionInfo.status == 'downloading'
        ? this.versionInfo.downloadProgress
          ? `${this.versionInfo.downloadProgress.percent.toFixed(2)}% - ${sizeFormate(this.versionInfo.downloadProgress.transferred)}/${sizeFormate(this.versionInfo.downloadProgress.total)} - ${sizeFormate(this.versionInfo.downloadProgress.bytesPerSecond)}/s`
          : '处理更新中...'
        : ''
    },
    isIgnored() {
      return this.ignoreVersion == this.versionInfo.newVersion?.version
    },
  },
  created() {
    void getIgnoreVersion().then(version => {
      this.ignoreVersion = version
    })
    this.disabledIgnoreFailBtn = Date.now() - parseInt(localStorage.getItem('update__check_failed_tip') ?? '0') < 7 * 86400000
  },
  methods: {
    handleClose() {
      versionInfo.showModal = false
    },
    handleOpenUrl(url) {
      void openUrl(url)
    },
    handleRestartClick(event) {
      this.handleClose()
      event.target.disabled = true
      quitUpdate()
    },
    handleCopy(text) {
      clipboardWriteText(text)
    },
    async handleIgnoreClick() {
      if (this.isIgnored) {
        saveIgnoreVersion(this.ignoreVersion = null)
        return
      }

      if (this.history.length >= 2) {
        if (await dialog.confirm({
          message: window.i18n.t('update__ignore_tip', { num: this.history.length + 1 }),
          cancelButtonText: window.i18n.t('update__ignore_cancel'),
          confirmButtonText: window.i18n.t('update__ignore_confirm'),
        })) {
          setTimeout(() => {
            void dialog({
              message: window.i18n.t('update__ignore_confirm_tip'),
              confirmButtonText: window.i18n.t('update__ignore_confirm_tip_confirm'),
            })
          }, 500)
          return
        }
      }
      saveIgnoreVersion(this.ignoreVersion = this.versionInfo.newVersion?.version)
      // saveIgnoreVersion(this.versionInfo.newVersion?.version)
      // this.handleClose()
    },
    handleDownloadClick() {
      if (this.isIgnored) saveIgnoreVersion(this.ignoreVersion = null)
      versionInfo.status = 'downloading'
      downloadUpdate()
    },
    handleCheckUpdate() {
      if (this.isIgnored) saveIgnoreVersion(this.ignoreVersion = null)
      versionInfo.status = 'checking'
      versionInfo.reCheck = true
      checkUpdate()
    },
    handleIgnoreFailTipClick() {
      localStorage.setItem('update__check_failed_tip', Date.now().toString())
      this.disabledIgnoreFailBtn = true
    },
  },
}
</script>


<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  position: relative;
  padding: 15px 0;
  // max-width: 450px;
  min-width: 300px;
  display: flex;
  flex-flow: column nowrap;
  justify-content: center;
  overflow: hidden;
  // overflow-y: auto;
  * {
    box-sizing: border-box;
  }
  h2 {
    flex: 0 0 none;
    font-size: 16px;
    color: var(--color-font);
    line-height: 1.3;
    text-align: center;
    margin-bottom: 15px;
  }
  h3 {
    font-size: 14px;
    line-height: 1.3;
  }
  pre {
    white-space: pre-wrap;
    text-align: justify;
    margin-top: 10px;
  }
}

.info {
  flex: 1 1 auto;
  font-size: 14px;
  line-height: 1.5;
  overflow-y: auto;
  height: 100%;
  padding: 0 15px;
}
.current {
  > p {
    padding-left: 15px;
  }
}

.desc {
  h3, h4 {
    font-weight: bold;
  }
  h3 {
    padding: 5px 0 3px;
  }
  ul {
    list-style: initial;
    padding-inline-start: 30px;
  }
  p {
    font-size: 14px;
    line-height: 1.5;
  }
}

.history {
  h3 {
    padding-top: 15px;
  }

  .item {
    h3 {
      padding: 5px 0 3px;
    }
    padding: 0 15px;
    + .item {
      padding-top: 15px;
    }
    h4 {
      font-weight: 700;
    }
    > p {
      padding-left: 15px;
    }
  }

}
.footer {
  flex: 0 0 none;
  padding: 0 15px;
  .desc {
    padding-top: 10px;
    font-size: 13px;
    color: var(--color-primary-font);
    line-height: 1.25;

    p {
      font-size: 13px;
      color: var(--color-primary-font);
      line-height: 1.25;
    }
  }
}
.btns {
  display: flex;
  flex-flow: row nowrap;
  gap: 15px;
}

.btn {
  margin-top: 10px;
  display: block;
  width: 100%;
}
.btn2 {
  margin-top: 10px;
  display: block;
  width: 50%;
}

</style>

