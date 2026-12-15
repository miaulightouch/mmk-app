import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { Channel, invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  type Event,
  EventSchema,
  type Request,
  RequestSchema,
  type Response,
  ResponseSchema,
} from '../proto/gen/mmk_pb'
import { splitForwarded } from './frames'

export interface EventMeta {
  /** When the app read the event, on the system clock. */
  receivedUnixNs: bigint
  /** When the app forwarded it, on the app's monotonic clock. */
  forwardedMonoNs: bigint
  /** The system clock stepped around the event: its pipe latency is not valid. */
  clockSuspect: boolean
  /** Encoded event size; what `ack` gives back once the event is applied. */
  bytes: number
}

export interface LatencyView {
  p50_us: number
  p99_us: number
  max_us: number
  samples: number
}

/** Mirrors the supervisor's `StatusView`; field names are the wire names. */
export interface StatusView {
  state: number
  error: string
  packets: number
  latency_ms: number
  pcap_dropped: number
  connections: number
  frames: number
  gaps: number
  resyncs: number
  messages: number
  unreadable: number
  unknown_opcodes: number
  facts: number
  facts_dropped: number
  pending_dropped: number
  bytes_out: number
  decode_latency: LatencyView | null
  output_latency: LatencyView | null
}

export type SupervisorState =
  | { kind: 'NotFound' }
  | { kind: 'Starting'; attempt: number }
  | {
      kind: 'Running'
      core_version: string
      dev_build: boolean
      last_pong_ms: number | null
      /** Age of the last pong when this state was published; from the app's monotonic clock. */
      pong_age_ms: number | null
      rtt_ms: number | null
      status: StatusView | null
      app_dropped: number
      clock_steps: number
    }
  | {
      kind: 'Restarting'
      attempt: number
      next_in_ms: number
      last_exit: number | null
      last_stderr: string[]
      interrupted: boolean
    }
  | { kind: 'Incompatible'; core_major: number }
  | { kind: 'Stopped' }

const STATE_EVENT = 'core://state'

function bytesOf(raw: ArrayBuffer | ArrayLike<number>): Uint8Array {
  return raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw)
}

/**
 * Subscribes to forwarded core events. A later call replaces the earlier
 * subscription on the Rust side.
 */
export async function subscribe(
  onEvent: (e: Event, meta: EventMeta) => void,
  onUndecodable: (bytes: number) => void = () => {},
): Promise<void> {
  const channel = new Channel<ArrayBuffer | number[]>()
  channel.onmessage = (raw) => {
    const buf = raw instanceof ArrayBuffer ? raw : bytesOf(raw).buffer
    let split: ReturnType<typeof splitForwarded>
    let decoded: Event
    try {
      split = splitForwarded(buf as ArrayBuffer)
      decoded = fromBinary(EventSchema, split.event)
    } catch (e) {
      // Still owed back to the credit gate, or it would never open again.
      console.error('undecodable core event', e)
      onUndecodable(Math.max(0, buf.byteLength - 24))
      return
    }
    onEvent(decoded, {
      receivedUnixNs: split.receivedUnixNs,
      forwardedMonoNs: split.forwardedMonoNs,
      clockSuspect: split.clockSuspect,
      bytes: split.event.byteLength,
    })
  }
  await invoke('core_subscribe', { channel })
}

/** Sends one request and returns the response body. */
export async function request(body: Request['body']): Promise<Response['body']> {
  const bytes = toBinary(RequestSchema, create(RequestSchema, { id: 0n, body }))
  const raw = await invoke<number[] | ArrayBuffer>('core_request', { request: Array.from(bytes) })
  return fromBinary(ResponseSchema, bytesOf(raw)).body
}

export function state(): Promise<SupervisorState> {
  return invoke<SupervisorState>('core_state')
}

/** Calls `cb` on every state change; resolves to the unlisten function. */
export function onState(cb: (s: SupervisorState) => void): Promise<() => void> {
  return listen<SupervisorState>(STATE_EVENT, (e) => cb(e.payload))
}

/** Tells the core side that no page listens any more. */
export function unsubscribe(): Promise<void> {
  return invoke('core_unsubscribe')
}

/** Gives back `bytes` of forwarded payload the page has applied. */
export function ack(bytes: number): Promise<void> {
  return invoke('core_ack', { bytes })
}

/** The app's monotonic clock in ns, as a decimal string. */
export function appClock(): Promise<string> {
  return invoke<string>('app_clock')
}

export function dataDir(): Promise<string> {
  return invoke<string>('core_data_dir')
}

/** The levels of an automatic stress run, if the app was started for one. */
export function stressConfig(): Promise<{
  levels: { factsPerSec: number; factBytes: number; seconds: number }[]
} | null> {
  return invoke('stress_config')
}

/** Hands the result of an automatic stress run over; the app then exits. */
export function stressFinish(result: string): Promise<void> {
  return invoke('stress_finish', { result })
}
