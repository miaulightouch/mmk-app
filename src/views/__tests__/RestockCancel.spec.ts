import { vi, it, expect, afterEach } from 'vitest'
import { flushPromises } from '@vue/test-utils'
import * as ipc from '../../remote'
import { useRestockReminders } from '../../stores/restockReminders'

afterEach(() => vi.restoreAllMocks())

function start(active = true) {
  const reminders = useRestockReminders()
  reminders.witness({ bytes: 3, processGeneration: 1n, sourceWatermark: 2n, legacyCaptureEnded: false,
    connection: { page: 1, subscription: 2 }, restock: { index: 0, visit: 1n } })
  if (active) reminders.replace(['1'], 5n)
  return reminders
}

it('retries a transient IPC cancellation failure without renewing or opting back in', async () => {
  const send = vi.spyOn(ipc, 'invoke').mockResolvedValueOnce(true).mockRejectedValueOnce(Error()).mockResolvedValue(true)
  const reminders = start()
  await flushPromises()
  reminders.replace([])
  await flushPromises()
  expect(send.mock.calls.map(([, args]) => (args!.intent as { products: string[] }).products)).toEqual([['1'], [], []])
  expect(reminders.enabled).toBe(false)
  expect(reminders.failed).toBe(false)
})

it('never retries a delayed failed cancellation over a newer enable', async () => {
  let reject!: (error: Error) => void
  const send = vi.spyOn(ipc, 'invoke').mockResolvedValueOnce(true)
    .mockReturnValueOnce(new Promise((_, fail) => { reject = fail })).mockResolvedValue(true)
  const reminders = start()
  await flushPromises()
  reminders.replace([])
  reminders.replace(['1'], 5n)
  reject(Error())
  await flushPromises()
  expect(send).toHaveBeenCalledTimes(3)
  expect(send.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: ['1'], preceding: [[]] })
  expect(reminders.enabled).toBe(true)
})

it('can learn a remote policy before the first opt-in and confirm again without a new full', async () => {
  const send = vi.spyOn(ipc, 'invoke').mockResolvedValue(true)
  const reminders = start(false)
  for (const policy of [1, 2]) {
    send.mockResolvedValueOnce({ enabled: false, policy, until: null })
    await reminders.check(reminders.sequence)
    await flushPromises()
    expect(reminders.changed).toBe(true)
    expect(reminders.enabled).toBe(false)
    reminders.replace(['1'], 5n)
    await flushPromises()
    expect(send.mock.calls.at(-1)?.[1]?.intent).toMatchObject({ products: ['1'], policy })
    expect(reminders.changed).toBe(false)
  }
})
