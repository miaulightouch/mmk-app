// The guild chat page on made-up lines (src/dev/chat.ts, 450 of them): the newest at the bottom, older ones on asking,
// a word or a day narrows them, and a viewer sees them too.
import { expect, open, test } from './lib'
import { L } from './text'

test('guild chat: newest at the bottom, older on asking, search and day', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/guild-chat'))
  const lines = page.locator('[data-line]')
  await expect(lines).toHaveCount(200)
  await expect(page.locator('[data-total]')).toContainText('450')
  // The last line is in view.
  await expect(lines.last()).toBeInViewport()
  // A sender is named once for lines in a row.
  expect(await page.locator('[data-sender]').count()).toBeLessThan(200)

  await page.locator('[data-older]').click()
  await expect(lines).toHaveCount(400)
  await page.locator('[data-older]').click()
  await expect(lines).toHaveCount(450)
  await expect(page.locator('[data-older]')).toHaveCount(0)

  await page.locator('[data-search]').fill('Rin')
  await expect(page.locator('[data-line] [data-sender]').first()).toHaveText('Rin')
  await expect(lines.first()).toBeVisible()
  await page.locator('[data-search]').fill('沒有這個字')
  await expect(page.locator('[data-empty]')).toContainText(L('chat.noMatches'))
  await page.locator('[data-clear]').click()
  await expect(lines).toHaveCount(200)
})

test('guild chat: each version and guild has its own lines, and the choice is kept', async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/guild-chat'))
  await expect(page.locator('[data-line]')).toHaveCount(200)
  // The guild heard last is shown first; the one with no name known is told apart.
  await expect(page.locator('[data-guild]')).toHaveValue('tw/1')
  // One choice: the game version and the guild together.
  await expect(page.locator('[data-guild] option').first()).toContainText(L('common.regionTw') + L('common.sep'))
  await page.locator('[data-guild]').selectOption('tw/2')
  await expect(page.locator('[data-total]')).toContainText('40')
  await expect(page.locator('[data-line]')).toHaveCount(40)
  await page.locator('[data-guild]').selectOption('tw/0')
  await expect(page.locator('[data-total]')).toContainText('12')
  // Another version: its own guilds.
  await page.locator('[data-guild]').selectOption('jp/3')
  await expect(page.locator('[data-guild]')).toHaveValue('jp/3')
  await expect(page.locator('[data-total]')).toContainText('40')
  // Asked again, the page shows the same guild.
  await page.reload()
  await page.evaluate(() => (location.hash = '#/guild-chat'))
  await expect(page.locator('[data-guild]')).toHaveValue('jp/3')
})

test('guild chat: a viewer reads it as well', async ({ page }) => {
  await open(page, { viewer: true })
  await page.evaluate(() => (location.hash = '#/guild-chat'))
  await expect(page.locator('[data-line]')).toHaveCount(200)
})

test('guild chat: lines said while a viewer was away are asked for again when its connection comes back', async ({
  page,
}) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/guild-chat'))
  const lines = page.locator('[data-line]')
  await expect(lines).toHaveCount(200)
  await page.locator('[data-older]').click()
  await expect(lines).toHaveCount(400)
  // What the viewer's catch-up sends (lib/web.ts): the log is read again from its newest lines.
  await page.evaluate(() =>
    (window as unknown as { __fixtureEmit: (n: string, p: unknown) => void }).__fixtureEmit('guild-chat-missed', null),
  )
  await expect(lines).toHaveCount(200)
  await expect(lines.last()).toBeInViewport()
})
