/// <reference types="vitest/config" />
import { execFileSync } from 'node:child_process'
import { fileURLToPath, URL } from 'node:url'

import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import UnoCSS from 'unocss/vite'

/** The commit this is built from, as src-tauri/build.rs finds it for the app (MMK_COMMIT, else git's HEAD). */
function commit() {
  const set = process.env.MMK_COMMIT?.trim()
  if (set) return set
  try {
    return execFileSync('git', ['rev-parse', '--short=7', 'HEAD'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim() || 'unknown'
  } catch {
    return 'unknown'
  }
}

// https://vite.dev/config/  ·  https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [vue(), UnoCSS()],
  define: { __UI_COMMIT__: JSON.stringify(commit()) },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  // Keep Rust errors visible in `tauri dev`.
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/notes/**', '**/captures/**'] },
    // Open http://localhost:5173/?k=<key> to try the web view against a running MMK.
    proxy: { '/api': 'http://localhost:16800', '/icon': 'http://localhost:16800' },
  },
  // Unit tests (vitest); e2e/ is Playwright's.
  test: { include: ['src/**/__tests__/*.test.ts'], setupFiles: ['src/lib/__tests__/setup.ts'] },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    // WebView2, and phone browsers for the web view.
    target: ['chrome120', 'safari16'],
    sourcemap: !!process.env.TAURI_ENV_DEBUG,
  },
})
