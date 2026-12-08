<script setup lang="ts">
// The guild channel's lines the app heard while it ran, kept between runs: the newest at the bottom, older ones on
// asking, narrowed by a word (sender or text) or by a day. A viewer sees the same.
import { computed, nextTick, onMounted, ref, useTemplateRef, watch } from 'vue'
import Icon from '@/components/Icon.vue'
import { api } from '@/lib/backend'
import { dayRange, guildLabel, join, nameHue, pick, rows } from '@/lib/chat'
import { lang, t } from '@/lib/i18n'
import { usePersisted } from '@/lib/persisted'
import { chatKey, useChatStore } from '@/stores/chat'
import type { ChatGuilds, ChatLine } from '@/types'

const PAGE = 200
const chat = useChatStore()

/** The game services and guilds whose lines are kept. */
const guilds = ref<ChatGuilds>({ regions: [] })
/** What is chosen is remembered by this device; when it is no longer kept, the guild heard last is shown. */
const want = usePersisted<{ region: string; guild: string } | null>('mmk.chat.guild', null)
const region = ref('')
const guild = ref('')
const regionName = (x: string) => (x === 'tw' ? t('台版') : x === 'jp' ? t('日版') : x)
const guildsOf = computed(() => guilds.value.regions.find((r) => r.region === region.value)?.guilds ?? [])
const label = (g: { id: string; name: string }) => guildLabel(g, t('未知公會'))
const key = computed(() => chatKey(region.value, guild.value))

const lines = ref<ChatLine[]>([])
const more = ref(false)
const total = ref(0)
const loaded = ref(false)
const failed = ref(false)

const search = ref('')
const day = ref('')
const filtered = computed(() => search.value.trim() !== '' || day.value !== '')

const log = useTemplateRef('log')
const stick = ref(true)
/** Within a line's height of the bottom: new lines keep it there. */
const atBottom = () => !log.value || log.value.scrollHeight - log.value.scrollTop - log.value.clientHeight < 40
/** After the layout (the footer and the lines are in), not before. */
const toBottom = async () => {
  await nextTick()
  // Lines and fonts settle over a few frames, each making the log taller.
  for (let i = 0; i < 4; i++) {
    await new Promise((r) => requestAnimationFrame(r))
    if (log.value) log.value.scrollTop = log.value.scrollHeight
  }
}

const query = (before?: string) => {
  const r = dayRange(day.value)
  return { region: region.value || null, guild: guild.value || null, limit: PAGE, before: before ?? null, search: search.value.trim() || null, fromMs: r?.[0] ?? null, toMs: r?.[1] ?? null }
}

/** Which guilds are kept, and which of them is shown. */
async function listGuilds() {
  guilds.value = await api.guildChatGuilds()
  const at = pick(guilds.value, region.value ? { region: region.value, guild: guild.value } : want.value)
  region.value = at?.region ?? ''
  guild.value = at?.guild ?? ''
}

/** The newest lines that match, from the top of the log. */
async function reload() {
  try {
    if (!region.value) await listGuilds()
    const p = await api.guildChat(query())
    lines.value = p.lines
    more.value = p.more
    total.value = p.total
    failed.value = false
    stick.value = true
    loaded.value = true
    await toBottom()
  } catch {
    failed.value = true
    loaded.value = true
  }
}

/** The page of lines before the first shown, the view staying where it is. */
async function older() {
  const first = lines.value[0]
  if (!first || !log.value) return
  const el = log.value
  const from = el.scrollHeight - el.scrollTop
  try {
    const p = await api.guildChat(query(first.id))
    lines.value = [...p.lines, ...lines.value]
    more.value = p.more
    await nextTick()
    el.scrollTop = el.scrollHeight - from
  } catch {
    failed.value = true
  }
}

onMounted(reload)
let timer = 0
/** Another service: its guild heard last. */
function chooseRegion(r: string) {
  const g = guilds.value.regions.find((x) => x.region === r)?.guilds[0]
  region.value = r
  guild.value = g?.id ?? ''
  chosen()
}
function chosen() {
  want.value = { region: region.value, guild: guild.value }
  void reload()
}
watch([search, day], () => {
  clearTimeout(timer)
  timer = window.setTimeout(reload, 200)
})

// Lines heard while the page is open join the end of what is shown, when nothing narrows it.
watch(
  () => chat.tick,
  async () => {
    if (!loaded.value) return
    // A guild (or a name) the list does not have yet.
    const l = chat.last
    if (l && !guilds.value.regions.some((r) => r.region === l.region && r.guilds.some((g) => g.id === l.guild && (g.name || !l.name)))) {
      const was = key.value
      try {
        guilds.value = await api.guildChatGuilds()
      } catch {
        /* the next batch asks again */
      }
      if (!region.value) {
        await listGuilds()
        return void (await reload())
      }
      if (was !== key.value) return
    }
    if (filtered.value) return
    const before = lines.value.length
    stick.value = atBottom()
    lines.value = join(lines.value, chat.heard[key.value] ?? [])
    total.value += lines.value.length - before
    if (stick.value) void toBottom()
  },
)

const shown = computed(() => rows(lines.value))
const dayText = (ms: number) =>
  new Intl.DateTimeFormat(lang.value, { year: 'numeric', month: 'long', day: 'numeric', weekday: 'short' }).format(ms)
const timeText = (ms: number) =>
  new Intl.DateTimeFormat(lang.value, { hour: '2-digit', minute: '2-digit', hour12: false }).format(ms)
const hue = (name: string) => `hsl(${nameHue(name)} 65% 62%)`
const clear = () => ((search.value = ''), (day.value = ''))
</script>

<template>
  <main class="page" min-h-0 flex flex-col>
    <div flex flex-wrap items-center gap-2 p-2 border-b border-line data-tools>
      <select
        v-if="guilds.regions.length"
        :value="region"
        class="field"
        :aria-label="t('遊戲版本')"
        data-region
        @change="chooseRegion(($event.target as HTMLSelectElement).value)"
      >
        <option v-for="r in guilds.regions" :key="r.region" :value="r.region">{{ regionName(r.region) }}</option>
      </select>
      <select v-if="guildsOf.length" v-model="guild" class="field" :aria-label="t('公會')" data-guild @change="chosen">
        <option v-for="g in guildsOf" :key="g.id" :value="g.id">{{ label(g) }}</option>
      </select>
      <label class="field" flex items-center gap-1.5 flex-1 min-w-40>
        <Icon name="search" :size="14" />
        <input
          v-model="search"
          type="search"
          :placeholder="t('搜尋發言或玩家')"
          :aria-label="t('搜尋發言或玩家')"
          bg-transparent outline-none flex-1 min-w-0 text-text
          data-search
        />
      </label>
      <input v-model="day" type="date" class="field" :aria-label="t('日期')" data-day />
      <button v-if="filtered" type="button" class="btn" data-clear @click="clear">{{ t('清除') }}</button>
    </div>

    <p v-if="failed" class="hint" p-3 data-failed>{{ t('讀不到聊天紀錄。') }}</p>
    <p v-else-if="loaded && !shown.length" class="hint" grid place-items-center text-center flex-1 p-4 data-empty>
      {{ filtered ? t('沒有符合的發言。') : t('還沒有聊天紀錄：MMK 開著時收到的公會頻道發言會記在這裡。') }}
    </p>

    <div v-show="shown.length" ref="log" flex-1 min-h-0 overflow-auto px-2.5 py-1.5 data-log>
      <button v-if="more" type="button" class="btn" mx-auto my-2 block data-older @click="older">
        {{ t('載入更早的發言') }}
      </button>
      <template v-for="r in shown" :key="r.kind === 'day' ? 'd' + r.key : r.line.id">
        <div v-if="r.kind === 'day'" class="hint" text-center text-xs mt-3 mb-1.5 data-day-divider>{{ dayText(r.ms) }}</div>
        <div v-else data-line :data-head="r.head">
          <div v-if="r.head" text-xs font-semibold mt-2 mb-0.5 :style="{ color: hue(r.line.sender) }" data-sender>
            {{ r.line.sender }}
          </div>
          <div flex items-end gap-2 my-0.5>
            <span
              class="bubble"
              bg-panel border border-line px-2.5 py-1 text-sm break-words
              style="border-radius: 4px 12px 12px 12px; max-width: 78%; white-space: pre-wrap"
              >{{ r.line.text }}</span
            >
            <time class="hint" text-xs tabular-nums shrink-0>{{ timeText(r.line.timeMs) }}</time>
          </div>
        </div>
      </template>
    </div>

    <footer v-if="loaded" class="hint" px-3 py-1.5 border-t border-line text-xs data-total>
      {{ t('已保存 {n} 則', { n: total.toLocaleString() }) }}
    </footer>
  </main>
</template>
