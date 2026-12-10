<script setup lang="ts">
// The top bar's bell: how many notices came since the list was last opened, and the list itself (those sent, newest
// first, then those to come), in this device's language as the host put them. Opening it marks them seen.
import { PopoverContent, PopoverPortal, PopoverRoot, PopoverTrigger } from 'reka-ui'
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import Icon from '@/components/Icon.vue'
import { t } from '@/lib/i18n'
import { ago, channelNames, upcomingAt } from '@/lib/notify'
import { useNotifyStore } from '@/stores/notify'

const notify = useNotifyStore()
const router = useRouter()
const open = ref(false)
/** Read when the list opens, so its times stay put while it is open. */
const now = ref(Date.now() / 1000)
/** Seen when the list opened: those after it are marked new while it is open. */
const seenWhenOpened = ref(0)
watch(open, (o) => {
  if (o) {
    now.value = Date.now() / 1000
    seenWhenOpened.value = notify.seen
    void notify.load()
    notify.markRead()
  }
})
// Sent while the list is open: seen too.
watch(
  () => notify.items[0]?.id,
  () => open.value && notify.markRead(),
)
const badge = computed(() => (notify.unread > 99 ? '99+' : String(notify.unread)))
const label = computed(() => (notify.unread ? t('notify.unreadTitle', { n: notify.unread }) : t('common.notifications')))

function settings() {
  open.value = false
  // A viewer's own settings (its pop-ups); the app's window, the host's (which notices are made).
  void router.push({ name: 'settings', query: { tab: 'notify' } })
}
</script>

<template>
  <PopoverRoot v-model:open="open">
    <PopoverTrigger as-child>
      <button type="button" data-notify-bell class="btn-ghost" relative size-8 shrink-0 hover:bg-raised :title="label" :aria-label="label">
        <Icon name="bell" :size="18" />
        <span
          v-if="notify.unread"
          absolute top-0 right-0 min-w-4 h-4 px-1 rounded-full bg-accent text-on-accent font-bold leading-4 text-center ring-2 ring-panel
          class="text-[0.625rem]"
          aria-hidden="true"
        >{{ badge }}</span>
      </button>
    </PopoverTrigger>
    <PopoverPortal>
      <PopoverContent
        side="bottom"
        align="end"
        :side-offset="6"
        :collision-padding="8"
        class="pop"
        z-50 flex flex-col w-96 text-sm shadow-xl
        style="max-width: var(--reka-popover-content-available-width); max-height: min(32rem, var(--reka-popover-content-available-height))"
        data-notify-list
      >
        <div flex items-center gap-2 px-3 py-2 border-b border-line>
          <b font-semibold>{{ t('common.notifications') }}</b>
          <span flex-1></span>
          <button type="button" class="btn-ghost" px-1 text-xs @click="settings">{{ t('notify.settings') }}</button>
        </div>
        <div min-h-0 overflow-auto>
          <p v-if="!notify.items.length && !notify.upcoming.length" class="empty" py-6 text-center>{{ t('notify.empty') }}</p>
          <ul v-if="notify.items.length" divide-y divide-line>
            <li v-for="n in notify.items" :key="n.id" flex gap-2 px-3 py-2 :class="{ 'bg-raised/40': n.id > seenWhenOpened }">
              <span mt-1.5 size-1.5 shrink-0 rounded-full :class="n.id > seenWhenOpened ? 'bg-accent' : 'bg-transparent'" aria-hidden="true"></span>
              <div min-w-0 flex-1 grid gap-0.5>
                <div flex items-baseline gap-2>
                  <b min-w-0 flex-1 font-medium text-text wrap-anywhere>{{ n.title }}</b>
                  <time shrink-0 text-xs text-muted>{{ ago(n.at, now) }}</time>
                </div>
                <span text-xs text-muted wrap-anywhere>{{ n.body }}<template v-if="n.quiet">{{ t('notify.quietSuffix') }}</template></span>
                <span v-if="n.failed.length" text-xs text-bad wrap-anywhere data-undelivered>
                  {{ t('notify.notDeliveredTo', { channels: channelNames(n.failed) }) }}
                </span>
              </div>
            </li>
          </ul>
          <template v-if="notify.upcoming.length">
            <h4 px-3 pt-3 pb-1 text-xs font-semibold text-muted tracking-wide>{{ t('notify.upcomingNotifications') }}</h4>
            <ul pb-1>
              <li v-for="(n, i) in notify.upcoming" :key="i" flex items-baseline gap-2 px-3 py-1 text-xs>
                <time w-20 shrink-0 font-mono text-muted>{{ upcomingAt(n.at, now) }}</time>
                <span min-w-0 flex-1 truncate :title="`${n.title}${t('common.sep')}${n.body}`">{{ n.title }}<span text-muted>{{ t('common.sep') }}{{ n.character || t('common.accountWide') }}</span></span>
              </li>
            </ul>
          </template>
        </div>
      </PopoverContent>
    </PopoverPortal>
  </PopoverRoot>
</template>
