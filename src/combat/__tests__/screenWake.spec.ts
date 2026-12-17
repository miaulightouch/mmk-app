import { afterEach, expect, it, vi } from 'vitest'
import { createWakeControl } from '../../screenWake'

const control = createWakeControl()
const request = vi.fn()
const sentinel = () => Object.assign(new EventTarget(), { release: vi.fn(async () => {}) })

function visibility(hidden: boolean) {
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(hidden)
  document.dispatchEvent(new Event('visibilitychange'))
}

function setup() {
  visibility(false)
  vi.stubGlobal('navigator', { wakeLock: { request } })
  control.toggle()
}

afterEach(() => {
  control.stop()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  request.mockReset()
})

it('reacquires on return, ignores old releases and stops on toggle', async () => {
  const first = sentinel(), second = sentinel()
  request.mockResolvedValueOnce(first).mockResolvedValueOnce(second)
  setup()
  await Promise.resolve()
  expect(request).toHaveBeenCalledWith('screen')
  visibility(true)
  expect(first.release).toHaveBeenCalledOnce()
  visibility(false)
  await Promise.resolve()
  first.dispatchEvent(new Event('release'))
  expect(control.active.value).toBe(true)
  control.toggle()
  expect(second.release).toHaveBeenCalledOnce()
  visibility(false)
  expect(request).toHaveBeenCalledTimes(2)
})

it('discards a late grant after disconnect', async () => {
  const late = sentinel()
  request.mockResolvedValue(late)
  setup()
  control.stop()
  await Promise.resolve()
  expect(late.release).toHaveBeenCalledOnce()
  expect(control.active.value).toBe(false)
})

it('allows retry after denial and reflects system revocation', async () => {
  const lock = sentinel()
  request.mockRejectedValueOnce(new Error()).mockResolvedValueOnce(lock)
  setup()
  await Promise.resolve()
  expect(control.failed.value).toBe(true)
  control.toggle()
  await Promise.resolve()
  expect(control.active.value).toBe(true)
  lock.dispatchEvent(new Event('release'))
  expect(control.failed.value).toBe(true)
  expect(control.enabled.value).toBe(false)
})
