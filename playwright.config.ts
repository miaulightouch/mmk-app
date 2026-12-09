// The UI's end-to-end tests (e2e/): the vite dev server with saved fights the app produced (src/dev/fixture.ts), in
// WebKit (an iPhone's engine) and Chromium (WebView2's, and Android's), at the sizes the app is used at: phones upright and
// sideways, and a desktop window. `npm run e2e`; one spec or size: `npx playwright test e2e/meter.spec.ts --project=webkit-375`.
import { defineConfig, type PlaywrightTestConfig } from '@playwright/test'

const PORT = 5199
const SIZES = [
  { name: '375', viewport: { width: 375, height: 812 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true },
  { name: '393', viewport: { width: 393, height: 852 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true },
  { name: '748', viewport: { width: 748, height: 393 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true },
  { name: '852', viewport: { width: 852, height: 393 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true },
  { name: '1280', viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1, isMobile: false, hasTouch: false },
]
const ENGINES = ['webkit', 'chromium'] as const

const projects: PlaywrightTestConfig['projects'] = ENGINES.flatMap((engine) =>
  SIZES.map(({ name, ...use }) => ({
    name: `${engine}-${name}`,
    use: {
      browserName: engine,
      // Where Chrome for Testing cannot be downloaded, the installed Chrome (MMK_E2E_CHANNEL=chrome).
      ...(engine === 'chromium' && process.env.MMK_E2E_CHANNEL ? { channel: process.env.MMK_E2E_CHANNEL } : {}),
      ...use,
    },
  })),
)

export default defineConfig({
  testDir: 'e2e',
  // The dev server's first look at every module, before the first test (e2e/warm-up.ts).
  globalSetup: './e2e/warm-up.ts',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  workers: process.env.CI ? 4 : undefined,
  reporter: process.env.CI ? [['github'], ['html', { open: 'never' }]] : 'list',
  timeout: 60_000,
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    actionTimeout: 10_000,
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
    locale: 'zh-TW',
    timezoneId: 'Asia/Taipei',
  },
  projects,
  webServer: {
    command: `npx vite --port ${PORT} --strictPort --host 127.0.0.1`,
    url: `http://127.0.0.1:${PORT}/`,
    reuseExistingServer: !process.env.CI,
    timeout: 60_000,
  },
})
