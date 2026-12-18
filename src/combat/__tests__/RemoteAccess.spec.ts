import { expect, it, vi } from 'vitest'

it('clears the remote view on a denied API request and discards an older successful poll', async () => {
  history.replaceState(null, '', '/?token=demo')
  const { invoke, admin, connected } = await import('../../remote')
  connected.value = true
  admin.value = true
  const poll = Promise.withResolvers<Response>()
  vi.stubGlobal('fetch', vi.fn()
    .mockResolvedValueOnce(new Response('', { status: 503 }))
    .mockReturnValueOnce(poll.promise)
    .mockResolvedValue(new Response('', { status: 401 })))
  try {
    await expect(invoke('combat_current')).rejects.toBe('unavailable')
    expect(connected.value).toBe(true)
    expect(admin.value).toBe(true)
    const pending = invoke('snapshot')
    await expect(invoke('history_list')).rejects.toBe('unavailable')
    expect(connected.value).toBe(false)
    expect(admin.value).toBe(false)
    poll.resolve(Response.json({ character: null, admin: true }))
    await expect(pending).rejects.toBe('unavailable')
  } finally {
    vi.unstubAllGlobals()
  }
})
