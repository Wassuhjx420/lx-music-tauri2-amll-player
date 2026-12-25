<template>
  <div>
    <SettingSection id="lyric_display" :title="$t('setting__lyric')">
      <SettingRow :label="$t('setting__lyric_mini_player')">
        <base-switch
          id="setting_lyric_mini_player_always_show"
          :model-value="appSetting['common.miniLyricAlwaysShow']"
          @update:model-value="updateSetting({ 'common.miniLyricAlwaysShow': $event })"
        />
      </SettingRow>
    </SettingSection>
    <SettingSection id="lyric_apple" :title="$t('setting__lyric_apple')">
      <template #actions>
        <base-btn min :disabled="isTesting || !isAppleMusicConfigured()" @click="testConnection">
          {{ testButtonLabel }}
        </base-btn>
      </template>
      <SettingRow :label="$t('setting__lyric_apple_authorization')" stacked>
        <div :class="$style.row">
          <base-input
            id="setting_lyric_apple_authorization"
            v-model="draftAuthorization"
            :class="$style.input"
            type="text"
            :trim="false"
            :placeholder="$t('setting__lyric_apple_authorization_placeholder')"
          />
          <base-btn min :variant="isAuthDirty ? 'primary' : 'default'" :disabled="!isAuthDirty" @click="saveAuthorization">
            {{ savedFields.authorization && !isAuthDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
          </base-btn>
        </div>
      </SettingRow>
      <SettingRow :label="$t('setting__lyric_apple_media_user_token')" stacked>
        <div :class="$style.row">
          <base-input
            id="setting_lyric_apple_media_user_token"
            v-model="draftMediaUserToken"
            :class="$style.input"
            type="text"
            :placeholder="$t('setting__lyric_apple_media_user_token_placeholder')"
          />
          <base-btn min :variant="isTokenDirty ? 'primary' : 'default'" :disabled="!isTokenDirty" @click="saveMediaUserToken">
            {{ savedFields.mediaUserToken && !isTokenDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
          </base-btn>
        </div>
      </SettingRow>
      <SettingRow :label="$t('setting__lyric_apple_storefront')">
        <div :class="$style.row">
          <base-input
            id="setting_lyric_apple_storefront"
            v-model="draftStorefront"
            :class="$style.storefrontInput"
            type="text"
            placeholder="cn"
          />
          <base-btn min :variant="isStorefrontDirty ? 'primary' : 'default'" :disabled="!isStorefrontDirty" @click="saveStorefront">
            {{ savedFields.storefront && !isStorefrontDirty ? $t('setting__lyric_apple_saved') : $t('btn_save') }}
          </base-btn>
        </div>
      </SettingRow>
      <SettingRow v-if="testMessage" :label="testMessage">
        <span :class="[$style.status, { [$style.error]: testStatus == 'error' }]">
          {{ testStatus == 'error' ? 'Failed' : 'OK' }}
        </span>
      </SettingRow>
    </SettingSection>
  </div>
</template>

<script>
import { computed, reactive, ref, watch } from '@common/utils/vueTools'
import { useI18n } from '@renderer/plugins/i18n'
import { appSetting, updateSetting } from '@renderer/store/setting'
import { isAppleMusicConfigured, verifyAppleMusicCredentials } from '@renderer/core/music/lyricProvider'
import SettingSection from './shared/SettingSection.vue'
import SettingRow from './shared/SettingRow.vue'

const normalizeStorefront = value => value.toLowerCase().replace(/[^a-z-]/g, '') || 'cn'

export default {
  name: 'SettingLyric',
  components: {
    SettingSection,
    SettingRow,
  },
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
      appSetting,
      updateSetting,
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
  width: 100%;
}

.input {
  flex: 1;
  min-width: 0;
  user-select: text;
}

.storefrontInput {
  width: 100px;
  user-select: text;
}

.status {
  color: var(--color-primary);
  font-size: 12px;
  font-weight: 600;
}

.error {
  color: var(--color-danger, #e05b5b);
}
</style>

