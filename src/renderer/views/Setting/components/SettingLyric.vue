<template lang="pug">
dt#lyric {{ $t('setting__lyric') }}
dd
  h3#lyric_apple {{ $t('setting__lyric_apple') }}
  .p(:class="$style.row")
    label(:class="$style.label" for="setting_lyric_apple_authorization") {{ $t('setting__lyric_apple_authorization') }}
    base-input#setting_lyric_apple_authorization(
      v-model="draftAuthorization" :class="$style.input" type="text" :trim="false"
      :placeholder="$t('setting__lyric_apple_authorization_placeholder')")
    base-btn(min :class="$style.saveBtn" :disabled="!isAuthDirty" @click="saveAuthorization") {{ savedFields.authorization && !isAuthDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
  .p(:class="$style.row")
    label(:class="$style.label" for="setting_lyric_apple_media_user_token") {{ $t('setting__lyric_apple_media_user_token') }}
    base-input#setting_lyric_apple_media_user_token(
      v-model="draftMediaUserToken" :class="$style.input" type="text"
      :placeholder="$t('setting__lyric_apple_media_user_token_placeholder')")
    base-btn(min :class="$style.saveBtn" :disabled="!isTokenDirty" @click="saveMediaUserToken") {{ savedFields.mediaUserToken && !isTokenDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
  .p(:class="$style.row")
    label(:class="$style.label" for="setting_lyric_apple_storefront") {{ $t('setting__lyric_apple_storefront') }}
    base-input#setting_lyric_apple_storefront(
      v-model="draftStorefront" :class="$style.input" type="text" placeholder="cn")
    base-btn(min :class="$style.saveBtn" :disabled="!isStorefrontDirty" @click="saveStorefront") {{ savedFields.storefront && !isStorefrontDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
  .p(:class="$style.actions")
    base-btn(min :disabled="isTesting || !isAppleMusicConfigured()" @click="testConnection") {{ testButtonLabel }}
    span(v-if="testMessage" :class="[$style.status, {[$style.error]: testStatus == 'error'}]") {{ testMessage }}

</template>

<script>
import { computed, reactive, ref, watch } from '@common/utils/vueTools'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { isAppleMusicConfigured, verifyAppleMusicCredentials } from '@renderer/core/music/lyricProvider'

const normalizeStorefront = value => value.toLowerCase().replace(/[^a-z-]/g, '') || 'cn'

export default {
  name: 'SettingLyric',
  setup() {
    const t = useI18n()
    const testStatus = ref('idle')
    const testMessage = ref('')
    const savedFields = reactive({
      authorization: false,
      mediaUserToken: false,
      storefront: false,
    })

    const draftAuthorization = ref(appSetting['lyric.apple.authorization'])
    const draftMediaUserToken = ref(appSetting['lyric.apple.mediaUserToken'])
    const draftStorefront = ref(appSetting['lyric.apple.storefront'])

    watch(() => appSetting['lyric.apple.authorization'], value => {
      draftAuthorization.value = value
    })
    watch(() => appSetting['lyric.apple.mediaUserToken'], value => {
      draftMediaUserToken.value = value
    })
    watch(() => appSetting['lyric.apple.storefront'], value => {
      draftStorefront.value = value
    })

    const isAuthDirty = computed(() => draftAuthorization.value.trim() !== appSetting['lyric.apple.authorization'].trim())
    const isTokenDirty = computed(() => draftMediaUserToken.value.trim() !== appSetting['lyric.apple.mediaUserToken'].trim())
    const isStorefrontDirty = computed(() => normalizeStorefront(draftStorefront.value) !== (appSetting['lyric.apple.storefront'] || 'cn'))

    watch(isAuthDirty, dirty => {
      if (dirty) savedFields.authorization = false
    })
    watch(isTokenDirty, dirty => {
      if (dirty) savedFields.mediaUserToken = false
    })
    watch(isStorefrontDirty, dirty => {
      if (dirty) savedFields.storefront = false
    })

    const isTesting = computed(() => testStatus.value == 'testing')
    const testButtonLabel = computed(() => isTesting.value ? t('setting__lyric_apple_testing') : t('setting__lyric_apple_test'))

    const markSaved = field => {
      savedFields[field] = true
      testStatus.value = 'idle'
      testMessage.value = ''
    }

    const saveAuthorization = () => {
      const value = draftAuthorization.value.trim()
      draftAuthorization.value = value
      updateSetting({ 'lyric.apple.authorization': value })
      markSaved('authorization')
    }
    const saveMediaUserToken = () => {
      const value = draftMediaUserToken.value.trim()
      draftMediaUserToken.value = value
      updateSetting({ 'lyric.apple.mediaUserToken': value })
      markSaved('mediaUserToken')
    }
    const saveStorefront = () => {
      const value = normalizeStorefront(draftStorefront.value)
      draftStorefront.value = value
      updateSetting({ 'lyric.apple.storefront': value })
      markSaved('storefront')
    }

    const testConnection = async() => {
      testStatus.value = 'testing'
      testMessage.value = ''
      try {
        await verifyAppleMusicCredentials()
        testStatus.value = 'success'
        testMessage.value = t('setting__lyric_apple_connected')
      } catch (error) {
        testStatus.value = 'error'
        testMessage.value = error instanceof Error ? error.message : t('setting__lyric_apple_connect_failed')
      }
    }

    return {
      draftAuthorization,
      draftMediaUserToken,
      draftStorefront,
      isAuthDirty,
      isTokenDirty,
      isStorefrontDirty,
      savedFields,
      testStatus,
      testMessage,
      isTesting,
      testButtonLabel,
      saveAuthorization,
      saveMediaUserToken,
      saveStorefront,
      testConnection,
      isAppleMusicConfigured,
    }
  },
}
</script>

<style lang="less" module>
.row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.label {
  display: inline-block;
  width: 190px;
  flex-shrink: 0;
  color: var(--color-font);
}

.input {
  flex: 1;
  min-width: 0;
  max-width: 380px;
  user-select: text;
}

.saveBtn {
  margin-left: auto;
  flex-shrink: 0;
}

.actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.status {
  color: var(--color-primary);
  font-size: 12px;
}

.error {
  color: var(--color-danger, #e05b5b);
}

@media (max-width: 720px) {
  .row {
    flex-wrap: wrap;
  }

  .label {
    width: 100%;
    margin: 0 0 2px;
  }
}
</style>

