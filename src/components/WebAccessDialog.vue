<script setup lang="ts">
// Links (and QR codes) for opening the meter on another device, one per network address of this PC.
import { useClipboard } from '@vueuse/core'
import { computed, ref, shallowRef } from 'vue'
import Modal from '@/components/ui/Modal.vue'
import { api } from '@/lib/backend'
import { host as hostText, t } from '@/lib/i18n'
import type { WebAccess } from '@/types'

const open = ref(false)
const access = shallowRef<WebAccess | null>(null)
const shown = ref(0)
/** Which link is shown where admin mode is on: for viewing, or the admin's. */
const mode = ref<'view' | 'admin'>('view')
const { copy, copied } = useClipboard({ legacy: false })

async function show() {
  access.value = await api.webAccess().catch((e) => ({ running: false, error: String(e), urls: [], httpsOff: null }))
  shown.value = 0
  mode.value = 'view'
  open.value = true
}
defineExpose({ open: show })

const host = (url: string) => new URL(url).hostname
/** The address and QR code of the network shown, for the mode chosen. */
const link = computed(() => {
  const u = access.value?.urls[shown.value]
  if (!u) return null
  return mode.value === 'admin' && u.adminUrl ? { url: u.adminUrl, qr: u.adminQr ?? '' } : { url: u.url, qr: u.qr }
})
const adminOn = computed(() => !!access.value?.urls.some((u) => u.adminUrl))
</script>

<template>
  <Modal v-model:open="open" :title="t('用手機開啟')" :description="t('掃描 QR code 或複製網址，在手機上開啟。')">
    <p v-if="access?.error" text-bad>{{ hostText(access.error) }}</p>
    <p v-else-if="!access?.urls.length" text-muted>{{ t('找不到這台電腦的網路位址。') }}</p>
    <template v-else>
      <!-- Admin mode on: a link for each mode. -->
      <div v-if="adminOn" role="radiogroup" :aria-label="t('模式')" flex gap-2>
        <button
          v-for="m in (['view', 'admin'] as const)"
          :key="m"
          type="button"
          role="radio"
          :aria-checked="mode === m"
          class="btn aria-checked:(bg-raised text-text border-accent)"
          @click="mode = m"
        >
          {{ m === 'view' ? t('檢視模式') : t('管理模式') }}
        </button>
      </div>
      <!-- Little room (by the dialog's own width): the networks go under the code. -->
      <div flex flex-col items-center gap-3 :class="{ '@md:(flex-row items-start)': access.urls.length > 1 }">
        <!-- SVG made by the app itself. -->
        <div shrink-0 class="*:(block size-44 rounded-lg)" v-html="link!.qr"></div>
        <div v-if="access.urls.length > 1" role="radiogroup" :aria-label="t('網路')" flex flex-col gap-1 min-w-0 w-full class="@md:flex-1">
          <button
            v-for="(u, i) in access.urls"
            :key="u.url"
            type="button"
            role="radio"
            :aria-checked="i === shown"
            relative flex flex-col items-start gap-px px-3 py-2 rounded-lg text-left text-muted border border-transparent cursor-pointer
            class="hover:(bg-raised text-text) aria-checked:(bg-raised text-text border-line) before:(content-empty absolute left-0 inset-y-2 w-1 rounded-xs) aria-checked:before:bg-accent"
            @click="shown = i"
          >
            <span text-sm max-w-full truncate>{{ u.name }}</span>
            <span text-xs font-mono text-muted>{{ host(u.url) }}</span>
          </button>
        </div>
      </div>
      <div flex gap-2 items-center>
        <code flex-1 font-mono text-xs wrap-anywhere select-text>{{ link!.url }}</code>
        <button type="button" class="btn" @click="copy(link!.url)">{{ copied ? t('已複製') : t('複製') }}</button>
      </div>
      <small text-xs text-muted>
        {{ t('手機要和這台電腦在同一個網路（或同一個 Tailscale 網路）。網址含存取密鑰，請勿外流；要作廢舊連結，到設定重新產生密鑰。') }}
      </small>
      <small v-if="access.httpsOff" text-xs text-muted>
        {{ t('手機要保持螢幕常亮需要安全連線（https），要透過 Tailscale：{why}。', { why: hostText(access.httpsOff) }) }}
      </small>
      <small v-else text-xs text-muted>
        {{ t('從 Tailscale 網路開的連結是安全連線（https），手機可以保持螢幕常亮；區網的連結開啟後，手機有連上 Tailscale 時也會自己換過去。') }}
      </small>
    </template>
    <template #actions>
      <button type="button" class="btn-primary" @click="open = false">{{ t('關閉') }}</button>
    </template>
  </Modal>
</template>
