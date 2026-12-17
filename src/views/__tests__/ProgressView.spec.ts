import { create } from '@bufbuild/protobuf'
import { mount } from '@vue/test-utils'
import { it, expect } from 'vitest'
import ProgressView from '../ProgressView.vue'
import { PersonalProgressSchema } from '../../proto/gen/mmk_pb'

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
 wrapper.unmount()
})
