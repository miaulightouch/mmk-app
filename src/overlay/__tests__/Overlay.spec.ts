import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import Overlay from '../DamageOverlay.vue'

it('shows scheduled automatic restocking without any purchase or inventory claims', async () => {
  const view = mount(Overlay, { props: {
    locale: 'en', notice: false, damage: null, reminders: ['restock'] as const,
  } })
  expect(view.text()).toContain('scheduled to restock automatically')
  await view.setProps({ locale: 'ja' })
  expect(view.text()).toContain('自動入荷')
  await view.setProps({ locale: 'zh-TW' })
  expect(view.text()).toContain('預計在 1 分鐘內自動補貨')
})

it('distinguishes expiring quests from reset notices', async () => {
  const view = mount(Overlay, { props: {
    locale: 'en', notice: false, damage: null, reminders: ['quest'] as const,
  } })
  expect(view.text()).toContain('quest expires')
  await view.setProps({ locale: 'ja' })
  expect(view.text()).toContain('クエスト')
  await view.setProps({ locale: 'zh-TW' })
  expect(view.text()).toContain('任務即將到期')
  await view.setProps({ reminders: [] })
  expect(view.text()).toBe('')
})

it('shows daily and weekly reset notices in the selected language and clears them', async () => {
  const view = mount(Overlay, { props: {
    locale: 'en', notice: false, damage: null, reminders: ['daily', 'weekly'] as const,
  } })
  expect(view.text()).toContain('Daily missions reset')
  expect(view.text()).toContain('Weekly missions reset')
  expect(view.text()).not.toContain('Processing')
  await view.setProps({locale:'ja', reminders: ['weekly']})
  expect(view.text()).toContain('ウィークリー')
  await view.setProps({locale:'zh-TW', reminders: ['daily', 'work']})
  expect(view.text()).toContain('每日任務')
  expect(view.text()).toContain('加工')
  await view.setProps({reminders: []})
  expect(view.text()).toBe('')
})

it('renders the entire party denominator, warnings and absent damage without fabricated zeroes', () => {
  const view = mount(Overlay, { props: {
    locale: 'en', notice: true,
    damage: {
      total: '200', count: 6, duration: '18000000000', estimated: true,
      protocolVersionState: 'compatible', completeness: 'incomplete', version: '12',
      target: { session: { process:'4', source:'1' } },
      rows: [{instanceId:'1',damage:'100'}, {instanceId:'2',damage:null}],
    },
  } })
  expect(view.text()).toContain('50.0%')
  expect(view.text()).toContain('00:18')
  expect(view.text()).toContain('—')
  expect(view.text()).toContain('Incomplete data')
  expect(view.text()).toContain('Estimated')
  expect(view.text()).toContain('unverified')
  expect(view.text()).toContain('Test notification')
})

it('shows the next work countdown without combat, separates real reminders and clears both', async () => {
  const props = {locale:'en' as const, damage:null, notice:false, workSeconds:3661, reminders:['work'] as const}
  const view = mount(Overlay, {props})
  expect(view.text()).toContain('01:01:01')
  expect(view.text()).toContain('within a minute')
  expect(view.text()).not.toContain('Test notification')
  await view.setProps({locale:'ja', workSeconds:1, reminders:[]})
  expect(view.text()).toContain('加工')
  expect(view.text()).toContain('00:00:01')
  await view.setProps({workSeconds:null})
  expect(view.text()).toBe('')
})

it('shows last known positions without combat and clears the map when the source ends', async () => {
  const view = mount(Overlay, {props: {
    locale: 'en', notice: false, damage: null,
    minimap: { here: [2, 3], party: [[7, 8]], gates: [[-3, 3]] },
  }})
  expect(view.text()).toContain('Moon gate')
  const x = (kind: string) => Number(view.get('svg .' + kind).attributes('cx'))
  const y = (kind: string) => Number(view.get('svg .' + kind).attributes('cy'))
  expect(x('gate')).toBeLessThan(x('self'))
  expect(x('ally')).toBeGreaterThan(x('self'))
  expect(y('ally')).toBeLessThan(y('self'))
  expect(x('ally') - x('self')).toBeCloseTo(y('self') - y('ally'))
  await view.setProps({locale: 'ja', minimap: { here: [0,0], party: [], gates: [] }})
  expect(view.text()).toContain('ムーンゲート')
  expect(view.find('svg .ally').exists()).toBe(false)
  expect(Number.isFinite(x('self'))).toBe(true)
  await view.setProps({locale: 'zh-TW'})
  expect(view.text()).toContain('月門')
  await view.setProps({minimap: null})
  expect(view.find('main').exists()).toBe(false)
})
