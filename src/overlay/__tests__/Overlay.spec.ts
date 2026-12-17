import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import Overlay from '../DamageOverlay.vue'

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
  const props = {locale:'en' as const, damage:null, notice:false, workSeconds:3661, workNotice:true}
  const view = mount(Overlay, {props})
  expect(view.text()).toContain('01:01:01')
  expect(view.text()).toContain('within a minute')
  expect(view.text()).not.toContain('Test notification')
  await view.setProps({locale:'ja', workSeconds:1, workNotice:false})
  expect(view.text()).toContain('加工')
  expect(view.text()).toContain('00:00:01')
  await view.setProps({workSeconds:null})
  expect(view.text()).toBe('')
})
