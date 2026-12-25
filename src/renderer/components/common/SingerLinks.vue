<template>
  <!--
    分隔符写成插值紧贴着 <span，中间不能留换行：标签之间的换行会被渲染成一个空格，
    变成「歌手A、 歌手B」。分隔符必须是真文本而不是 ::before，
    否则整列复制出来会粘成「歌手A歌手B」。
  -->
  <template v-for="(item, index) in names" :key="item + '__' + index">{{ index ? '、' : '' }}<span
    :class="['select', clickable ? 'singer-link' : '']"
    :aria-label="item"
    ignore-tip
    @click.stop="handleClick(item)"
  >{{ item }}</span></template>
  <span v-if="!names.length" class="select" :aria-label="singer" ignore-tip>{{ singer }}</span>
</template>

<script setup>
import { computed } from '@common/utils/vueTools'
import useSingerLink, { canOpenSinger, splitSingers } from '@renderer/utils/useSingerLink'

const props = defineProps({
  source: {
    type: String,
    default: '',
  },
  singer: {
    type: String,
    default: '',
  },
})
const emit = defineEmits(['navigate'])

const { toSinger } = useSingerLink()

// 拆开逐个渲染，每个歌手各自可点。行模板重复了 4 处，
// 拆分逻辑放组件里，免得复制 4 遍走样。
const names = computed(() => splitSingers(props.singer))
// 能不能点只取决于源，同一行里所有歌手是一致的，不用逐个算
const clickable = computed(() => canOpenSinger(props.source, props.singer))

const handleClick = (name) => {
  if (!clickable.value) return
  emit('navigate', name)
  toSinger(props.source, name)
}
</script>
