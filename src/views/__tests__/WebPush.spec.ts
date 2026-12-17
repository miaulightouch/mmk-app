import { afterEach, expect, it, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { changePush, currentPush } from '../../webPush'
import { invoke } from '../../remote'
import RemoteDevices from '../RemoteDevices.vue'
import { screenWake } from '../../screenWake'

vi.mock('../../remote', () => ({invoke:vi.fn()}))
afterEach(()=>{
  vi.unstubAllGlobals()
  vi.resetAllMocks()
  screenWake.failed.value=false
})

function setup(permission='granted', existing=false){
  const subscription={endpoint:'https://fcm.googleapis.com/test',unsubscribe:vi.fn().mockResolvedValue(true)}
  const pushManager={
    getSubscription:vi.fn().mockResolvedValue(existing ? subscription : null),
    subscribe:vi.fn().mockResolvedValue(subscription),
  }
  const serviceWorker={register:vi.fn(), ready:Promise.resolve({pushManager}),getRegistration:vi.fn().mockResolvedValue({pushManager})}
  vi.stubGlobal('navigator',{serviceWorker})
  vi.stubGlobal('PushManager',class {})
  vi.stubGlobal('Notification',{requestPermission:vi.fn().mockResolvedValue(permission)})
  vi.stubGlobal('isSecureContext',true)
  return {subscription,pushManager,serviceWorker}
}

it('never registers without permission',async()=>{
  const {serviceWorker}=setup('denied')
  await expect(changePush(true)).rejects.toThrow()
  expect(serviceWorker.register).not.toHaveBeenCalled()
  expect(invoke).not.toHaveBeenCalled()
})
it('uses the session public key and only sends the endpoint',async()=>{
  const {pushManager,subscription}=setup()
  vi.mocked(invoke).mockResolvedValueOnce('test').mockResolvedValueOnce(true)
  expect(await changePush(true)).toBe(true)
  expect(pushManager.subscribe).toHaveBeenCalledWith({userVisibleOnly:true,applicationServerKey:'test'})
  expect(invoke).toHaveBeenLastCalledWith('push_update',{op:'add',endpoint:subscription.endpoint})
})
it('rolls back browser subscription on server failure',async()=>{
  const {subscription}=setup()
  vi.mocked(invoke).mockResolvedValueOnce('test').mockRejectedValueOnce(Error())
  await expect(changePush(true)).rejects.toThrow()
  expect(subscription.unsubscribe).toHaveBeenCalledOnce()
})
it('checks and removes without requesting permission',async()=>{
  const {subscription}=setup('granted',true)
  vi.mocked(invoke).mockResolvedValueOnce(true).mockResolvedValueOnce(false)
  expect(await currentPush()).toBe(true)
  expect(await changePush(false)).toBe(false)
  expect(invoke).toHaveBeenLastCalledWith('push_update',{op:'remove',endpoint:subscription.endpoint})
  expect(subscription.unsubscribe).toHaveBeenCalledOnce()
  expect(Notification.requestPermission).not.toHaveBeenCalled()
})
it('shares wake failure and dismissal between remote controls',async()=>{
  vi.stubGlobal('isSecureContext',false)
  screenWake.failed.value=true
  const controls=mount(RemoteDevices,{props:{locale:'zh-TW'}})
  await flushPromises()
  expect(controls.get('.awake').text()).toContain('常亮')
  expect(controls.get('aside').text()).toContain('常亮已停止')
  await controls.get('aside button').trigger('click')
  expect(screenWake.failed.value).toBe(false)
  controls.unmount()
})

it('keeps one subscription operation across route changes',async()=>{
  const {pushManager}=setup()
  const prompt=Promise.withResolvers<NotificationPermission>()
  vi.mocked(Notification.requestPermission).mockReturnValueOnce(prompt.promise)
  vi.mocked(invoke).mockResolvedValueOnce('test').mockResolvedValueOnce(true)
  const mountPage=()=>mount(RemoteDevices,{props:{locale:'zh-TW'}})
  const first=mountPage()
  await flushPromises()
  await first.get('button[title]').trigger('click')
  first.unmount()
  const next=mountPage()
  await flushPromises()
  expect(next.get('button[title]').attributes('disabled')).toBeDefined()
  await next.get('button[title]').trigger('click')
  prompt.resolve('granted')
  await flushPromises()
  expect(pushManager.subscribe).toHaveBeenCalledOnce()
  expect(next.get('button[title]').attributes('aria-pressed')).toBe('true')
  next.unmount()
})
it('resyncs after partial unsubscribe failure',async()=>{
  const {subscription}=setup('granted',true)
  vi.mocked(invoke).mockResolvedValueOnce(true).mockResolvedValueOnce(false).mockResolvedValueOnce(false)
  subscription.unsubscribe.mockRejectedValueOnce(Error())
  const page=mount(RemoteDevices,{props:{locale:'zh-TW'}})
  await flushPromises()
  await page.get('button[title]').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('push_update',{op:'status',endpoint:subscription.endpoint})
  expect(page.get('button[title]').attributes('aria-pressed')).toBe('false')
  expect(page.find('aside').exists()).toBe(true)
  page.unmount()
})
