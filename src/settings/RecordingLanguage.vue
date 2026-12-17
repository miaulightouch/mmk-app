<script setup lang="ts">
import { computed } from 'vue'
import { type Locale, strings } from '../combat/i18n'
import { useSettingsStore } from '../stores/settings'

const settings = useSettingsStore()
const language = computed({
  get: () => settings.locale,
  set: (locale: Locale) => { settings.recordingLocale = locale },
})
const scope = { 'zh-TW': '僅此視窗', ja: 'このウィンドウのみ', en: 'This window only' }
const label = computed(() => strings[language.value].locale + ' · ' + scope[language.value])
</script>

<template>
  <label>
    <span>{{ label }}</span>
    <select :aria-label="label" :title="label" id="language" v-model="language">
      <option value="zh-TW" lang="zh-TW">繁體中文</option>
      <option value="ja" lang="ja">日本語</option>
      <option value="en" lang="en">English</option>
    </select>
  </label>
</template>

<style scoped>
label { font-size: var(--small) }
select { padding: 4px 8px; border-radius: 5px; background: #181512; color: #fff1c7; border: 1px solid #62533a }
@media (max-width: 1100px) {
  .sourcebar label span { display: none }
}
</style>
