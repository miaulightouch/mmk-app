import { createRouter, createWebHashHistory } from 'vue-router'
import MeterPage from '@/views/MeterPage.vue'
import { readOnly } from '@/lib/backend'
import { N } from '@/lib/i18n'

declare module 'vue-router' {
  interface RouteMeta {
    title?: string
    /** About fights: the top bar's fight field and the replay bar show on it. */
    combat?: boolean
  }
}

const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: '/', name: 'meter', component: MeterPage, meta: { combat: true } },
    {
      path: '/analysis',
      name: 'analysis',
      component: () => import('@/views/AnalysisPage.vue'),
      meta: { title: N('戰鬥分析'), combat: true },
    },
    {
      path: '/character',
      name: 'character',
      component: () => import('@/views/CharacterPage.vue'),
      meta: { title: N('角色') },
    },
    {
      path: '/items',
      name: 'items',
      component: () => import('@/views/ItemsPage.vue'),
      meta: { title: N('背包 / 倉庫') },
    },
    {
      path: '/progress',
      name: 'progress',
      component: () => import('@/views/ProgressPage.vue'),
      meta: { title: N('每日／每週') },
    },
    {
      path: '/quests',
      name: 'quests',
      component: () => import('@/views/QuestsPage.vue'),
      meta: { title: N('任務／兼職') },
    },
    {
      path: '/shops',
      name: 'shops',
      component: () => import('@/views/BarterPage.vue'),
      meta: { title: N('商店庫存追蹤') },
    },
    {
      path: '/altering',
      name: 'altering',
      component: () => import('@/views/AlteringPage.vue'),
      meta: { title: N('加工追蹤') },
    },
    {
      path: '/guild-chat',
      name: 'guild-chat',
      component: () => import('@/views/GuildChatPage.vue'),
      meta: { title: N('公會聊天') },
    },
    // An extension's page (lib/extensions.ts).
    {
      path: '/ext/:id/:page',
      name: 'extension',
      component: () => import('@/views/ExtensionPage.vue'),
      props: true,
      meta: { title: N('擴充元件') },
    },
    // A viewer's settings are its own display preferences; the app's are the host's alone.
    {
      path: '/settings',
      name: 'settings',
      component: () => (readOnly() ? import('@/views/ViewerSettingsPage.vue') : import('@/views/SettingsPage.vue')),
      meta: { title: N('設定') },
    },
    // A viewer's way into the host's settings, where the host allows it (the same page, with what is safe to change).
    {
      path: '/host-settings',
      name: 'host-settings',
      component: () => import('@/views/SettingsPage.vue'),
      meta: { title: N('主機設定') },
      beforeEnter: () => (readOnly() ? true : { name: 'settings' }),
    },
  ],
})

export default router
