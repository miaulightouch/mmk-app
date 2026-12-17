import { create } from '@bufbuild/protobuf'
import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { nextTick } from 'vue'
import { defaults } from '../../settings/client'
import { useSettingsStore } from '../../stores/settings'
import { it, expect, beforeEach } from 'vitest'
import ProgressView from '../ProgressView.vue'
import { PersonalProgressSchema } from '../../proto/gen/mmk_pb'

beforeEach(() => {
  setActivePinia(createPinia())
  useSettingsStore().committed = {
    values: { desktop: defaults, automatic: true, field: false, locale: 'zh-TW' },
    invalid: [], blocked: null,
  }
})

it('filters a snapshot by claim and key and resets filters on tab switch',async()=>{
  const progress=create(PersonalProgressSchema,{
    daily:[{key:21n,claimed:true},{key:22n,claimed:false}],
    shops:[{key:31n,count:3n}],
  })
  const wrapper=mount(ProgressView,{props:{progress}})
  expect(wrapper.findAll('tbody tr')).toHaveLength(2)
  await wrapper.get('input[type=checkbox]').setValue(true)
  expect(wrapper.get('tbody').text()).toContain('22')
  expect(wrapper.findAll('tbody tr')).toHaveLength(1)
  await wrapper.get('input[type=search]').setValue('21')
  expect(wrapper.find('tbody').exists()).toBe(false)
  await wrapper.findAll('button').find(b=>b.text().includes('商店'))!.trigger('click')
  expect(wrapper.get('tbody').text()).toContain('31')
})

it('anchors replay estimates to source time',async()=>{
 const sourceMs=1700000000000n
 const progress=create(PersonalProgressSchema,{work:[{key:4n,finishMs:sourceMs+62000n}]})
 const wrapper=mount(ProgressView,{props:{progress,sourceMs}})
 await wrapper.findAll('button').find(b=>b.text().includes('加工'))!.trigger('click')
 expect(wrapper.get('tbody').text()).toContain('1分 2秒')
 const settings = useSettingsStore()
 const filter = wrapper.get<HTMLInputElement>('input[type=search]')
 await filter.setValue('4')
 for (const [locale, label, duration] of [['ja', '番号で絞り込み', '1分 2秒'], ['en', 'Filter by code', '1m 2s']] as const) {
   settings.committed = { ...settings.committed!, values: { ...settings.committed!.values, locale } }
   await nextTick()
   expect(filter.attributes('aria-label')).toBe(label)
   expect(filter.element.value).toBe('4')
   expect(wrapper.get('tbody').text()).toContain(duration)
   expect(wrapper.get('tbody').text()).toContain(new Date(Number(sourceMs + 62000n)).toLocaleString(locale, {
     year:'numeric', month:'2-digit', day:'2-digit', hour:'2-digit', minute:'2-digit', hour12:false,
   }))
 }
 wrapper.unmount()
})
