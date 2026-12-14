<template>
  <material-modal
    :show="isShowChangeLog"
    max-width="620px"
    min-width="360px"
    animate-in="modalFadeIn"
    animate-out="modalFadeOut"
    @close="handleClose"
  >
    <main :class="$style.main">
      <div :class="$style.header">
        <h2>{{ appUpdateLog.title }}</h2>
        <p :class="$style.subtitle">{{ appUpdateLog.subtitle }}</p>
      </div>

      <div class="scroll select" :class="$style.content">
        <div
          v-for="(item, index) in appUpdateLog.changes"
          :key="index"
          :class="$style.item"
        >
          <div :class="$style.itemTitle">
            <span :class="$style.itemBadge">{{ index + 1 }}</span>
            <h3>{{ item.title }}</h3>
          </div>
          <p :class="$style.itemDesc">{{ item.desc }}</p>
        </div>
      </div>

      <div :class="$style.footer">
        <base-btn :class="$style.confirmBtn" @click="handleClose">我知道了</base-btn>
      </div>
    </main>
  </material-modal>
</template>

<script setup>
import { isShowChangeLog } from '@renderer/store'
import { appUpdateLog } from '@renderer/utils/updateLog'

const handleClose = () => {
  isShowChangeLog.value = false
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  position: relative;
  padding: 24px 28px 20px;
  max-height: 80vh;
  display: flex;
  flex-flow: column nowrap;
  box-sizing: border-box;
}

.header {
  flex: none;
  text-align: center;
  margin-bottom: 16px;

  h2 {
    font-size: 18px;
    font-weight: 700;
    color: var(--color-font);
    line-height: 1.4;
    margin: 0;
  }

  .subtitle {
    margin-top: 4px;
    font-size: 12px;
    color: var(--color-font-label);
  }
}

.content {
  flex: 1 1 auto;
  overflow-y: auto;
  padding-right: 6px;
  display: flex;
  flex-flow: column nowrap;
  gap: 14px;
}

.item {
  background-color: var(--color-primary-light-900-alpha-200, rgba(255, 255, 255, 0.04));
  border-radius: 6px;
  padding: 12px 14px;
  border-left: 3px solid var(--color-primary);
}

.itemTitle {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;

  .itemBadge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    font-size: 11px;
    font-weight: bold;
    background-color: var(--color-primary);
    color: var(--color-primary-font);
    line-height: 1;
    flex-shrink: 0;
  }

  h3 {
    font-size: 14px;
    font-weight: 600;
    color: var(--color-font);
    margin: 0;
    line-height: 1.4;
  }
}

.itemDesc {
  font-size: 13px;
  line-height: 1.6;
  color: var(--color-font);
  opacity: 0.88;
  margin: 0;
  text-align: justify;
}

.footer {
  flex: none;
  margin-top: 18px;
  display: flex;
  justify-content: center;

  .confirmBtn {
    min-width: 140px;
    height: 34px;
    padding: 0 24px;
    border-radius: 4px;
    font-size: 13px;
    font-weight: 500;
  }
}
</style>
