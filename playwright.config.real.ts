// The UI on the real backend (e2e-real/): no dev server of its own; the page and its data come from a running MMK's
// remote view (MMK_REAL_URL), started with a recording by the core's ops/real-backend script. Chromium, one size
// (a desktop window): this compares numbers, not layout, which e2e/ covers.
// `npx playwright test -c playwright.config.real.ts` with the variables named in e2e-real/real-backend.spec.ts.
import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: 'e2e-real',
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  retries: 0,
  workers: 1,
  reporter: 'list',
  timeout: 180_000,
  use: {
    actionTimeout: 10_000,
    // None: a screenshot holds players' names, and a report may be kept.
    screenshot: 'off',
    trace: 'off',
    locale: 'zh-TW',
    timezoneId: 'Asia/Taipei',
    viewport: { width: 1280, height: 800 },
    browserName: 'chromium',
    ...(process.env.MMK_E2E_CHANNEL ? { channel: process.env.MMK_E2E_CHANNEL } : {}),
  },
})
