import { create } from '@bufbuild/protobuf'
import { mount, flushPromises } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { afterEach, expect, it, vi } from 'vitest'
import GuildView from '../GuildView.vue'
import App from '../../App.vue'
import * as client from '../../core/client'
import * as ipc from '../../remote'
import { CaptureState, EntityAction, EntityKind, EventSchema, FactSchema, PersonalProgress_EntrySchema, Region, type Fact } from '../../proto/gen/mmk_pb'
import { useCoreStore } from '../../stores/core'
import { useSettingsStore } from '../../stores/settings'

const source = { region: Region.TW, sourceGeneration: 4n }
const a = { instanceId: 11n, characterId: '101', accountId: 'first' }
const b = { instanceId: 12n, characterId: '102', accountId: 'second' }
const now = 1797803970000n
function zone(zoneGeneration: bigint) {
  return create(FactSchema, { ...source, body: { case: 'zone', value: { zoneGeneration, zoneId: 88n } } })
}
function local(visit: bigint, { accountId, ...who } = a, patch = {}) {
  return create(FactSchema, {
    ...source, accountId, personalZone: visit, sourceZone: visit, ...patch,
    body: { case: 'entity', value: { ...who, isLocal: true, action: EntityAction.UPSERT, kind: EntityKind.PLAYER } },
  })
}
function full(visit: bigint, { accountId, ...who } = a, ms = now, patch = {}) {
  return create(FactSchema, {
    ...source, accountId, tsNs: ms * 1000000n, personalZone: visit, sourceZone: visit, ...patch,
    body: { case: 'inventory', value: {
      ...who, liveCapture: true, sourceMs: ms, gold: visit, details: { weight: Number(visit) },
      progress: { purchasesComplete: true, manualTabsComplete: true, daily: [{ key: visit }] },
    } },
  })
}

async function listen() {
  setActivePinia(createPinia())
  const core = useCoreStore()
  let receive!: Parameters<typeof client.subscribe>[0]
  let notify!: Parameters<typeof client.onState>[0]
  let frame!: () => void
  vi.stubGlobal('requestAnimationFrame', (cb: () => void) => { frame = cb; return 1 })
  vi.spyOn(client, 'subscribe').mockImplementation(async cb => { receive = cb })
  vi.spyOn(client, 'launchMode').mockResolvedValue('resume')
  vi.spyOn(client, 'onState').mockImplementation(async cb => { notify = cb; return () => {} })
  vi.spyOn(client, 'state').mockResolvedValue({ kind: 'Stopped', process_generation: '0' })
  vi.spyOn(client, 'ack').mockResolvedValue()
  const invoke = vi.spyOn(ipc, 'invoke').mockResolvedValue(true)
  await core.init()
  const send = (facts: Fact[], visit?: bigint, sourceWatermark = 4n) => {
    receive(create(EventSchema, { body: { case: 'facts', value: { facts } } }), {
      processGeneration: 2n, sourceWatermark, bytes: 99, legacyCaptureEnded: false,
      connection: { page: 5, subscription: 1 }, restock: visit ? { index: facts.length - 1, visit } : undefined,
    })
    frame()
  }
  function drop() {
    notify({
      kind: 'Running', process_generation: '2', contract_major: 1, core_version: '', dev_build: false,
      pongs: 1, pong_age_ms: 0, rtt_ms: 0, app_dropped: 0, interrupted: false, resend_error: null, live_error: null,
      status: {
        state: CaptureState.RUNNING, error: '', packets: 1, latency_ms: 1, pcap_dropped: 0,
        connections: 1, frames: 1, gaps: 0, resyncs: 0, messages: 1, unreadable: 0, unknown_opcodes: 0,
        facts: 1, facts_dropped: 1, pending_dropped: 0, bytes_out: 0, decode_latency: null, output_latency: null,
      },
    })
  }
  async function select() {
    core.trackedProducts.set('3', 7n)
    core.restock.replace(['3'], 5n)
    await flushPromises()
    expect(core.restock.enabled).toBe(true)
  }
  return { core, send, select, drop, invoke }
}

afterEach(() => {
  useCoreStore().dispose()
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

it.each(['normal', 'missing', 'both missing', 'one batch', 'drop before', 'drop after'])(
  'switches owners, requiring a new accepted snapshot and consent (%s)', async kind => {
    const { core, send, select, drop, invoke } = await listen()
    send([...(kind === 'both missing' ? [] : [zone(1n)]), local(1n), full(1n)], 9n)
    await select()
    if (kind === 'drop before') drop()
    if (kind === 'normal') send([zone(2n)])
    if (kind === 'one batch') {
      send([full(1n), local(2n, b), full(2n, b)], 12n)
    } else {
      send([local(2n, b)])
      expect(core.character.inventory).toBeUndefined()
      expect(core.restock.visit).toBeUndefined()
      send([full(2n, b)])
      expect(core.restock.visit).toBeUndefined()
      send([full(2n, b)], 12n)
    }
    expect(core.trackedProducts.size).toBe(0)
    expect(core.restock.enabled).toBe(false)
    expect(core.restock.visit?.visit).toBe('12')
    expect(core.character.inventory).toMatchObject({
      characterId: '102', details: { weight: 2 },
      progress: { daily: [{ key: 2n }], purchasesComplete: kind === 'normal' },
    })
    expect(core.character.guildVisit).toBe(kind === 'normal' ? 2n : undefined)
    await select()
    expect(invoke.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: ['3'], visit: '12' })
    if (kind === 'drop after') {
      drop()
      send([zone(1n), local(1n), full(1n), full(2n, b)], 13n)
      expect(core.character.confirmed).toBe(false)
      expect(core.restock.visit).toBeUndefined()
      send([local(2n, b), full(2n, b)], 14n)
      await select()
    }
    const sequence = core.restock.sequence
    const remove = local(1n, b)
    if (remove.body.case === 'entity') remove.body.value.action = EntityAction.REMOVE
    send([remove, local(1n), full(1n), zone(1n), local(1n), full(1n), zone(2n)])
    expect(core.character.inventory?.characterId).toBe('102')
    expect(core.character.inventory?.progress?.purchasesComplete).toBe(kind === 'normal')
    expect(core.restock.sequence).toBe(sequence)
    expect(core.restock.enabled).toBe(true)
    expect(core.trackedProducts.get('3')).toBe(7n)
  },
)

it.each(['normal', 'inferred', 'personal only', 'legacy source only'])(
  'keeps a valid plan but retires same-owner consent before a fresh baseline (%s)', async kind => {
    const { core, send, select } = await listen()
    const stamp = kind === 'personal only' ? { sourceZone: undefined } :
      kind === 'legacy source only' ? { personalZone: undefined } : {}
    send([zone(1n), local(1n), full(1n)], 9n)
    await select()
    if (kind === 'normal') send([zone(2n)])
    send([local(2n, a, stamp)])
    expect(core.trackedProducts.get('3')).toBe(7n)
    expect(core.character.inventory?.progress?.purchasesComplete).toBe(false)
    expect(core.restock.visit).toBeUndefined()
    expect(core.restock.enabled).toBe(false)
    send([full(1n, a, now + 1n)], 9n)
    expect(core.restock.visit).toBeUndefined()
    // An earlier timestamp belongs to the new visit, released after identification.
    send([full(2n, a, now - 1n, stamp)], 10n)
    expect(core.character.inventory?.gold).toBe(2n)
    expect(core.restock.visit?.visit).toBe('10')
    expect(core.restock.enabled).toBe(false)
    expect(core.trackedProducts.get('3')).toBe(7n)
  },
)

it('rejects untrusted or unpaired observations without advancing the player or source clock', async () => {
  const { core, send, select } = await listen()
  send([zone(1n), local(1n), full(1n)], 9n)
  await select()
  const invalid = ['0', '01', '-1', '+1', '', 'opaque', '9223372036854775808']
  send([...invalid.map(characterId => local(3n, { ...b, characterId })),
    local(3n, { ...b, instanceId: 0n }), local(3n, b, { region: Region.JP }),
    local(3n, b, { sourceGeneration: 3n }), local(3n, b, { sourceZone: 4n }), local(0n, b),
    full(3n, a, now + 9n), full(1n, b, now + 8n)])
  expect(core.character.missionSourceMs).toBe(now)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
  expect(core.restock.enabled).toBe(true)
  send([local(2n, b), full(2n, b)], 10n)
  expect(core.character.inventory?.characterId).toBe('102')
  send([local(2n, { ...b, characterId: 'opaque' }), local(3n, a, { sourceZone: 2n })])
  expect(core.character.inventory?.characterId).toBe('102')
  send([zone(2n), local(2n, b), full(2n, b, now, { tsNs: now * 1000000n + 1n })], 10n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
  expect(core.character.guildVisit).toBe(2n)
  send([zone(1n), local(1n), full(1n)].map(f => ({ ...f, sourceGeneration: 5n })), 11n, 5n)
  expect(core.character.inventory?.gold).toBe(1n)
})

it.each(['poll', 'check', 'shown', 'same owner'])('drops the old visit’s notices and refreshes shared details (%s)', async stage => {
  vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] })
  const { core, send, select, invoke } = await listen()
  const next = stage === 'same owner' ? a : b
  const anonymous = { accountId: undefined }
  send([zone(1n), local(1n, a, anonymous), full(1n, a, now, anonymous)], 9n)
  await select()
  vi.spyOn(useSettingsStore(), 'init').mockResolvedValue()
  const held = Promise.withResolvers<unknown>()
  const notices = ['work', 'restock']
  const check = { enabled: true, policy: 0, until: Date.now() + 5000 }
  let published = ''
  let waiting = true
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd === 'active_reminders') return !waiting ? ['daily'] : stage === 'poll' ? held.promise : notices
    if (cmd === 'restock_check') return stage === 'check' ? held.promise : check
    if (cmd === 'remote_active') return 3
    if (cmd === 'remote_publish') published = String(args?.character)
    return cmd === 'restock_apply' ? true : null
  })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/', component: { render: () => null } }] })
  const view = mount(App, { global: { plugins: [router] } })
  try {
    await flushPromises()
    send([local(1n)]) // legal account enrichment
    await flushPromises()
    expect(core.restock.enabled).toBe(true)
    expect(view.findAll('.work-notice > div')).toHaveLength(stage === 'poll' ? 0 : stage === 'check' ? 1 : 2)
    send([local(2n, next)])
    await flushPromises()
    expect(view.find('.work-notice').exists()).toBe(false)
    waiting = false
    held.resolve(stage === 'poll' ? notices : check)
    await flushPromises()
    expect(view.find('.work-notice').exists()).toBe(false)
    if (stage === 'check' || stage === 'poll') expect(JSON.parse(published).character.snapshot).toBeUndefined()
    send([full(2n, next)], 10n)
    await vi.advanceTimersByTimeAsync(1001)
    expect(view.findAll('.work-notice > div')).toHaveLength(1)
    const shared = JSON.parse(published)
    expect(shared.character.snapshot.characterId).toBe(next.characterId)
    expect(shared.character.snapshot.details.weight).toBe(2)
    expect(shared.character).not.toHaveProperty('guildVisit')
    expect(shared.character).not.toHaveProperty('personalVisit')
    expect(shared.character).not.toHaveProperty('inferredVisit')
    expect(shared.character).not.toHaveProperty('account')
    expect(shared.character).not.toHaveProperty('stampedPlayer')
  } finally {
    view.unmount()
  }
})

it('does not promote zero visits, untagged replacements, or foreign shop updates', async () => {
  const { core, send } = await listen()
  send([local(0n), full(0n)], 7n)
  expect(core.character.inventory).toBeUndefined()
  expect(core.restock.visit).toBeUndefined()
  send([local(2n, b), full(2n, b)], 9n)
  const untagged = { personalZone: undefined, sourceZone: undefined }
  const shop = (manual: boolean) => create(FactSchema, {
    ...source, accountId: b.accountId, tsNs: (now + 4n) * 1000000n, personalZone: 3n,
    body: { case: 'inventory', value: {
      instanceId: b.instanceId, characterId: b.characterId, liveCapture: true, sourceMs: now + 4n,
      shopUpdate: true, progress: manual ? { manualTabsComplete: true, manualTabs: [2] } : { shops: [{ key: 1n }] },
    } },
  })
  send([shop(true), shop(false), full(1n, b, now + 4n, untagged)])
  expect(core.character.inventory?.gold).toBe(2n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(false)
  expect(core.character.missionSourceMs).toBe(now)
  expect(core.restock.visit?.visit).toBe('9')
  send([local(1n, a, untagged), full(1n, a, now + 4n, untagged)])
  expect(core.character.inventory?.characterId).toBe('102')
})

it('closes the old guild history on a missed zone before a delayed response can append', async () => {
  const { core, send, invoke } = await listen()
  send([zone(1n), local(1n), full(1n)], 9n)
  const view = mount(GuildView, { global: { stubs: { RouterLink: true } } })
  const held = Promise.withResolvers<unknown>()
  try {
    const history = '[aria-controls="guild-history"]'
    invoke.mockResolvedValueOnce({ rows: [{ ms: 1000, text: 'old row' }], before: '123' })
    await view.get(history).trigger('click')
    await flushPromises()
    expect(view.text()).toContain('old row')
    invoke.mockReturnValueOnce(held.promise)
    await view.get('ol + button').trigger('click')
    send([local(2n, b)])
    held.resolve({ rows: [{ ms: 999, text: 'late row' }] })
    await flushPromises()
    expect(core.character.guildVisit).toBeUndefined()
    expect(view.find(history).exists()).toBe(false)
    expect(view.findAll('li')).toHaveLength(0)
  } finally {
    view.unmount()
  }
})

it('requires a fresh baseline even when an old packet is repeated verbatim', async () => {
  const { core, send, select } = await listen()
  const old = full(1n)
  send([zone(1n), local(1n), old], 9n)
  await select()
  send([local(2n), old], 9n)
  expect(core.restock.visit).toBeUndefined()
  send([full(2n)], 10n)
  await select()
  const untagged = { sourceZone: undefined, personalZone: undefined }
  const delta = create(FactSchema, {
    ...source, accountId: a.accountId, body: { case: 'inventory', value: {
      instanceId: a.instanceId, characterId: a.characterId, sourceMs: now, itemUpdate: { change: { case: 'weight', value: 12 } },
    } },
  })
  send([delta])
  expect(core.character.inventory?.details?.weight).toBe(12)
  const remove = local(2n, a, untagged)
  if (remove.body.case === 'entity') remove.body.value.action = EntityAction.REMOVE
  send([remove])
  expect(core.restock.visit).toBeUndefined()
  expect(core.character.confirmed).toBe(false)
  send([zone(2n), local(1n, b, untagged), full(1n, b, now, untagged)])
  expect(core.character.inventory).toBeUndefined()
})

it('refuses malformed numeric identities before an initial marker, without blocking a valid earlier visit', async () => {
  const { core, send } = await listen()
  for (const characterId of ['', '0', '-8', '+9', '01', '9223372036854775808']) {
    const invalid = { ...a, characterId }
    send([local(3n, invalid), full(3n, invalid)])
    expect(core.character.confirmed).toBe(false)
  }
  send([local(2n, b), full(2n, b)], 10n)
  expect(core.character.inventory?.characterId).toBe('102')
})

it('retires the old player while another connection has only sent its Zone', async () => {
  const { core, send, select } = await listen()
  send([zone(1n), local(1n), full(1n)], 9n)
  await select()
  send([zone(2n)])
  expect(core.trackedProducts.get('3')).toBe(7n)
  const remove = local(1n, a, { personalZone: undefined, accountId: undefined })
  if (remove.body.case === 'entity') remove.body.value.action = EntityAction.REMOVE
  send([remove])
  expect(core.character.confirmed).toBe(false)
  expect(core.character.inventory).toBeUndefined()
  expect(core.trackedProducts.size).toBe(0)
})

it('keeps the new visit when the same instance has a delayed title or retirement', async () => {
  const { core, send, select } = await listen()
  const title = (sourceZone: bigint, key: string) => create(FactSchema, {
    ...source, sourceZone, accountId: a.accountId,
    body: { case: 'visibleTitles', value: { instanceId: a.instanceId, keys: [key] } },
  })
  send([zone(1n), local(1n), full(1n)], 9n)
  send([local(2n), title(2n, 'new'), full(2n)], 10n)
  await select()
  const remove = local(1n, a, { personalZone: undefined, accountId: undefined })
  if (remove.body.case === 'entity') remove.body.value.action = EntityAction.REMOVE
  send([title(1n, 'old'), remove])
  expect(core.character.titleKeys).toEqual(['new'])
  expect(core.character.inventory?.gold).toBe(2n)
  expect(core.restock.enabled).toBe(true)
})

it.each(['identical', 'same timestamp', 'normal'])(
  'requires fresh shop evidence only across a delayed Zone (%s)', async kind => {
    const { core, send, select } = await listen()
    const ns = now * 1000000n + 10n
    const inventory = (offset: bigint, count: bigint) => {
      const f = full(2n, b, now, { tsNs: ns + offset })
      if (f.body.case === 'inventory' && f.body.value.progress) {
        f.body.value.progress.shops.push(create(PersonalProgress_EntrySchema, { key: 3n, count, timeRaw: now }))
      }
      return f
    }
    send([zone(1n), local(1n), full(1n)], 9n)
    const normal = kind === 'normal'
    send([...(normal ? [zone(2n)] : []), local(2n, b), inventory(0n, 2n)], 10n)
    await select()
    const count = kind === 'identical' ? 2n : 3n
    send([zone(2n), inventory(-1n, 6n), inventory(0n, count)], 10n)
    expect(core.character.inventory?.progress).toMatchObject({
      purchasesComplete: normal, manualTabsComplete: normal, shops: [{ count }],
    })
    const shared = JSON.parse(ipc.serialize(core.sharedCharacter())).character
    expect(shared.snapshot.progress.purchasesComplete).toBe(normal)
    expect(shared).not.toHaveProperty('ownerVisit')
    expect(shared).not.toHaveProperty('shopBeforeZoneNs')
    expect(core.character.guildVisit).toBe(normal ? 2n : undefined)
    expect(core.restock.enabled).toBe(true)
    send([inventory(1n, 4n)], 10n)
    expect(core.character.inventory?.progress).toMatchObject({
      purchasesComplete: true, manualTabsComplete: true, shops: [{ count: 4n }],
    })
    expect(core.restock.enabled).toBe(true)
  },
)

it('keeps the shop cutoff on account enrichment but releases it for a different player or visit', async () => {
  const { core, send } = await listen()
  const anonymous = { accountId: undefined }
  send([local(2n, b, anonymous), full(2n, b, now, anonymous)], 9n)
  send([zone(2n), local(2n, b), full(2n, b)], 9n)
  expect(core.character.accountKnown).toBe(true)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(false)
  send([local(2n, a), full(2n, a, now - 1n)], 10n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
  send([local(3n, a), full(3n, a), zone(3n)], 11n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(false)
  send([zone(4n), local(4n, a), full(4n, a, now - 1n)], 12n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
})

it('requires a new identity and full evidence after losing an inferred player', async () => {
  const { core, send, drop } = await listen()
  send([local(2n, b), full(2n, b)], 9n)
  drop()
  send([zone(1n), local(1n), full(1n), zone(2n), full(2n, b)], 10n)
  expect(core.character.confirmed).toBe(false)
  expect(core.restock.visit).toBeUndefined()
  send([local(2n, b)])
  expect(core.character.inventory).toBeUndefined()
  send([full(2n, b, now + 1n)], 11n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
  expect(core.restock.visit?.visit).toBe('11')
})

it.each([-1n, 0n, 1n])('does not bind a legacy player to its first Zone by replaying a full at %s ns', async offset => {
  const { core, send, select } = await listen()
  const legacy = { personalZone: undefined }
  const ns = now * 1000000n + 10n
  send([local(2n, b, legacy), full(2n, b, now, { ...legacy, tsNs: ns })], 9n)
  await select()
  send([zone(2n)])
  const repeated = full(2n, b, now, { ...legacy, tsNs: ns + offset })
  if (offset && repeated.body.case === 'inventory') repeated.body.value.gold = 8n
  send([repeated], 10n)
  expect(core.character.inventory?.gold).toBe(2n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(false)
  expect(JSON.parse(ipc.serialize(core.sharedCharacter())).character.snapshot.progress.purchasesComplete).toBe(false)
  expect(core.character.guildVisit).toBeUndefined()
  expect(core.restock.visit).toBeUndefined()
  expect(core.trackedProducts.get('3')).toBe(7n)
  send([local(2n, b, legacy), full(2n, b, now + 1n, legacy)], 11n)
  expect(core.character.inventory?.progress?.purchasesComplete).toBe(true)
  expect(core.restock.visit?.visit).toBe('11')
  expect(core.restock.enabled).toBe(false)
})
