import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { createPinia } from 'pinia'
import { afterEach, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter, RouterView } from 'vue-router'
import routes from '../../router'
import * as bridge from '../../remote'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

async function open(state: string, locale = 'zh-TW') {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue(locale)
  const invoke = vi.spyOn(bridge, 'invoke').mockResolvedValue({ state, copied: 0 })
  const router = createRouter({ history: createMemoryHistory(), routes: routes.options.routes })
  await router.push('/voice')
  const page = mount(RouterView, { global: { plugins: [createPinia(), router] } })
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('voice_copy', { action: 'status' })
  return { page, invoke }
}

it('applies only to the copy, then switches to restore and reports the cache count', async () => {
  const { page, invoke } = await open('original')
  expect(page.get('nav a[href="/voice"]').attributes('aria-label')).toContain('語音')
  expect(page.get('[role=status]').text()).toContain('未套用')
  let finish!: (value: unknown) => void
  invoke.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
  await page.get('[data-action="apply"]').trigger('click')
  expect(invoke).toHaveBeenLastCalledWith('voice_copy', { action: 'apply' })
  expect(page.get<HTMLButtonElement>('[data-action="status"]').element.disabled).toBe(true)
  finish({ state: 'applied', copied: 22 })
  await flushPromises()
  expect(page.get('[role=status]').text()).toContain('22')
  expect(page.find('[data-action="apply"]').exists()).toBe(false)
  await page.get('[data-action="restore"]').trigger('click')
  expect(invoke).toHaveBeenLastCalledWith('voice_copy', { action: 'restore' })
  expect(page.get('[role=status]').text()).toContain('未套用')
})

it('requires a fresh status after an error and offers recovery for pending work', async () => {
  const { page, invoke } = await open('original', 'en')
  invoke.mockRejectedValueOnce('game')
  await page.get('[data-action="apply"]').trigger('click')
  await flushPromises()
  expect(page.get('[role=alert]').text()).toContain('game')
  expect(page.find('[data-action="apply"]').exists()).toBe(false)
  invoke.mockResolvedValueOnce({ state: 'pendingApply', copied: 0 })
  await page.get('[data-action="status"]').trigger('click')
  await flushPromises()
  expect(page.find('[data-action="apply"]').exists()).toBe(false)
  await page.get('[data-action="recover"]').trigger('click')
  expect(invoke).toHaveBeenLastCalledWith('voice_copy', { action: 'recover' })
})

it.each(['repaired', 'unknown'])('keeps %s read-only', async state => {
  const { page } = await open(state, 'ja')
  expect(page.get('[role=status]').text()).toContain('確認')
  expect(page.findAll('[data-action]')).toHaveLength(1)
  expect(page.find('[data-action="status"]').exists()).toBe(true)
})

it.each([
  ['zh-TW', '套用', '還原', '清理', '保留'],
  ['ja', '適用', '復元', '削除', '保持'],
  ['en', 'Applying', 'Restoring', 'Cleanup', 'Keep'],
])('distinguishes interrupted work from unverifiable files in %s', async (locale, apply, restore, cleanup, blocked) => {
  const { page, invoke } = await open('pendingApply', locale)
  for (const [state, message] of Object.entries({ pendingApply: apply, pendingRestore: restore, cleanup, blocked })) {
    invoke.mockResolvedValueOnce({ state, copied: 0 })
    await page.get('[data-action="status"]').trigger('click')
    await flushPromises()
    expect(page.get('[role=status]').text()).toContain(message)
    expect(page.find('[data-action="apply"]').exists()).toBe(false)
    expect(page.find('[data-action="restore"]').exists()).toBe(false)
    expect(page.find('[data-action="recover"]').exists()).toBe(state !== 'blocked')
  }
})

it.each([
  ['zh-TW', '原語音', '唯讀'],
  ['ja', '元の音声', '読み取り専用'],
  ['en', 'original voices', 'read-only'],
])('confirms the original voices on a read-only copy in %s and allows rechecking', async (locale, original, locked) => {
  const { page, invoke } = await open('originalReadOnly', locale)
  const state = page.get('[role=status]').text()
  expect(state).toContain(original)
  expect(state).toContain(locked)
  expect(page.findAll('[data-action]')).toHaveLength(1)
  invoke.mockResolvedValueOnce({ state: 'original', copied: 0 })
  await page.get('[data-action="status"]').trigger('click')
  await flushPromises()
  expect(page.find('[data-action="apply"]').exists()).toBe(true)
})
