// The quests page on made-up quests (src/dev/progress.ts): the log by group (in progress, not accepted, done), what a
// quest asks with its progress, the part-time jobs beside it (or behind a tab on a phone, reached by swiping).
import { expect, open, test } from './lib'
import { L, pattern } from './text'

/** Group headings: each group's title and how many it holds. */
const groups = (...g: [string, number][]) => g.map(([title, n]) => new RegExp(`${title}\\s*${n}`))

test("quests: the log, with each quest's progress, and the part-time jobs", async ({ page }) => {
  await open(page)
  await page.evaluate(() => (location.hash = '#/quests'))

  await expect(page.locator('[data-kind="quests"] [data-group]')).toHaveText(groups([L('quests.progress'), 2], [L('quests.notAccepted'), 1], [L('common.done'), 1]))
  const quests = page.locator('[data-kind="quests"] [data-quest]')
  await expect(quests).toHaveCount(4)
  // The main story first; the game's marker for an NPC is filled in with the name.
  await expect(quests.first().locator('[data-title]')).toHaveText('主線任務甲')
  await expect(quests.first().locator('[data-objective]')).toHaveText([/收集素材\s*3\/5/, /與商人甲對話\s*0\/1/])
  await expect(quests.nth(1).locator('[data-deadline]')).toContainText(pattern('quests.timeLeft'))
  await expect(page.locator('[data-kind="quests"] [data-group="open"] [data-quest]')).toContainText('聽商人甲的故事')

  // The log's own filters by kind: only those some quest falls under; one shows its quests alone.
  const chips = page.locator('[data-filters] button')
  await expect(chips).toHaveText([L('common.all'), L('quests.notAccepted'), L('quests.guide'), L('quests.quests')])
  await chips.nth(3).click()
  await expect(quests).toHaveCount(1)
  await expect(quests.first().locator('[data-title]')).toHaveText('支線任務丙')
  // Not accepted yet: whatever the kind.
  await chips.nth(1).click()
  await expect(quests).toHaveCount(1)
  await expect(quests.first().locator('[data-badge]')).toHaveText(L('quests.notAccepted'))
  await chips.nth(0).click()
  await expect(quests).toHaveCount(4)

  // Every row says where it is, and has its giver's portrait.
  await expect(page.locator('[data-kind="quests"] [data-badge]')).toHaveText([L('quests.progress'), L('quests.ready'), L('quests.notAccepted'), L('quests.completed')])
  await expect(page.locator('[data-kind="quests"] [data-quest] img')).toHaveCount(3) // the fourth has no giver: a kind icon instead
  await expect(page.locator('[data-kind="quests"] [data-quest] [data-fallback]')).toHaveCount(1)

  // The jobs came here from the progress page; on a phone they are a tab (the swipe is tab-swipe.spec.ts's).
  const phone = (page.viewportSize()?.width ?? 1280) < 640
  if (phone) {
    await expect(page.locator('[data-kind="arbeit"]')).toBeHidden()
    await page.getByRole('tab', { name: L('quests.partTimeJobs') }).click()
    await expect(page.locator('[data-kind="quests"]')).toBeHidden()
  }
  // The jobs in the same lines as the quests: one taken (with when it is due), one open, one done.
  const jobs = page.locator('[data-kind="arbeit"] [data-quest]')
  await expect(jobs).toHaveCount(3)
  await expect(page.locator('[data-kind="arbeit"] [data-group]')).toHaveText(groups([L('quests.progress'), 1], [L('quests.notAccepted'), 1], [L('common.done'), 1]))
  await expect(jobs.first().locator('[data-badge]')).toHaveText(L('quests.progress'))
  await expect(jobs.first().locator('[data-deadline]')).toContainText(pattern('quests.timeLeft'))
  await expect(jobs.first().locator('[data-objective]')).toHaveCount(0)
  await expect(page.locator('[data-reset]')).toContainText(pattern('quests.renewsIn'))
  await page.evaluate(() => (location.hash = '#/progress'))
  await expect(page.locator('[data-quest]')).toHaveCount(0)

  const wide = await page.evaluate(() => {
    const m = document.querySelector('main')!
    return m.scrollWidth - m.clientWidth
  })
  expect(wide, 'wider than the page').toBe(0)
})

test('where our character stands counts for it alone, not for another of its name', async ({ page }) => {
  await open(page, { sameName: true, standing: true })
  await page.evaluate(() => (location.hash = '#/quests'))
  const jobs = page.locator('[data-kind="arbeit"]')
  const buttons = page.locator('[data-character-picker] [data-character]')
  // A quest has no distance, even where our character stands: the label is the jobs' alone.
  await expect(page.locator('[data-kind="quests"] [data-quest]').first()).toBeAttached()
  await expect(page.locator('[data-kind="quests"] [data-distance]')).toHaveCount(0)
  if ((page.viewportSize()?.width ?? 1280) < 640) await page.getByRole('tab', { name: /兼職/ }).click()
  // The one the game tells of now (by its key): the distance to the job's giver.
  // An estimate, and said so in its tip.
  const far = jobs.locator('[data-distance]').filter({ hasText: /^約 5m$/ }).first()
  await expect(far).toBeVisible()
  await expect(far).toHaveAttribute('title', /推估/)
  // The other, of the same name: not where it stands.
  await buttons.nth(1).click()
  await expect(buttons.nth(1)).toHaveAttribute('aria-pressed', 'true')
  await expect(jobs.locator('[data-quest]').first()).toBeVisible()
  await expect(jobs.locator('[data-distance]')).toHaveCount(0)
})
