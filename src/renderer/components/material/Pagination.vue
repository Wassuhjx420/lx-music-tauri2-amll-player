<template>
  <div v-if="maxPage > 1" :class="$style.pagination">
    <ul>
      <li v-if="page == 1" :class="$style.disabled">
        <span>
          <ChevronLeft :size="14" :stroke-width="2.1" aria-hidden="true" />
        </span>
      </li>
      <li v-else>
        <button type="button" ignore-tip :aria-label="$t('pagination__prev')" @click="handleClick(page - 1)">
          <ChevronLeft :size="14" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </li>
      <li v-if="maxPage > btnLength && page > pageEvg+1" :class="$style.first">
        <button type="button" ignore-tip :aria-label="$t('pagination__page', { num: 1 })" @click="handleClick(1)">
          <ChevronsLeft :size="14" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </li>
      <li v-for="p in pages" :key="p" :class="{[$style.active] : p == page}">
        <span v-if="p === page" v-text="page" />
        <button v-else type="button" ignore-tip :aria-label="$t('pagination__page', { num: p })" @click="handleClick(p)" v-text="p" />
      </li>
      <li v-if="maxPage > btnLength && maxPage - page > pageEvg" :class="$style.last">
        <button type="button" ignore-tip :aria-label="$t('pagination__page', { num: maxPage })" @click="handleClick(maxPage)">
          <ChevronsRight :size="14" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </li>
      <li v-if="page == maxPage" :class="$style.disabled">
        <span>
          <ChevronRight :size="14" :stroke-width="2.1" aria-hidden="true" />
        </span>
      </li>
      <li v-else>
        <button type="button" ignore-tip :aria-label="$t('pagination__next')" @click="handleClick(page + 1)">
          <ChevronRight :size="14" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </li>
    </ul>
  </div>
</template>

<script>
import { computed } from '@common/utils/vueTools'
import { ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight } from '@lucide/vue'

export default {
  components: {
    ChevronLeft,
    ChevronRight,
    ChevronsLeft,
    ChevronsRight,
  },
  props: {
    count: {
      type: Number,
      default: 0,
    },
    limit: {
      type: Number,
      default: 10,
    },
    page: {
      type: Number,
      default: 1,
    },
    btnLength: {
      type: Number,
      default: 7,
    },
  },
  emits: ['btn-click'],
  setup(props, { emit }) {
    const maxPage = computed(() => {
      return Math.ceil(props.count / props.limit) || 1
    })
    const pageEvg = computed(() => {
      return Math.floor(props.btnLength / 2)
    })
    const pages = computed(() => {
      if (maxPage.value <= props.btnLength) return Array.from({ length: maxPage.value }, (_, i) => i + 1)
      let start = props.page - pageEvg.value > 1
        // eslint-disable-next-line @typescript-eslint/restrict-plus-operands
        ? maxPage.value - props.page < pageEvg.value + 1
          ? maxPage.value - (props.btnLength - 1)
          : props.page - pageEvg.value
        : 1
      return Array.from({ length: props.btnLength }, (_, i) => start + i)
    })

    const handleClick = (page) => {
      emit('btn-click', page)
    }

    return {
      maxPage,
      pageEvg,
      pages,
      handleClick,
    }
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.pagination {
  display: inline-block;
  background-color: var(--ym-surface);
  border: 1px solid var(--ym-line);
  border-radius: @radius-pill;
  padding: 4px 6px;
  box-shadow: none;

  ul {
    display: flex;
    flex-flow: row nowrap;
    align-items: center;
    gap: 4px;

    li {
      line-height: 1;
      display: flex;

      span,
      button {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        min-width: 28px;
        height: 28px;
        padding: 0 8px;
        border-radius: @radius-pill;
        color: var(--color-font);
        font-size: 13px;
        font-weight: 600;
        box-sizing: border-box;
        user-select: none;
        .mixin-tabular-nums();
      }

      &.active {
        span {
          background-color: var(--ym-cta-bg);
          color: var(--ym-cta-ink);
          font-weight: 600;
        }
      }

      button {
        background-color: transparent;
        border: none;
        cursor: pointer;
        outline: none;
        transition: background-color @transition-fast, color @transition-fast;

        &:hover {
          background-color: var(--ym-glass-raised);
          color: var(--ym-ink);
        }

        &:active {
          background-color: var(--ym-glass-hover);
        }
      }

      &.disabled {
        span {
          opacity: .35;
          cursor: not-allowed;
        }
      }
    }
  }
}
</style>
