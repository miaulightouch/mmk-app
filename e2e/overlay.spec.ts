// The floating notice window over the game (src/overlay/, its window: src-tauri/src/overlay.rs): not pinned, it has a
// handle to drag it by and a button to pin it; notices show in it as they come, each with a button to close it;
// pinned, only the notices are left (the mouse goes through them).
import type { Page } from '@playwright/test'
import { expect, test } from './lib'
import { L } from './text'

const send = (page: Page, title: string) =>
  page.evaluate((title) => {
    ;(window as unknown as { __fixtureEmit: (k: string, p: unknown) => void }).__fixtureEmit('notify', {
      id: 0,
      kind: 'altering',
      at: Date.now() / 1000,
      character: '冒險家',
      title,
      body: '冒險家・皮革加工',
      quiet: false,
      channels: ['overlay'],
      failed: [],
    })
  }, title)

test('the notice window: placed by its handle, pinned, then only the notices', async ({ page }) => {
  await page.goto('/?fixture=102#/overlay/notice')
  const handle = page.locator('[data-overlay-handle]')
  await expect(handle).toBeVisible()
  await expect(page.locator('[data-overlay-sample]')).toBeVisible()
  await expect(handle).toHaveAttribute('data-tauri-drag-region', '')

  await send(page, '加工完成：皮革')
  await send(page, L('notice.daily.title'))
  const toasts = page.locator('[data-overlay-toast]')
  await expect(toasts).toHaveCount(2)
  await expect(page.locator('[data-overlay-sample]')).toHaveCount(0)
  await toasts.first().getByRole('button', { name: L('common.close') }).click()
  await expect(toasts).toHaveCount(1)

  // Pinning does not move the notices (the handle is under them; the window keeps its top).
  const top = (await toasts.first().boundingBox())!.y
  await page.locator('[data-overlay-pin]').click()
  await expect(handle).toHaveCount(0)
  expect((await toasts.first().boundingBox())!.y).toBe(top)
  await expect(toasts.getByRole('button')).toHaveCount(0)
  await expect(toasts).toHaveCount(1)
  // The window is as wide as its page says (the app sizes the window to it).
  expect((await page.locator('[data-overlay]').boundingBox())!.width).toBe(340)
})

test('a notice goes after the seconds the settings say', async ({ page }) => {
  await page.clock.install()
  await page.clock.resume()
  await page.goto('/?fixture=102#/overlay/notice')
  await page.waitForFunction(() => '__fixtureEmit' in window && (window as unknown as { __overlayReady?: boolean }).__overlayReady)
  await send(page, '加工完成：皮革')
  await expect(page.locator('[data-overlay-toast]')).toHaveCount(1)
  await page.clock.fastForward(9000)
  await expect(page.locator('[data-overlay-toast]')).toHaveCount(0)
})
