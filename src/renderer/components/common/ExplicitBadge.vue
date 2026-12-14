<template>
  <span :class="$style.badge" class="no-select" :aria-label="$t('explicit')">E</span>
</template>

<script setup>
</script>

<style lang="less" module>
// Apple Music 那种小方块：灰底 + 背景色的字母 E。
// 尺寸全用 em，跟着所在位置的字号缩放（app 的字号是可调的），
// 也就不需要 postcss-pxtorem 介入。
.badge {
  flex: none;
  display: inline-block;
  vertical-align: middle;
  margin-left: .35em;
  font-size: .68em;
  line-height: 1;
  padding: .25em .35em;
  border-radius: .2em;
  background-color: var(--color-font-label);
  color: var(--color-main-background);
  white-space: nowrap;
}
</style>
