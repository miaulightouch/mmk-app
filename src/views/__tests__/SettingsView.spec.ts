import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { create } from '@bufbuild/protobuf'
import { DeviceSchema } from '../../proto/gen/mmk_pb'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import App from '../../App.vue'
import routes from '../../router'
import { combatClient } from '../../combat/client'
import { at, sample } from '../../combat/__tests__/fixture'
import { settingsClient, type SettingsRead } from '../../settings/client'
import { useCombatStore } from '../../stores/combat'
import { useSettingsStore } from '../../stores/settings'
import { useCoreStore } from '../../stores/core'

const desktop = { tray: false, overlay: false, minimap: false, corner: 'topRight', inApp: false, windows: false, onOverlay: false, mobile: false, quiet: false, start: 1320, end: 420 } as const
const initial: SettingsRead = {
  values: { desktop, locale: null, automatic: true, field: false }, blocked: null, invalid: [],
}
enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.spyOn(navigator, 'language', 'get').mockReturnValue('zh-TW')
  vi.spyOn(settingsClient, 'read').mockResolvedValue(initial)
  vi.spyOn(settingsClient, 'apply').mockImplementation(async values => ({ ...initial, values }))
  vi.spyOn(combatClient, 'current').mockResolvedValue(sample())
  vi.spyOn(combatClient, 'query').mockResolvedValue(sample())
  // Native focus trapping and Escape are exercised in WebView2.
  HTMLDialogElement.prototype.showModal = function () { this.open = true }
  HTMLDialogElement.prototype.close = function () { this.open = false }
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

it.each([
  ['zh-TW', '重試保存'],
  ['ja', '保存の再試行'],
  ['en', 'saving is retried'],
] as const)('explains when save retries use the current preferences in %s', async (locale, retry) => {
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, values: { ...initial.values, locale } })
  const { view } = await open()
  expect(view.get('.hint').text()).toContain(retry)
})

it('lets the user reread or leave after both apply and verification stall', async () => {
  const { view, language, submit, router } = await open()
  vi.useFakeTimers()
  vi.mocked(settingsClient.apply).mockReturnValueOnce(new Promise(() => {}))
  vi.mocked(settingsClient.read).mockReturnValueOnce(new Promise(() => {}))
  await language().setValue('en')
  await view.get('form').trigger('submit')
  await vi.advanceTimersByTimeAsync(15_000)
  expect(view.get<HTMLButtonElement>('.reload').element.disabled).toBe(false)
  await view.get('.reload').trigger('click')
  await vi.advanceTimersByTimeAsync(0)
  expect(language().element.value).toBe('en')
  expect(submit().element.disabled).toBe(true)
  const leave = router.push('/')
  await vi.advanceTimersByTimeAsync(0)
  await view.get('dialog[open] .discard').trigger('click')
  await leave
  expect(router.currentRoute.value.path).toBe('/')
  expect(settingsClient.apply).toHaveBeenCalledTimes(1)
})

it('never claims success when only the edited field matches during verification', async () => {
  const { view, language, submit } = await open()
  vi.mocked(settingsClient.apply).mockRejectedValueOnce(new Error())
  vi.mocked(settingsClient.read).mockResolvedValueOnce({
    ...initial, values: { desktop, locale: 'en', automatic: false, field: false },
  })
  await language().setValue('en')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('[role=status]').text()).not.toBe('Applied')
  expect(view.get('[role=alert]').text()).toContain('Review')
  expect(view.get('[role=alert]').text()).not.toContain('Try again')
  expect(submit().element.disabled).toBe(true)
  await language().setValue('ja')
  expect(view.text()).not.toContain('Try again')
})

it('merges concurrent switch edits into a language retry after automatic verification', async () => {
  const { view, language, toggle } = await open()
  vi.mocked(settingsClient.apply).mockRejectedValueOnce(new Error())
  vi.mocked(settingsClient.read).mockResolvedValueOnce({
    ...initial, values: { desktop, locale: null, automatic: false, field: true },
  })
  await language().setValue('ja')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(language().element.value).toBe('ja')
  expect(toggle(0).attributes('aria-checked')).toBe('false')
  expect(toggle(1).attributes('aria-checked')).toBe('true')
  await view.get('form').trigger('submit')
  expect(settingsClient.apply).toHaveBeenLastCalledWith({ desktop, locale: 'ja', automatic: false, field: true },
    { ...initial, values: { desktop, locale: null, automatic: false, field: true } })
})

it('requires fresh confirmations for both existing and new damage after a conflict', async () => {
  const previous: SettingsRead = { ...initial, invalid: ['field'] }
  const current: SettingsRead = { ...initial, invalid: ['automatic', 'field'] }
  vi.mocked(settingsClient.read).mockResolvedValueOnce(previous).mockResolvedValueOnce(current)
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('conflict')
  const { view, language, submit } = await open()
  await language().setValue('ja')
  await view.get('.repairs input[type=checkbox]').setValue(true)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(settingsClient.apply).toHaveBeenCalledWith({ ...initial.values, locale: 'ja' }, previous)
  const confirmations = view.findAll<HTMLInputElement>('.repairs input[type=checkbox]')
  expect(confirmations).toHaveLength(2)
  for (const box of confirmations) {
    expect(box.element.checked).toBe(false)
    expect(submit().element.disabled).toBe(true)
    await box.setValue(true)
  }
  expect(submit().element.disabled).toBe(false)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(settingsClient.apply).toHaveBeenLastCalledWith({ ...initial.values, locale: 'ja' }, current)
  expect(view.find('[role=alert]').exists()).toBe(false)
})

it('requires a fresh repair confirmation after automatic verification', async () => {
  const damaged: SettingsRead = { ...initial, invalid: ['field'] }
  vi.mocked(settingsClient.read).mockResolvedValue(damaged)
  vi.mocked(settingsClient.apply).mockRejectedValueOnce(new Error())
  const { view, submit, language } = await open()
  await language().setValue('ja')
  await view.get('.repairs input[type=checkbox]').setValue(true)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get<HTMLInputElement>('.repairs input[type=checkbox]').element.checked).toBe(false)
  expect(submit().element.disabled).toBe(true)
  expect(language().element.value).toBe('ja')
})

it('clears a write failure after reverting edits and leaving without a prompt', async () => {
  const { view, language, router } = await open()
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('writeFailed')
  await language().setValue('en')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('[role=alert]').text()).toContain('寫入')
  await language().setValue('zh-TW')
  await router.push('/')
  await router.push('/settings')
  await flushPromises()
  expect(view.find('[role=alert]').exists()).toBe(false)
})

async function open(path = '/settings') {
  const pinia = createPinia()
  setActivePinia(pinia)
  const init = vi.spyOn(useCoreStore(), 'init').mockResolvedValue(undefined)
  const router = createRouter({ history: createMemoryHistory(), routes: routes.options.routes })
  await router.push(path)
  const view = mount(App, { global: { plugins: [pinia, router] } })
  await flushPromises()
  expect(init).toHaveBeenCalledTimes(1)
  expect(settingsClient.read).toHaveBeenCalledTimes(1)
  return {
    view, router,
    language: () => view.get<HTMLSelectElement>('select#language'),
    submit: () => view.get<HTMLButtonElement>('button[type=submit]'),
    toggle: (i: number) => view.findAll<HTMLButtonElement>('[role=switch]')[i]!,
  }
}

it('keeps a newer draft after an older startup read returns', async () => {
  const first = Promise.withResolvers<SettingsRead>()
  vi.mocked(settingsClient.read).mockReturnValueOnce(first.promise)
  const { language, submit } = await open()
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, values: { ...initial.values, locale: 'ja' } })
  await useSettingsStore().reload()
  expect(language().element.value).toBe('ja')
  await language().setValue('en')
  first.resolve(initial)
  await flushPromises()
  expect(language().element.value).toBe('en')
  expect(submit().element.disabled).toBe(false)
})

it('does not offer to retry a discarded write on the next visit', async () => {
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('writeFailed')
  const { language, view, router } = await open()
  await language().setValue('en')
  await view.get('form').trigger('submit')
  await flushPromises()
  const leave = router.push('/')
  await flushPromises()
  await view.get('dialog[open] .discard').trigger('click')
  await leave
  await router.push('/settings')
  await flushPromises()
  expect(view.find('[role=alert]').exists()).toBe(false)
  expect(language().element.value).toBe('zh-TW')
})

it('a reload during a visit away cannot turn old temporary values into a draft', async () => {
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, blocked: 'readFailed' })
  const { view, router, toggle, submit } = await open()
  const read = Promise.withResolvers<SettingsRead>()
  vi.mocked(settingsClient.read).mockReturnValueOnce(read.promise)
  await view.get('.reload').trigger('click')
  await router.push('/')
  await router.push('/settings')
  await flushPromises()
  read.resolve({ ...initial, values: { ...initial.values, automatic: false } })
  await flushPromises()
  expect(toggle(0).attributes('aria-checked')).toBe('false')
  expect(submit().element.disabled).toBe(true)
})

it('loads without blocking core and disables editing until the shared read returns', async () => {
  const read = Promise.withResolvers<SettingsRead>()
  vi.mocked(settingsClient.read).mockReturnValueOnce(read.promise)
  const { view, language, submit, toggle } = await open()
  expect(language().element.disabled && toggle(0).element.disabled && submit().element.disabled).toBe(true)
  read.resolve(initial)
  await flushPromises()
  expect(view.get('nav a.active').attributes('href')).toBe('/settings')
  expect(view.find('.transport, [aria-controls=recordings]').exists()).toBe(false)
  expect(language().element.disabled).toBe(false)
  expect(submit().element.disabled).toBe(true)
})

it('draft applies once and leaves the setting page in the committed language', async () => {
  const { view, language, submit, toggle, router } = await open()
  const apply = vi.mocked(settingsClient.apply)
  await language().setValue('ja')
  expect(submit().text()).toBe('套用')
  await language().setValue('zh-TW')
  expect(submit().element.disabled).toBe(true)
  await toggle(1).trigger('click')
  await toggle(0).trigger('click')
  expect(toggle(1).element.disabled).toBe(true)
  expect(toggle(1).attributes('aria-checked')).toBe('true')
  await toggle(0).trigger('click')
  expect(toggle(1).element.disabled).toBe(false)
  await language().setValue('en')
  expect(apply).not.toHaveBeenCalled()
  const write = Promise.withResolvers<SettingsRead>()
  apply.mockReturnValueOnce(write.promise)
  await Promise.all([view.get('form').trigger('submit'), view.get('form').trigger('submit')])
  expect(apply).toHaveBeenCalledTimes(1)
  const values = { desktop, locale: 'en', automatic: true, field: true } as const
  expect(apply).toHaveBeenCalledWith(values, initial)
  expect(language().element.disabled).toBe(true)
  await router.push('/')
  expect(router.currentRoute.value.path).toBe('/settings')
  write.resolve({ ...initial, values })
  await flushPromises()
  expect(view.get('[role=status]').text()).toBe('Applied')
  expect(submit().element.disabled).toBe(true)
  expect(document.documentElement.lang).toBe('en')
})

it('retains edits and original language on failure, then retries', async () => {
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('writeFailed')
  const { view, language } = await open()
  await language().setValue('ja')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(language().element.value).toBe('ja')
  expect(view.get('[role=alert]').text()).toContain('寫入')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('h1').text()).toBe('設定')
  expect(document.documentElement.lang).toBe('ja')
})

it('does not assign a locale on switch-only edits, even after reverting a language choice', async () => {
  const { view, language, toggle } = await open()
  await language().setValue('ja')
  await language().setValue('zh-TW')
  await toggle(0).trigger('click')
  await view.get('form').trigger('submit')
  expect(settingsClient.apply).toHaveBeenCalledWith({ desktop, locale: null, automatic: false, field: false }, initial)
})

it('repairs damaged fields only after confirming each replacement', async () => {
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, invalid: ['automatic', 'field', 'locale'] })
  const { view, submit } = await open()
  const confirmations = view.findAll('.repairs input[type=checkbox]')
  expect(confirmations).toHaveLength(3)
  for (const box of confirmations) {
    expect(submit().element.disabled).toBe(true)
    await box.setValue(true)
  }
  expect(submit().element.disabled).toBe(false)
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(settingsClient.apply).toHaveBeenCalledWith(initial.values,
    { ...initial, invalid: ['automatic', 'field', 'locale'] })
  expect(view.find('[role=alert]').exists()).toBe(false)
})

it('blocks overwrites and reloads an accessible snapshot', async () => {
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, blocked: 'unsupportedVersion' })
  const { view, language, submit } = await open()
  expect(language().element.disabled && submit().element.disabled).toBe(true)
  expect(view.get('[role=alert]').text()).toContain('版本')
  await view.get('.reload').trigger('click')
  await flushPromises()
  expect(language().element.disabled).toBe(false)
  expect(settingsClient.apply).not.toHaveBeenCalled()
})

it('retains an unverified draft until re-reading confirms the result', async () => {
  const { view, language, submit } = await open()
  vi.mocked(settingsClient.apply).mockRejectedValueOnce(new Error('private'))
  vi.mocked(settingsClient.read).mockRejectedValueOnce(new Error('private'))
  await language().setValue('en')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.text()).not.toContain('private')
  expect(language().element.value).toBe('en')
  expect(submit().element.disabled).toBe(true)
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, values: { ...initial.values, locale: 'en' } })
  await view.get('.reload').trigger('click')
  await flushPromises()
  expect(view.get('[role=status]').text()).toBe('Applied')
  expect(settingsClient.apply).toHaveBeenCalledTimes(1)
})

it('leaving preserves review position and selection after cancel and discard', async () => {
  const { view, router, language } = await open('/')
  const combat = useCombatStore()
  await combat.seek(combat.last - 10000000000n)
  await combat.select({ startNs: at(10), endNs: at(20) })
  const { selection, position } = combat
  expect(position).not.toBeNull()
  expect(selection).not.toBeNull()
  combat.playing = true
  await router.push('/settings')
  await flushPromises()
  expect(combat.playing).toBe(false)
  await language().setValue('en')
  router.back()
  await flushPromises()
  await view.get('dialog[open] .stay').trigger('click')
  await flushPromises()
  expect(language().element.value).toBe('en')
  const leave = router.push('/')
  await flushPromises()
  await view.get('dialog[open] .discard').trigger('click')
  await leave
  await flushPromises()
  expect(router.currentRoute.value.path).toBe('/')
  expect(combat.position).toBe(position)
  expect(combat.selection).toEqual(selection)
  expect(settingsClient.apply).not.toHaveBeenCalled()
})

it('keeps desktop edits private, rejects an empty quiet interval and reports individual deliveries', async () => {
  const { view, submit } = await open()
  const store = useSettingsStore()
  const test = () => view.get<HTMLButtonElement>('button.test-notice')
  await view.get('.tray').trigger('click')
  await view.get('#inApp').setValue(true)
  expect(test().element.disabled).toBe(true)
  expect(store.committed?.values.desktop.tray).toBe(false)
  await view.get('.quiet').trigger('click')
  await view.get('#quietEnd').setValue('22:00')
  expect(submit().element.disabled).toBe(true)
  await view.get('#quietEnd').setValue('07:00')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(store.committed?.values.desktop.tray).toBe(true)
  expect(test().element.disabled).toBe(false)
  vi.spyOn(settingsClient,'test').mockResolvedValue({ inApp:'submitted', windows:'failed', onOverlay:'unavailable', mobile:'off' })
  await test().trigger('click')
  await flushPromises()
  expect(view.text()).toContain('測試通知')
  expect(view.text()).toContain('Windows · 失敗')
  expect(view.text()).toContain('覆蓋層 · 無法使用')
})

it('rebases only edited desktop fields after a concurrent change', async () => {
  const { view } = await open()
  await view.get('.tray').trigger('click')
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('conflict')
  vi.mocked(settingsClient.read).mockResolvedValueOnce({
    ...initial, values:{ ...initial.values, desktop: { ...initial.values.desktop, overlay: true } },
  })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.get('.tray').attributes('aria-checked')).toBe('true')
  expect(view.get('.overlay').attributes('aria-checked')).toBe('true')
})

it('tests only the adapter draft, then applies it locally without starting capture', async () => {
  const { view, submit, router } = await open()
  const core = useCoreStore()
  core.mode = 'recording'
  await flushPromises()
  expect(view.find('#adapter').exists()).toBe(false)
  core.mode = 'resume'
  const list = vi.spyOn(core, 'listDevices').mockImplementation(async () => {
    core.devices = [create(DeviceSchema, { name: 'eth0', description: 'Ethernet' })]
  })
  const probe = vi.spyOn(core, 'testDevice').mockResolvedValue(true)
  await flushPromises()
  expect(list).toHaveBeenCalledOnce()
  await view.get('#adapter').setValue('eth0')
  await view.get('#test-adapter').trigger('click')
  await flushPromises()
  expect(probe).toHaveBeenCalledWith('eth0')
  expect(view.text()).toContain('可開啟')
  expect(core.preferredDevice).toBe('')
  expect(submit().element.disabled).toBe(false)
  const leave = router.push('/')
  await flushPromises()
  await view.get('dialog .stay').trigger('click')
  await leave
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(core.preferredDevice).toBe('eth0')
  expect(core.sourceCommands).toBe(0)
  expect(settingsClient.apply).not.toHaveBeenCalled()
  await view.get('#adapter').setValue('')
  expect(view.text()).not.toContain('可開啟')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(core.preferredDevice).toBe('')
})

it('never saves a discarded adapter when a late read verifies other preferences', async () => {
  const { view, router, language } = await open()
  const core = useCoreStore()
  vi.spyOn(core, 'listDevices').mockImplementation(async () => {
    core.devices = [create(DeviceSchema, { name: 'eth0' })]
  })
  const save = vi.spyOn(core, 'applyDevice').mockReturnValue(true)
  core.mode = 'resume'
  await flushPromises()
  await view.get('#adapter').setValue('eth0')
  await language().setValue('ja')
  vi.mocked(settingsClient.apply).mockRejectedValueOnce('unknown')
  vi.mocked(settingsClient.read).mockRejectedValueOnce('unknown')
  await view.get('form').trigger('submit')
  await flushPromises()
  const read = Promise.withResolvers<SettingsRead>()
  vi.mocked(settingsClient.read).mockReturnValueOnce(read.promise)
  await view.get('.notice .reload').trigger('click')
  const leave = router.push('/')
  await flushPromises()
  await view.get('dialog .discard').trigger('click')
  await leave
  read.resolve({ ...initial, values: { ...initial.values, locale: 'ja' } })
  await flushPromises()
  expect(save).not.toHaveBeenCalled()
})

it.each([
  ['ja', '利用を確認できません', 'この端末に保存できません'],
  ['en', 'Could not verify', 'Could not save'],
] as const)('handles adapter failures and local write retries in %s', async (locale, failed, write) => {
  vi.mocked(settingsClient.read).mockResolvedValueOnce({ ...initial, values: { ...initial.values, locale } })
  const { view, submit } = await open()
  const core = useCoreStore()
  core.mode = 'resume'
  vi.spyOn(core, 'listDevices').mockImplementationOnce(async () => {
    core.devicesError = 'private detail'
  }).mockImplementation(async () => {
    core.devicesError = ''
    core.devices = [create(DeviceSchema, { name: 'eth0' })]
  })
  vi.spyOn(core, 'testDevice').mockResolvedValue(false)
  await flushPromises()
  expect(view.text()).toContain(failed)
  expect(view.text()).not.toContain('private detail')
  await view.get('.adapter .reload').trigger('click')
  await flushPromises()
  await view.get('#adapter').setValue('eth0')
  await view.get('#test-adapter').trigger('click')
  await flushPromises()
  expect(view.text()).toContain(failed)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementationOnce(() => { throw new Error('no space') })
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(view.text()).toContain(write)
  expect(core.preferredDevice).toBe('')
  expect(submit().element.disabled).toBe(false)
  await view.get('form').trigger('submit')
  expect(core.preferredDevice).toBe('eth0')
  localStorage.removeItem('mmk.device')
})

it('lets users opt into the minimap only when the overlay is enabled', async () => {
  const { view } = await open()
  const map = () => view.get<HTMLButtonElement>('.minimap')
  expect(map().element.disabled).toBe(true)
  await view.get('.overlay').trigger('click')
  expect(map().element.disabled).toBe(false)
  await map().trigger('click')
  expect(map().attributes('aria-checked')).toBe('true')
  await view.get('form').trigger('submit')
  await flushPromises()
  expect(useSettingsStore().committed?.values.desktop.minimap).toBe(true)
})

it('switches language in a recording without reloading data or applying settings', async () => {
  vi.mocked(settingsClient.read).mockRejectedValueOnce('unavailable')
  const { view, router, language } = await open('/')
  const core = useCoreStore()
  expect(view.find('#language').exists()).toBe(false)
  core.mode = 'recording'
  await flushPromises()
  const page = useCombatStore().page
  expect(page).toBeTruthy()
  vi.mocked(combatClient.query).mockClear()
  const path = view.get<HTMLInputElement>('form.sourcebar input')
  await path.setValue('demo.pcap')
  for (const [locale, play] of [['ja', '再生'], ['en', 'Play'], ['zh-TW', '播放']] as const) {
    await language().setValue(locale)
    expect(document.documentElement.lang).toBe(locale)
    expect(view.get('form.sourcebar button').text()).toBe(play)
    expect(view.get('form.sourcebar input').element).toBe(path.element)
    expect(path.element.value).toBe('demo.pcap')
    expect(useCombatStore().page).toBe(page)
  }
  expect(combatClient.query).not.toHaveBeenCalled()
  await router.push('/settings')
  await language().setValue('en')
  expect(view.find('button[type=submit]').exists()).toBe(false)
  await router.push('/')
  expect(language().element.value).toBe('en')
  expect(view.get('form.sourcebar button').text()).toBe('Play')
  expect(settingsClient.apply).not.toHaveBeenCalled()
  expect(useSettingsStore().committed).toBeNull()
  core.mode = 'live'
  await flushPromises()
  expect(view.find('#language').exists()).toBe(false)
  expect(document.documentElement.lang).toBe('zh-TW')
})
