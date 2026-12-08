<script setup lang="ts">
// What the host runs (its version, the commit it was built from, its decoder), as rows of a settings card; a
// viewer is shown the host's. The page's own build too when it is another one (the host was updated since the page
// was loaded).
import { computed, onMounted } from 'vue'
import SettingRow from '@/components/SettingRow.vue'
import { UI_COMMIT } from '@/lib/build'
import { t } from '@/lib/i18n'
import { useUpdateStore } from '@/stores/update'

const update = useUpdateStore()
const build = computed(() => update.build)
const staleUi = computed(() => !!build.value && build.value.commit !== UI_COMMIT)
onMounted(() => void update.loadBuild())
</script>

<template>
  <SettingRow :title="t('版本')" :hint="build?.dev ? t('開發版') : ''">
    <code font-mono text-xs select-all>{{ build ? `v${build.version}` : '—' }}</code>
  </SettingRow>
  <SettingRow :title="t('建置')" :hint="t('MMK 建置來源的 commit。')">
    <code font-mono text-xs select-all>{{ build?.commit ?? '—' }}</code>
  </SettingRow>
  <SettingRow :title="t('解碼元件')" :hint="build?.decoder ? t('契約 {v}', { v: build.decoder.contract }) : t('尚未載入。')">
    <code font-mono text-xs select-all>{{ build?.decoder ? `v${build.decoder.version}` : '—' }}</code>
  </SettingRow>
  <SettingRow v-if="staleUi" :title="t('這個頁面的建置')" :hint="t('比主機舊：重新整理後會換成主機的版本。')">
    <code font-mono text-xs select-all>{{ UI_COMMIT }}</code>
  </SettingRow>
</template>
