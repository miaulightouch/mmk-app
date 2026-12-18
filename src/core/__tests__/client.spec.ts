// @vitest-environment node
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ConfigureSchema,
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

function payload(event: Uint8Array) {
  const payload = new Uint8Array(17 + event.byteLength)
  const tags = new DataView(payload.buffer)
  tags.setBigUint64(0, 2n ** 60n + 1n, true)
  tags.setBigUint64(8, 21n, true)
  tags.setUint8(16, 1)
  payload.set(event, 17)
  return payload.buffer
}

describe('client', () => {
  it('credits only protobuf bytes and associates the restock witness with its own fact', async () => {
    const seen = vi.fn()
    await subscribe(seen, vi.fn())
    const channel = tauri.invoke.mock.calls[0]![1]!.channel as InstanceType<typeof tauri.FakeChannel<ArrayBuffer>>
    const event = toBinary(EventSchema, create(EventSchema, {
      body: { case: 'facts', value: { facts: [{}, { body: { case: 'inventory', value: { details: {} } } }] } },
    }))
    const raw = payload(new Uint8Array(12 + event.length))
    const tags = new DataView(raw)
    tags.setUint8(16, 2)
    tags.setBigUint64(17, 9n, true)
    tags.setUint32(25, 1, true)
    new Uint8Array(raw).set(event, 29)
    channel.onmessage(raw)
    expect(seen.mock.calls[0]?.[1]).toMatchObject({
      bytes: event.length, restock: { visit: 9n, index: 1 }, legacyCaptureEnded: false,
    })
  })

  it('reports the encoded event size', async () => {
    tauri.invoke.mockResolvedValue(undefined)
    const seen: { bytes: number; processGeneration: bigint; sourceWatermark: bigint; legacyCaptureEnded: boolean; core: string }[] = []
    await subscribe(
      (e, meta) => {
        seen.push({
          ...meta,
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
    channel.onmessage(payload(event))
    expect(seen).toEqual([{
      bytes: event.length,
      processGeneration: 2n ** 60n + 1n,
      sourceWatermark: 21n,
      legacyCaptureEnded: true,
      core: 'v',
    }])
  })

  it('keeps the startup guard outside the encoded Configure', async () => {
    tauri.invoke.mockResolvedValue(toBinary(ResponseSchema, create(ResponseSchema, {
      body: { case: 'ok', value: {} },
    })))
    await request({ case: 'configure', value: create(ConfigureSchema, {
      source: { case: 'live', value: { device: '' } },
    }) }, true)
    const [cmd, args] = tauri.invoke.mock.calls[0]!
    expect(cmd).toBe('core_request')
    expect(args!.initialLive).toBe(true)
    const sent = fromBinary(RequestSchema, Uint8Array.from(args!.request as number[]))
    expect(sent.body.case).toBe('configure')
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
    expect(bad).toHaveBeenCalledWith(0)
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
    channel.onmessage(payload(new Uint8Array([0xff, 0xff, 0xff])))
    expect(good).not.toHaveBeenCalled()
    expect(bad).toHaveBeenCalledWith(3)
    log.mockRestore()
  })
})
