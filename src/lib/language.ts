// The language choice, one value wherever it is offered (the side menu, the settings pages).
// The app's window: the app's setting (`Config.language`), applied and kept at once, so the tray menu follows too.
// A viewer (remote view): this device's own (lib/i18n.ts), whatever the host's is.
import { computed } from 'vue'
import { readOnly } from '@/lib/backend'
import { LANGS, langPref, setLangPref, t, type LangPref } from '@/lib/i18n'
import { useAppStore } from '@/stores/app'

export function useLanguage() {
  const app = useAppStore()
  const options = computed<{ value: LangPref; text: string }[]>(() => [
    { value: 'auto', text: readOnly() ? t('settings.general.languageBrowser') : t('settings.general.languageSystem') },
    { value: 'region', text: t('settings.general.languageRegion') },
    ...LANGS,
  ])
  const model = computed<LangPref>({
    get: () => (readOnly() ? langPref.value : (app.config?.language ?? langPref.value)),
    set: (v) => (readOnly() ? setLangPref(v) : void app.setLanguage(v)),
  })
  return { options, model }
}
