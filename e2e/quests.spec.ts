// The quests page on made-up quests (src/dev/progress.ts): the log by group (in progress, not accepted, done), what a
// quest asks with its progress, the part-time jobs beside it (or behind a tab on a phone, reached by swiping).
import { expect, open, test } from './lib'

test("quests: the log, with each quest's progress, and the part-time jobs", async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/quests'))

  await expect(page.locator('[data-group]')).toHaveText([/進行中 2/, /接取前 1/, /完成 1/])
  const quests = page.locator('[data-quest]')
  await expect(quests).toHaveCount(4)
  // The main story first; the game's marker for an NPC is filled in with the name.
  await expect(quests.first().locator('[data-title]')).toHaveText('主線任務甲')
  await expect(quests.first().locator('[data-objective]')).toHaveText([/收集素材\s*3\/5/, /與商人甲對話\s*0\/1/])
  await expect(quests.nth(1).locator('[data-deadline]')).toContainText('剩餘')
  await expect(page.locator('[data-group="open"] [data-quest]')).toContainText('聽商人甲的故事')

  // The jobs came here from the progress page; on a phone they are a tab (the swipe is tab-swipe.spec.ts's).
  const phone = (page.viewportSize()?.width ?? 1280) < 640
  if (phone) {
    await expect(page.locator('[data-kind="arbeit"]')).toBeHidden()
    await page.getByRole('tab', { name: /兼職/ }).click()
    await expect(page.locator('[data-kind="quests"]')).toBeHidden()
  }
  await expect(page.locator('[data-arbeit]')).toHaveCount(3)
  await expect(page.locator('[data-reset]')).toContainText('後刷新')
  await page.evaluate(() => (location.hash = '#/progress'))
  await expect(page.locator('[data-arbeit]')).toHaveCount(0)

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
})
