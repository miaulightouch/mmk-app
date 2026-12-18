import { expect, it, vi } from 'vitest'

it('clears the remote view on a denied API request and discards an older successful poll', async () => {
  history.replaceState(null, '', '/?token=demo')
  const { invoke, admin, connected } = await import('../../remote')
  connected.value = true
  admin.value = true
  const poll = Promise.withResolvers<Response>()
  vi.stubGlobal('fetch', vi.fn().mockReturnValueOnce(poll.promise)
    .mockResolvedValue(new Response('', { status: 401 })))
  try {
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
