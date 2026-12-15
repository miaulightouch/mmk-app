const HEADER_BYTES = 16

/** Splits a forwarded payload: two i64 LE timestamps, then the encoded event. */
export function splitForwarded(buf: ArrayBuffer): {
  receivedUnixNs: bigint
  forwardedUnixNs: bigint
  event: Uint8Array
} {
  if (buf.byteLength < HEADER_BYTES) {
    throw new RangeError('forwarded payload is shorter than its header')
  }
  const view = new DataView(buf)
  return {
    receivedUnixNs: view.getBigInt64(0, true),
    forwardedUnixNs: view.getBigInt64(8, true),
    event: new Uint8Array(buf, HEADER_BYTES),
  }
}

/** Collects items until the next frame takes them all, in order. */
export class FrameQueue<T> {
  private items: T[] = []

  push(item: T): void {
    this.items.push(item)
  }

  drain(): T[] {
    const out = this.items
    this.items = []
    return out
  }
}

/**
 * Calls `apply` once per animation frame with everything queued since the last
 * frame; frames with nothing queued are skipped. Returns a cancel function.
 */
export function onEachFrame<T>(queue: FrameQueue<T>, apply: (items: T[]) => void): () => void {
  let id = 0
  let stopped = false
  const tick = () => {
    if (stopped) return
    // Schedule first, so an exception in `apply` cannot end the loop.
    id = requestAnimationFrame(tick)
    const items = queue.drain()
    if (items.length > 0) apply(items)
  }
  id = requestAnimationFrame(tick)
  return () => {
    stopped = true
    cancelAnimationFrame(id)
  }
}
