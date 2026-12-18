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

export interface Connection { page: number, subscription: number }

export interface EventMeta {
  connection?: Connection
  restock?: { visit: bigint, index: number }
  /** Encoded event size; what `ack` gives back once the event is applied. */
  bytes: number
  processGeneration: bigint
  sourceWatermark: bigint
  /** The sidecar bridge confirmed that a generation-zero end belongs to a legacy capture. */
  legacyCaptureEnded: boolean
}

export interface LatencyView {
  p50_us: number
  p99_us: number
  max_us: number
  samples: number
}

/** Mirrors the supervisor's `StatusView`; field names are the wire names. */
export interface StatusView {
  failed_source_generation?: string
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

/** Why the supervisor restarted the core. */
export type FailReason =
  | 'exited'
  | 'pong_timeout'
  | 'hello_timeout'
  | 'resend_timeout'
  | 'frame_too_long'
  | 'truncated'
  | 'bad_frame'
  | 'io'
  | 'spawn_failed'

export type SupervisorState =
  | { kind: 'NotFound' }
  | { kind: 'Starting'; attempt: number }
  | {
      kind: 'Running'
      process_generation: string
      /** From the core's hello. */
      contract_major: number
      core_version: string
      dev_build: boolean
      /** Pongs answered this session; a new one means a new sample. */
      pongs: number
      /** Age of the last pong when the app read or sent this state, measured there on a monotonic clock. */
      pong_age_ms: number | null
      rtt_ms: number | null
      status: StatusView | null
      app_dropped: number
      /** An earlier run was cut short and could not be resumed; lasts until the next Configure. */
      interrupted: boolean
      /**
       * The restarted core refused the resent configure, which was dropped: the error code's name
       * without its prefix (such as `INVALID`), the code's number if it is not a known one, or
       * `unexpected_answer` for an answer that is neither Ok nor an error. A resend that got no
       * answer leaves this null and keeps the configure. Lasts until the next Configure.
       */
      resend_error: string | null
      /** A live Configure failed, possibly before this page loaded. */
      live_error: string | null
    }
  | {
      kind: 'Restarting'
      process_generation: string
      attempt: number
      /** Time left until the restart when the app read or sent this state. */
      next_in_ms: number
      reason: FailReason
      last_exit: number | null
      last_stderr: string[]
      interrupted: boolean
    }
  | { kind: 'Incompatible'; process_generation: string; core_major: number }
  | { kind: 'Stopped'; process_generation: string }

const STATE_EVENT = 'core://state'
const EVENT_TAG_BYTES = 17
let subscription = 0

// The native page-load callback may run before or after App mounts. A delayed
// subscribe carries the page it started on, never a new page's identity.
async function currentPage() {
  const host = globalThis as typeof globalThis & { __MMK_PAGE__?: number }
  if (host.__MMK_PAGE__) return host.__MMK_PAGE__
  if (!('__TAURI_INTERNALS__' in host)) return 0
  return new Promise<number>((resolve, reject) => {
    const timeout = window.setTimeout(() => {
      window.removeEventListener('mmk-page', ready)
      reject(new Error('page not ready'))
    }, 10000)
    function ready() {
      if (!host.__MMK_PAGE__) return
      window.clearTimeout(timeout)
      window.removeEventListener('mmk-page', ready)
      resolve(host.__MMK_PAGE__)
    }
    window.addEventListener('mmk-page', ready)
  })
}

function bytesOf(raw: ArrayBuffer | ArrayLike<number>): Uint8Array {
  return raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw)
}

/**
 * Subscribes to forwarded core events. A later call replaces the earlier
 * subscription on the Rust side.
 */
export async function subscribe(
  onEvent: (e: Event, meta: EventMeta) => void,
  onUndecodable: (bytes: number, connection?: Connection) => void,
): Promise<void> {
  const connection = { subscription: ++subscription, page: await currentPage() }
  const channel = new Channel<ArrayBuffer | number[]>()
  channel.onmessage = (raw) => {
    const payload = bytesOf(raw)
    const tagged = payload[16] === 2
    const event = payload.subarray(EVENT_TAG_BYTES + (tagged ? 12 : 0))
    let decoded: Event
    let meta: EventMeta
    try {
      const tags = new DataView(payload.buffer, payload.byteOffset, payload.byteLength)
      meta = {
        bytes: event.byteLength,
        ...(connection.page && { connection }),
        ...(tagged && { restock: { visit: tags.getBigUint64(17, true), index: tags.getUint32(25, true) } }),
        processGeneration: tags.getBigUint64(0, true),
        sourceWatermark: tags.getBigUint64(8, true),
        legacyCaptureEnded: tags.getUint8(16) === 1,
      }
      decoded = fromBinary(EventSchema, event)
    } catch (e) {
      // Still owed back to the credit gate, or it would never open again.
      console.error('undecodable core event', e)
      if (connection.page) onUndecodable(event.byteLength, connection)
      else onUndecodable(event.byteLength)
      return
    }
    onEvent(decoded, meta)
  }
  await invoke('core_subscribe', { channel, ...connection })
}

export type LaunchMode = 'live' | 'resume' | 'retry' | 'stress' | 'recording'

export function launchMode(): Promise<LaunchMode> {
  return invoke('core_launch_mode')
}

/** Sends one request and returns the response body. */
import {invoke as remoteInvoke,remote} from '../remote'
export async function request(body: Request['body'], initialLive = false): Promise<Response['body']> {
  const bytes = toBinary(RequestSchema, create(RequestSchema, { id: 0n, body }))
  const raw = remote ? await remoteInvoke<number[]>('content_query',{request:Array.from(bytes)}) : await invoke<number[] | ArrayBuffer>('core_request', { request: Array.from(bytes), initialLive })
  return fromBinary(ResponseSchema, bytesOf(raw)).body
}

export function state(): Promise<SupervisorState> {
  return invoke<SupervisorState>('core_state')
}

/** Calls `cb` on every state change; resolves to the unlisten function. */
export function onState(cb: (s: SupervisorState) => void): Promise<() => void> {
  return listen<SupervisorState>(STATE_EVENT, (e) => cb(e.payload))
}

/** Gives back `bytes` of forwarded payload the page has applied. */
export function ack(bytes: number, connection?: Connection): Promise<void> {
  return invoke('core_ack', { bytes, ...connection })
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
