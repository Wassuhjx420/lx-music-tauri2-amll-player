<template>
  <Modal :show="visible" :close-btn="false" :teleport="teleport" max-width="420px" min-width="300px" @close="handleCancel" @after-leave="afterLeave">
    <main class="scroll" :class="[$style.main, { 'select': selection }]">{{ message }}</main>
    <footer :class="$style.footer">
      <button v-if="showCancel" type="button" :class="$style.cancelBtn" @click="handleCancel">{{ cancelBtnText }}</button>
      <button type="button" :class="$style.confirmBtn" @click="handleComfirm">{{ confirmBtnText }}</button>
    </footer>
  </Modal>
</template>

<script>
import Modal from '@renderer/components/material/Modal.vue'
import { useI18n } from '@renderer/plugins/i18n'
import { computed } from '@common/utils/vueTools'
export default {
  components: {
    Modal,
  },
  props: {
    afterLeave: {
      type: Function,
      default: () => {},
    },
  },
  setup() {
    const t = useI18n()

    const defaultBtnTexts = computed(() => {
      return {
        confirm: t('confirm_button_text'),
        cancel: t('cancel_button_text'),
      }
    })

    return {
      defaultBtnTexts,
    }
  },
  data() {
    return {
      visible: false,
      message: '',
      showCancel: false,
      cancelButtonText: '',
      confirmButtonText: '',
      teleport: '#root',
      selection: false,
    }
  },
  computed: {
    cancelBtnText() {
      return this.cancelButtonText || this.defaultBtnTexts.cancel
    },
    confirmBtnText() {
      return this.confirmButtonText || this.defaultBtnTexts.confirm
    },
  },
  beforeUnmount() {
    const el = this.$el
    el.parentNode.removeChild(el)
  },
  methods: {
    handleCancel() {
    },
    handleComfirm() {
    },
  },
}
</script>

<style lang="less" module>
.main {
  flex: auto;
  min-height: 44px;
  padding: 22px 24px 10px;
  font-size: 14px;
  font-weight: 500;
  color: var(--color-font);
  line-height: 1.55;
  white-space: pre-line;
}

.footer {
  flex: none;
  padding: 14px 24px 20px;
  display: flex;
  flex-flow: row nowrap;
  justify-content: flex-end;
  gap: 10px;
}

.cancelBtn,
.confirmBtn {
  height: 34px;
  padding: 0 18px;
  border: none;
  border-radius: 999px;
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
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

  &:hover {
    opacity: 0.88;
  }
}
</style>
