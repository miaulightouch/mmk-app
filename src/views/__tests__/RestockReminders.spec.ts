import { mount, flushPromises } from '@vue/test-utils'
import { vi, it, expect } from 'vitest'
import { createPinia, setActivePinia } from 'pinia'
import { create } from '@bufbuild/protobuf'
import { nextTick } from 'vue'
import * as client from '../../core/client'
import * as ipc from '../../remote'
import * as content from '../../core/content'
import { useCoreStore } from '../../stores/core'
import { ContentReplySchema, ContentStatus, EntityAction, EntityKind, EventSchema, PageKind,
  PersonalProgressSchema, Region } from '../../proto/gen/mmk_pb'
import ProgressView from '../ProgressView.vue'

it('binds consent to an accepted resume snapshot, orders replacements and ignores late replies', async () => {
  setActivePinia(createPinia())
  const core = useCoreStore()
  let receive!: Parameters<typeof client.subscribe>[0]
  vi.spyOn(client, 'subscribe').mockImplementation(async cb => { receive = cb })
  vi.spyOn(client, 'launchMode').mockResolvedValue('resume')
  vi.spyOn(client, 'onState').mockResolvedValue(() => {})
  vi.spyOn(client, 'state').mockResolvedValue({ kind: 'Stopped', process_generation: '0' })
  vi.spyOn(client, 'ack').mockResolvedValue()
  vi.spyOn(content, 'queryContent').mockImplementation(async ({ body }) => {
    if (body.case !== 'page' || body.value.kind !== PageKind.SHOP_PRODUCT) throw Error()
    return create(ContentReplySchema, {
      region: Region.TW, sourceGeneration: 4n, status: ContentStatus.OK, revision: 7n,
      body: { case: 'page', value: { items: ['Daily', 'Weekly', 'None'].map((cycle, i) => ({
        body: { case: 'shopProduct' as const, value: {
          key: String(i + 1), paymentItem: 3, basePrice: 2,
          restockCycle: cycle, restockUtcOffsetMinutes: i === 2 ? 0 : 480,
        } },
      })) } },
    })
  })
  let first!: (accepted: boolean) => void
  const invoke = vi.spyOn(ipc, 'invoke').mockReturnValueOnce(new Promise(done => { first = done })).mockResolvedValue(true)
  await core.init()
  const scope = { region: Region.TW, sourceGeneration: 4n }
  const self = { instanceId: 1n, characterId: 'local' }
  const batch = create(EventSchema, { body: { case: 'facts', value: { facts: [
    { ...scope, body: { case: 'entity', value: {
      ...self, isLocal: true, kind: EntityKind.PLAYER, action: EntityAction.UPSERT,
    } } },
    { ...scope, body: { case: 'inventory', value: {
      ...self, liveCapture: true, sourceMs: 1797803970000n, details: {}, progress: {},
    } } },
  ] } } })
  const meta = { processGeneration: 2n, sourceWatermark: 4n, bytes: 99, legacyCaptureEnded: false,
    connection: { page: 5, subscription: 1 }, restock: { index: 1, visit: 9n } }
  receive(batch, meta)
  document.dispatchEvent(new Event('visibilitychange'))
  await nextTick()
  const open = async () => {
    const view = mount(ProgressView, { props: { progress: create(PersonalProgressSchema) } })
    await view.get('[data-tracking]').trigger('click')
    await flushPromises()
    return view
  }
  let view = await open()
  const box = () => view.get<HTMLInputElement>('[data-restock]')
  try {
    const before = ipc.serialize(core.sharedCharacter())
    await view.findAll('[data-track]')[2]!.trigger('click')
    expect(box().element.disabled).toBe(true)
    await view.get('[data-track]').trigger('click')
    expect(box().element.checked).toBe(false)
    expect(invoke).not.toHaveBeenCalled()
    await box().setValue(true)
    expect(invoke).toHaveBeenCalledWith('restock_apply', { intent: {
      page: 5, subscription: 1, sequence: 1, revision: '7', visit: '9', source: '4', process: '2', products: ['1'],
    } })
    await box().setValue(false)
    first(true)
    await flushPromises()
    expect(box().element.checked).toBe(false)
    await box().setValue(true)
    await view.get('[data-count]').setValue('7')
    view.unmount()
    view = await open()
    expect(box().element.checked).toBe(true)
    expect(invoke).toHaveBeenCalledTimes(3)
    expect(ipc.serialize(core.sharedCharacter())).toBe(before)
    await view.get('[data-track]').trigger('click')
    expect(invoke.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: ['1', '2'] })
    await view.findAll('[data-remove]')[1]!.trigger('click')
    expect(invoke.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: ['2'] })
    invoke.mockRejectedValueOnce(Error()).mockRejectedValueOnce(Error())
    await box().setValue(false)
    await flushPromises()
    expect(core.restock.uncertain).toBe(true)
    const calls = invoke.mock.calls.length
    await core.restock.check(core.restock.sequence)
    expect(invoke).toHaveBeenCalledTimes(calls)
    await view.get('.consent button').trigger('click')
    await flushPromises()
    expect(invoke).toHaveBeenCalledTimes(calls + 1)
    expect(invoke.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: [] })
    expect(core.restock.uncertain).toBe(false)
    await box().setValue(true)
    const obsolete = view.get('[data-remove]')
    receive(create(EventSchema, { body: { case: 'facts', value: { facts: [
      { ...scope, body: { case: 'zone', value: { zoneGeneration: 2n } } },
    ] } } }), { ...meta, restock: undefined })
    receive(batch, { ...meta, restock: { index: 1, visit: 11n } })
    document.dispatchEvent(new Event('visibilitychange'))
    await flushPromises()
    expect(box().element.checked).toBe(false)
    expect(invoke.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: [] })
    expect(core.trackedProducts.get('3')).toBe(7n)
    await obsolete.trigger('click')
    expect(core.trackedProducts.get('3')).toBe(7n)
  } finally {
    view.unmount()
    core.dispose()
    vi.restoreAllMocks()
  }
})
