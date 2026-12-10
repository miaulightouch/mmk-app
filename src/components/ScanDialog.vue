<script setup lang="ts">
// Scan the QR code of the host's link (用行動裝置開啟) with the camera, to take its access key: an app added to a phone's
// home screen keeps its own storage, apart from the browser's, so the key from the first link is not there. A link
// can also be pasted, where there is no camera to use.
import jsQR from 'jsqr'
import { onBeforeUnmount, ref, watch } from 'vue'
import Modal from '@/components/ui/Modal.vue'
import { parseLink, type ScannedLink } from '@/lib/scanLink'
import { t } from '@/lib/i18n'
import { report } from '@/lib/report'

const open = defineModel<boolean>('open', { required: true })
const emit = defineEmits<{ scanned: [link: ScannedLink] }>()

const video = ref<HTMLVideoElement | null>(null)
const error = ref('')
const pasted = ref('')
let stream: MediaStream | null = null
let timer = 0
let seq = 0

function stop() {
  seq++
  clearTimeout(timer)
  stream?.getTracks().forEach((tr) => tr.stop())
  stream = null
}

function take(text: string) {
  const link = parseLink(text)
  if (!link) return false
  stop()
  open.value = false
  emit('scanned', link)
  return true
}

async function start() {
  const mine = ++seq
  error.value = ''
  if (!navigator.mediaDevices?.getUserMedia) {
    error.value = t('scan.needsHttps')
    return
  }
  try {
    const s = await navigator.mediaDevices.getUserMedia({
      video: { facingMode: { ideal: 'environment' } },
      audio: false,
    })
    if (mine !== seq) return s.getTracks().forEach((tr) => tr.stop())
    stream = s
  } catch (e) {
    report('getUserMedia')(e)
    if (mine === seq) error.value = t('scan.cameraDenied')
    return
  }
  // The dialog's content mounts a tick after it opens.
  await new Promise((r) => setTimeout(r))
  const v = video.value
  if (!v || mine !== seq) return stop()
  v.srcObject = stream
  await v.play().catch(report('scan.video'))
  const canvas = document.createElement('canvas')
  const ctx = canvas.getContext('2d', { willReadFrequently: true })
  const tick = () => {
    if (mine !== seq) return
    if (ctx && v.videoWidth) {
      // Scaled down: a decode of the full frame is slow on a phone.
      const scale = Math.min(1, 640 / v.videoWidth)
      canvas.width = Math.round(v.videoWidth * scale)
      canvas.height = Math.round(v.videoHeight * scale)
      ctx.drawImage(v, 0, 0, canvas.width, canvas.height)
      const img = ctx.getImageData(0, 0, canvas.width, canvas.height)
      const code = jsQR(img.data, img.width, img.height, { inversionAttempts: 'dontInvert' })
      if (code && take(code.data)) return
      if (code) error.value = t('scan.notMmkLink')
    }
    timer = window.setTimeout(tick, 150)
  }
  tick()
}

watch(open, (o) => {
  if (o) {
    pasted.value = ''
    void start()
  } else stop()
})
onBeforeUnmount(stop)

function usePasted() {
  if (!take(pasted.value)) error.value = t('scan.notMmkLink')
}
</script>

<template>
  <Modal v-model:open="open" :title="t('common.scanQrCodeAgain')">
    <p text-xs text-muted>
      {{ t('scan.instruction') }}
    </p>
    <video ref="video" playsinline muted class="aspect-square w-full rounded-lg bg-black object-cover"></video>
    <p v-if="error" role="alert" text-sm class="text-red-500">{{ error }}</p>
    <form flex gap-2 novalidate @submit.prevent="usePasted">
      <input
        v-model="pasted"
        type="url"
        :aria-label="t('scan.pasteLink')"
        :placeholder="t('scan.pasteLink')"
        class="field"
        min-w-0
        flex-1
      />
      <button type="submit" class="btn" :disabled="!pasted">{{ t('common.use') }}</button>
    </form>
    <template #actions>
      <button type="button" class="btn" @click="open = false">{{ t('common.cancel') }}</button>
    </template>
  </Modal>
</template>
