<template>
  <material-modal :show="props.modelValue" :close-btn="false" bg-close max-width="calc(100vw - 32px)" @close="emit('update:model-value', false)" @after-enter="$refs.input?.focus()">
    <main :class="$style.main">
      <header :class="$style.header">
        <h2 :class="$style.title">{{ $t('songlist__import_input_title') }}</h2>
        <button type="button" :class="$style.closeBtn" :aria-label="$t('close')" @click="emit('update:model-value', false)">
          <X :size="16" :stroke-width="2.1" aria-hidden="true" />
        </button>
      </header>

      <div :class="$style.body">
        <div :class="$style.inputContent">
          <base-selection v-model="source" :class="$style.select" :list="props.sourceList" item-key="id" item-name="name" />
          <input
            ref="input"
            v-model.trim="text"
            type="text"
            :class="$style.input"
            :placeholder="$t('songlist__import_input_tip')"
            ignore-tip
            @keyup.enter="handleSubmit"
          >
        </div>

        <div :class="$style.tips">
          <ul>
            <li>{{ $t('songlist__import_input_tip_1') }}</li>
            <li>{{ $t('songlist__import_input_tip_2') }}</li>
            <li>{{ $t('songlist__import_input_tip_3') }}</li>
            <li>
              {{ $t('songlist__import_input_tip_4') }}
              <span
                class="hover underline"
                aria-label="https://lyswhut.github.io/lx-music-doc/desktop/faq/cannot-open-songlist"
                @click="openUrl('https://lyswhut.github.io/lx-music-doc/desktop/faq/cannot-open-songlist')"
              >FAQ</span>
            </li>
          </ul>
        </div>
      </div>

      <footer :class="$style.footer">
        <button type="button" :class="$style.cancelBtn" @click="emit('update:model-value', false)">{{ $t('cancel_button_text') }}</button>
        <button type="button" :class="$style.confirmBtn" :disabled="!text.length" @click="handleSubmit">{{ $t('songlist__import_input_btn_confirm') }}</button>
      </footer>
    </main>
  </material-modal>
</template>

<script setup>
import { openSongListInputInfo } from '@renderer/store/songList/state'
import { setOpenSongListInputInfo } from '@renderer/store/songList/action'
import { ref, watch } from '@common/utils/vueTools'
import { useRoute, useRouter } from '@common/utils/vueRouter'
import { openUrl } from '@common/utils/electron'
import { X } from '@lucide/vue'

const props = defineProps({
  modelValue: Boolean,
  sourceList: {
    type: Array,
    required: true,
  },
})

const emit = defineEmits(['update:model-value'])

const router = useRouter()
const route = useRoute()
const text = ref('')
const source = ref('')

watch(() => props.modelValue, (visible) => {
  if (!visible) return
  source.value = openSongListInputInfo.source || route.query.source
})

const handleSubmit = () => {
  if (!text.value.length) return
  setOpenSongListInputInfo(text.value, source.value)
  emit('update:model-value', false)
  void router.push({
    path: '/songList/detail',
    query: {
      source: source.value,
      id: text.value,
      refresh: 'true',
    },
  })
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.main {
  width: min(500px, calc(100vw - 32px));
  max-width: 100%;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  color: var(--color-font);
}

.header {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 14px;
  box-sizing: border-box;
  border-bottom: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.title {
  margin: 0;
  font-size: 16px;
  font-weight: 700;
  line-height: 1.25;
  color: var(--color-font);
}

.closeBtn {
  width: 30px;
  height: 30px;
  flex: none;
  padding: 0;
  border: none;
  border-radius: 50%;
  background: var(--ym-surface);
  color: var(--color-font);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:hover {
    background: var(--ym-raised);
  }
}

.body {
  padding: 16px 20px;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.inputContent {
  display: flex;
  align-items: center;
  gap: 8px;
}

.select {
  width: auto;
  min-width: 108px;
  flex: none;

  :global(.label-content) {
    height: 38px;
    border-radius: 12px;
    background-color: var(--ym-surface);
    border-color: var(--ym-line-strong);
  }
}

.input {
  flex: 1 1 auto;
  min-width: 0;
  height: 38px;
  padding: 0 12px;
  box-sizing: border-box;
  border: 1px solid var(--ym-line-strong);
  border-radius: 12px;
  background-color: var(--ym-surface);
  color: var(--color-font);
  font-size: 13px;
  font-family: inherit;
  outline: none;
  transition: border-color var(--motion-dur-fast-xs) var(--motion-ease-out);

  &:focus {
    border-color: var(--ym-ink, var(--color-font));
  }
}

.tips {
  padding: 12px 14px;
  border-radius: 12px;
  background-color: var(--ym-surface);
  font-size: 12px;
  color: var(--color-font-label);
  line-height: 1.6;

  ul {
    margin: 0;
    list-style: decimal;
    padding-left: 16px;
  }
}

.footer {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  padding: 12px 20px 16px;
  box-sizing: border-box;
  border-top: 1px solid var(--ui-divider, var(--color-list-header-border-bottom));
}

.cancelBtn,
.confirmBtn {
  height: 34px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  outline: none;
  transition:
    background-color var(--motion-dur-fast-xs) var(--motion-ease-out),
    opacity var(--motion-dur-fast-xs) var(--motion-ease-out);
}

.cancelBtn {
  background-color: var(--color-button-background);
  color: var(--color-font);

  &:hover {
    background-color: var(--color-button-background-hover);
  }
}

.confirmBtn {
  background-color: var(--ym-ink, var(--color-font));
  color: var(--color-content-background);

  &:hover:not(:disabled) {
    opacity: 0.88;
  }

  &:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
}
</style>
