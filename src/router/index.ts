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
      meta: { title: N('nav.combatAnalysis'), combat: true },
    },
    {
      path: '/character',
      name: 'character',
      component: () => import('@/views/CharacterPage.vue'),
      meta: { title: N('common.character') },
    },
    {
      path: '/items',
      name: 'items',
      component: () => import('@/views/ItemsPage.vue'),
      meta: { title: N('nav.bagStorage') },
    },
    {
      path: '/progress',
      name: 'progress',
      component: () => import('@/views/ProgressPage.vue'),
      meta: { title: N('nav.dailyWeekly') },
    },
    {
      path: '/quests',
      name: 'quests',
      component: () => import('@/views/QuestsPage.vue'),
      meta: { title: N('nav.questsAndJobs') },
    },
    {
      path: '/shops',
      name: 'shops',
      component: () => import('@/views/BarterPage.vue'),
      meta: { title: N('common.shopStock') },
    },
    {
      path: '/altering',
      name: 'altering',
      component: () => import('@/views/AlteringPage.vue'),
      meta: { title: N('common.processing') },
    },
    {
      path: '/guild-chat',
      name: 'guild-chat',
      component: () => import('@/views/GuildChatPage.vue'),
      meta: { title: N('nav.guildChat') },
    },
    // An extension's page (lib/extensions.ts).
    {
      path: '/ext/:id/:page',
      name: 'extension',
      component: () => import('@/views/ExtensionPage.vue'),
      props: true,
      meta: { title: N('common.extensionComponents') },
    },
    // A viewer's settings are its own display preferences; the app's are the host's alone.
    {
      path: '/settings',
      name: 'settings',
      component: () => (readOnly() ? import('@/views/ViewerSettingsPage.vue') : import('@/views/SettingsPage.vue')),
      meta: { title: N('nav.settings') },
    },
    // A viewer's way into the host's settings, where the host allows it (the same page, with what is safe to change).
    {
      path: '/host-settings',
      name: 'host-settings',
      component: () => import('@/views/SettingsPage.vue'),
      meta: { title: N('common.hostSettings') },
      beforeEnter: () => (readOnly() ? true : { name: 'settings' }),
    },
  ],
})

export default router
