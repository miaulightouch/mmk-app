import { createApp, h, shallowRef } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import Overlay from './DamageOverlay.vue'
import type { Snapshot } from './snapshot'

const latest = shallowRef<Snapshot | null>(null)
createApp({ render: () => latest.value && h(Overlay, latest.value) }).mount('#app')

// One outstanding pull. A slow renderer never backlogs events or subscribes to core.
async function refresh() {
  const snapshot = await invoke<Snapshot | null>('overlay_snapshot').catch(() => null)
  latest.value = snapshot
  setTimeout(refresh, 200)
}
document.addEventListener('visibilitychange', () => { latest.value = null })
void refresh()
