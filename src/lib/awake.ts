// Keep a phone's or tablet's screen on while the meter is open, through the Wake Lock API. Only offered where
// both hold: the browser has the API (it needs https, such as the link through Tailscale), and the device is
// a phone or tablet. Elsewhere (a desktop browser, a plain http link) neither the dialog nor the lock is used.
//
// Neither is taken by the page on its own: on an iPhone's home-screen app a lock taken without a tap can be
// granted and still let the screen sleep, and only playback a tap started counts. So on opening, and on each
// return from the background (both are let go when the page is hidden), a dialog asks, and its button takes
// them from within the tap.
import { useEventListener } from '@vueuse/core'
import { ref } from 'vue'
import { usePersisted } from '@/lib/persisted'
import { report } from '@/lib/report'

/** The dialog asking to keep the screen on is up (App.vue shows it). */
export const askAwake = ref(false)

/** This device asks on opening and on each return (the settings page can turn it off: 「現在保持常亮」 there still works). */
export const askOnOpen = usePersisted('mmk.askAwake', true)

/** A phone or tablet: Android, iPhone, iPad (iPadOS reports itself as a Mac with touch), or a touch-only device. */
function mobile() {
  const ua = navigator.userAgent
  if ((navigator as { userAgentData?: { mobile?: boolean } }).userAgentData?.mobile) return true
  if (/Android|iPhone|iPad|iPod|Mobile/i.test(ua)) return true
  if (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1) return true
  return matchMedia('(pointer: coarse) and (hover: none)').matches
}

/** The screen can be kept on here: the Wake Lock API is there, on a phone or tablet. */
export const canKeepAwake = () => 'wakeLock' in navigator && mobile()

let video: HTMLVideoElement | null = null
let lock: WakeLockSentinel | null = null

function playVideo() {
  if (!video) {
    video = document.createElement('video')
    // iOS lets the screen sleep during looping or silent videos, so the clip carries a silent
    // audio track and is rewound by hand instead of looping.
    Object.assign(video, { src: `${import.meta.env.BASE_URL}awake.mp4`, muted: true, playsInline: true })
    video.setAttribute('playsinline', '')
    video.addEventListener('timeupdate', () => {
      if (video && video.currentTime > 5) video.currentTime = 0.5
    })
    video.addEventListener('ended', () => void video?.play().catch(report('awake.play')))
    video.setAttribute('aria-hidden', 'true')
    video.style.cssText = 'position:fixed;width:1px;height:1px;opacity:0;pointer-events:none;left:0;top:0'
    document.body.append(video)
  }
  // Started again from within the tap, even when already playing.
  video.pause()
  video.play().catch(report('awake.play'))
}

/** Keep the screen on. Call from a tap's click handler: the video starts within it, the lock right after. */
export function wake() {
  askAwake.value = false
  if (!canKeepAwake()) return
  // A tap-started silent video until the lock is had (iOS can grant a lock and still sleep), and in case it is refused.
  playVideo()
  navigator.wakeLock.request('screen').then(
    (l) => {
      lock = l
      video?.pause()
      // Let go by the system while shown (not by hiding the page): ask again.
      l.addEventListener('release', () => {
        if (lock === l && document.visibilityState === 'visible') askAwake.value = askOnOpen.value
      })
    },
    () => {},
  )
}

export function keepAwake() {
  if (!canKeepAwake()) return
  useEventListener(document, 'visibilitychange', () => {
    if (document.visibilityState === 'hidden') {
      lock = null
      video?.pause()
      askAwake.value = false
    } else askAwake.value = askOnOpen.value
  })
  if (document.visibilityState === 'visible') askAwake.value = askOnOpen.value
}
