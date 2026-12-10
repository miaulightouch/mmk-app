// The two settings pages (this app's, and a viewer's on another device) are one shell of tabs:
// components/SettingsShell.vue. Here is what each page gives it.
import { ref, type Ref } from 'vue'
import { useRoute } from 'vue-router'
import type { Key } from '@/lib/i18n'

/** A section of a settings page: its tab's text, and the title over its rows. */
export interface SettingsTab {
  key: string
  text: Key
  title: Key
}

/** The tab the page opens at: the one named in the address (the bell's 通知設定 is `?tab=notify`), else `first`. */
export function useQueryTab(tabs: readonly SettingsTab[], first: string): Ref<string> {
  const asked = useRoute().query.tab
  return ref(typeof asked === 'string' && tabs.some((x) => x.key === asked) ? asked : first)
}
