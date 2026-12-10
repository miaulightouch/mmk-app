// What a scanned QR code (or a pasted link) gives a viewer: the address of the host's remote view with its access key (?k=).

export interface ScannedLink {
  /** The access key of the link. */
  key: string
  /** The link itself. */
  url: URL
}

/** The link in `text` if it is an http(s) address carrying an access key; null for anything else. */
export function parseLink(text: string): ScannedLink | null {
  let url: URL
  try {
    url = new URL(text.trim())
  } catch {
    // Not an address: the answer is "not a link", nothing failed.
    return null
  }
  if (url.protocol !== 'https:' && url.protocol !== 'http:') return null
  const key = url.searchParams.get('k')
  return key ? { key, url } : null
}

const KEY = 'mmk.webKey'

/** Use the key of a scanned link. The same host: remember the key here and reload. Another address of it (the
 * tailnet name instead of the LAN one, say): open that, which remembers the key on arrival. */
export function adopt(link: ScannedLink, here: Location = location) {
  if (link.url.origin === here.origin) {
    localStorage.setItem(KEY, link.key)
    here.reload()
  } else here.href = link.url.href
}

/** The host refused the access key (none yet, or one it no longer uses): a new one is to be scanned. */
export class KeyRejected extends Error {}
