import { createRouter, createWebHistory } from 'vue-router'
import DiagnosticsView from '../views/DiagnosticsView.vue'
import HomeView from '../views/HomeView.vue'

const router = createRouter({
  history: createWebHistory(import.meta.env.BASE_URL),
  routes: [
    { path: '/character', name: 'character', component: () => import('../views/CharacterView.vue') },
    { path: '/content', name: 'content', component: () => import('../views/ContentView.vue') },
    { path: '/', name: 'home', component: HomeView },
    { path: '/analysis', name: 'analysis', component: HomeView, props: { analysis: true } },
    { path: '/diagnostics', name: 'diagnostics', component: DiagnosticsView },
  ],
})

export default router
