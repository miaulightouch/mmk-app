// What a page can do about Web Push, decided from what it finds (src/lib/push.ts looks, and does it).

/**
 * What this page can do about Web Push:
 * - `unsupported`: this browser, or an http connection, has no push (a secure page is needed: Tailscale's https);
 * - `install`: an iPhone's Safari page; a home-screen app can (iOS 16.4 and later);
 * - `denied`: the notification permission was refused;
 * - `off`: possible, not subscribed; `on`: subscribed (here and at the host).
 */
export type PushState = 'unsupported' | 'install' | 'denied' | 'off' | 'on'

export interface PushFacts {
  /** The browser has a service worker, push and notifications, on a secure page. */
  capable: boolean
  ios: boolean
  /** Opened from the home screen. */
  standalone: boolean
  permission: NotificationPermission
  /** The browser holds a subscription, and the host holds this device's. */
  here: boolean
  there: boolean
}

export function pushStateOf(f: PushFacts): PushState {
  if (!f.capable) return f.ios && !f.standalone ? 'install' : 'unsupported'
  if (f.permission === 'denied') return 'denied'
  return f.here && f.there ? 'on' : 'off'
}

/** A key as the browser takes it (`applicationServerKey`) from the host's base64url text. */
export function keyBytes(text: string): Uint8Array<ArrayBuffer> {
  const b = atob(
    text
      .replace(/-/g, '+')
      .replace(/_/g, '/')
      .padEnd(Math.ceil(text.length / 4) * 4, '='),
  )
  return Uint8Array.from(b, (c) => c.charCodeAt(0))
}
