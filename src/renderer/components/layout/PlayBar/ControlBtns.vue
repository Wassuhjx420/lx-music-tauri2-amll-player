<template>
  <div :class="$style.controlBtn">
    <common-volume-btn :pill="true" />
  </div>
</template>

<script>
export default {}
</script>

<style lang="less" module>
.controlBtn {
  flex: none;
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  gap: 6px;
}
</style>
