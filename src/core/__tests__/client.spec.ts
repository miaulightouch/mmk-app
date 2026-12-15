// @vitest-environment node
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  EventSchema,
  HelloSchema,
  OkSchema,
  RequestSchema,
  ResponseSchema,
  StopSchema,
} from '../../proto/gen/mmk_pb'

const tauri = vi.hoisted(() => {
  class FakeChannel<T> {
    onmessage: (m: T) => void = () => {}
  }
  return {
    FakeChannel,
    invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  }
})
vi.mock('@tauri-apps/api/core', () => ({ Channel: tauri.FakeChannel, invoke: tauri.invoke }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn<() => void>() }))

import { request, subscribe } from '../client'

beforeEach(() => tauri.invoke.mockReset())

describe('client', () => {
  it('reports the encoded event size', async () => {
    tauri.invoke.mockResolvedValue(undefined)
    const seen: { bytes: number; core: string }[] = []
    await subscribe(
      (e, meta) => {
        seen.push({
          bytes: meta.bytes,
          core: e.body.case === 'hello' ? e.body.value.coreVersion : '',
        })
      },
      () => {},
    )
    expect(tauri.invoke.mock.calls[0]![0]).toBe('core_subscribe')
    const channel = tauri.invoke.mock.calls[0]![1]!.channel as InstanceType<
      typeof tauri.FakeChannel<ArrayBuffer>
    >
    const event = toBinary(
      EventSchema,
      create(EventSchema, {
        body: { case: 'hello', value: create(HelloSchema, { coreVersion: 'v' }) },
      }),
    )
    channel.onmessage(event.slice().buffer)
    expect(seen).toEqual([{ bytes: event.length, core: 'v' }])
  })

  it('round-trips a request', async () => {
    const answer = toBinary(
      ResponseSchema,
      create(ResponseSchema, { id: 0n, body: { case: 'ok', value: create(OkSchema) } }),
    )
    tauri.invoke.mockResolvedValue(Array.from(answer))
    const out = await request({ case: 'stop', value: create(StopSchema) })
    expect(out?.case).toBe('ok')
    const [cmd, args] = tauri.invoke.mock.calls[0]!
    expect(cmd).toBe('core_request')
    const sent = fromBinary(RequestSchema, Uint8Array.from(args!.request as number[]))
    expect(sent.body.case).toBe('stop')
  })

  it('routes a payload that does not decode through the undecodable path', async () => {
    tauri.invoke.mockResolvedValue(undefined)
    const bad = vi.fn<(bytes: number) => void>()
    const good = vi.fn<() => void>()
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    await subscribe(good, bad)
    const channel = tauri.invoke.mock.calls[0]![1]!.channel as InstanceType<
      typeof tauri.FakeChannel<ArrayBuffer>
    >
    expect(() => channel.onmessage(new ArrayBuffer(5))).not.toThrow()
    expect(good).not.toHaveBeenCalled()
    expect(bad).toHaveBeenCalledWith(5)
    expect(log).toHaveBeenCalled()
    log.mockRestore()
  })

  it('acks and drops an event that does not decode', async () => {
    tauri.invoke.mockResolvedValue(undefined)
    const bad = vi.fn<(bytes: number) => void>()
    const good = vi.fn<() => void>()
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    await subscribe(good, bad)
    const channel = tauri.invoke.mock.calls[0]![1]!.channel as InstanceType<
      typeof tauri.FakeChannel<ArrayBuffer>
    >
    channel.onmessage(new Uint8Array([0xff, 0xff, 0xff]).buffer)
    expect(good).not.toHaveBeenCalled()
    expect(bad).toHaveBeenCalledWith(3)
    log.mockRestore()
  })
})
