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
  invoke.mockResolvedValueOnce({ state: 'pending', copied: 0 })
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
