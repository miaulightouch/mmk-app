// MMK's service worker, for Web Push alone (src-tauri/src/push.rs sends, src/lib/push.ts subscribes): it shows a
// message with the page closed and opens the page a tap is for. It caches nothing and answers no requests, so the page
// is never served by it.

self.addEventListener('install', () => self.skipWaiting())
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()))

/** A path of this app (`/#/quests`), else the start page: a message never sends a tap elsewhere. */
function pathOf(url) {
  return typeof url === 'string' && /^\/(?!\/)/.test(url) ? url : '/'
}

self.addEventListener('push', (event) => {
  let m = {}
  try {
    m = event.data ? event.data.json() : {}
  } catch {
    m = { body: event.data ? event.data.text() : '' }
  }
  // A phone must show something for every message it takes (userVisibleOnly), so a damaged one shows as MMK.
  event.waitUntil(
    self.registration.showNotification(typeof m.title === 'string' && m.title ? m.title : 'MMK', {
      body: typeof m.body === 'string' ? m.body : '',
      tag: typeof m.tag === 'string' ? m.tag : undefined,
      icon: '/apple-touch-icon.png',
      data: { url: pathOf(m.url) },
    }),
  )
})

self.addEventListener('notificationclick', (event) => {
  event.notification.close()
  const url = new URL(pathOf(event.notification.data && event.notification.data.url), self.location.origin).href
  event.waitUntil(
    (async () => {
      const open = await self.clients.matchAll({ type: 'window', includeUncontrolled: true })
      const page = open.find((c) => new URL(c.url).origin === self.location.origin)
      if (page) {
        // The page already open (the home-screen app): bring it forward, at the page the message is for.
        try {
          await page.focus()
          if (page.url !== url) await page.navigate(url)
          return
        } catch {
          // A page this worker does not control cannot be moved: open one.
        }
      }
      await self.clients.openWindow(url)
    })(),
  )
})
