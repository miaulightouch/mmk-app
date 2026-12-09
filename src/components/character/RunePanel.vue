<script setup lang="ts">
// The runes and gems on the gear worn, what they give in all, those held, and what putting a held one in a socket
// would do to the damage of our latest fights (worked out hit by hit: lib/runePlan.ts).
import { computed, onMounted, ref } from 'vue'
import { iconUrl } from '@/lib/backend'
import { SLOT_NAMES } from '@/lib/character'
import { N, t } from '@/lib/i18n'
import { type Confidence, gearEffects, suggest, sumEffects } from '@/lib/runePlan'
import { RECENT_FIGHTS, recentOwnHits } from '@/lib/recentHits'
import { useNamesStore } from '@/stores/names'
import type { Gear, GearEffect, GearEffectKind, HitView, Socketable, SocketableStockState } from '@/types'

const props = defineProps<{
  gear: Gear[]
  held: (Pick<SocketableStockState, 'key' | 'count'> & Partial<SocketableStockState>)[]
}>()
const names = useNamesStore()

const sockets = computed(() => names.names.socketables ?? {})
const info = (key: number): Socketable | undefined => sockets.value[key]
const label = (key: number) => info(key)?.name || t('寶石／符文 {key}', { key })
const broken = ref(new Set<string>())
const iconOf = (key: number) => {
  const x = info(key)
  const url = names.iconsReady && x?.icon ? iconUrl(x.rune ? 'rune' : 'item', x.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const failed = (url: string | undefined) => {
  if (url) broken.value = new Set(broken.value).add(url)
}

/** Worn gear that has something in a socket, a carved rune or an enchantment. */
const worn = computed(() =>
  props.gear.filter((g) => g.socketKeys.some(Boolean) || g.runeKey || g.enchantEffects.length),
)
/** Effects as the game words them, one line. */
const effectText = (effects: readonly GearEffect[] | undefined) =>
  (effects ?? [])
    .map((e) => e.text)
    .filter(Boolean)
    .join('、')
const gearName = (g: Gear) => names.names.equipment[g.key] || t('裝備 {key}', { key: g.key })

const KIND_NAME: Record<GearEffectKind, string> = {
  text: '',
  attack: N('攻擊力'),
  attackFlat: N('攻擊力（固定值）'),
  damage: N('傷害'),
  final: N('最終傷害'),
  critRate: N('暴擊率'),
  critDamage: N('暴擊傷害'),
  powerfulDamage: N('強擊傷害'),
  rapidDamage: N('連擊傷害'),
}
const pct = (v: number) => `${v >= 0 ? '+' : '−'}${(Math.round(Math.abs(v) * 1000) / 10).toString()}%`
const total = computed(() => {
  const sum = sumEffects(props.gear.flatMap((g) => gearEffects(g, sockets.value)))
  return (Object.entries(sum) as [GearEffectKind, number][]).map(([k, v]) => ({
    kind: k,
    text: `${t(KIND_NAME[k])} ${k === 'attackFlat' ? `+${Math.round(v)}` : pct(v)}`,
  }))
})

const heldRows = computed(() => [...props.held].filter((h) => h.count > 0).sort((a, b) => b.count - a.count))

// Suggestions, from the latest saved fights.
const hits = ref<HitView[] | null>(null)
const fights = ref(0)
const loading = ref(false)
async function load() {
  if (loading.value) return
  loading.value = true
  try {
    const r = await recentOwnHits()
    hits.value = r.hits
    fights.value = r.fights
  } catch {
    hits.value = []
  } finally {
    loading.value = false
  }
}
onMounted(load)
const CONF: Record<Confidence, string> = { mid: N('信心：中'), low: N('信心：低') }
const tips = computed(() => {
  if (!hits.value) return []
  return suggest(props.gear, sockets.value, props.held, hits.value)
    .filter((s) => s.change > 0.0005)
    .slice(0, 5)
})
const gearOfKey = (key: number) => props.gear.find((g) => g.key === key)
</script>

<template>
  <section class="card" data-runes>
    <div class="card-head">
      <h2 class="card-title">{{ t('符文') }}</h2>
    </div>
    <div class="grid gap-3 px-3 pb-3">
      <p v-if="!worn.length && !heldRows.length" class="hint" data-runes-empty>{{ t('還沒有符文或寶石的資料。') }}</p>

      <ul v-if="worn.length" class="grid gap-2" data-worn>
        <li v-for="g in worn" :key="g.slot" rounded-lg border border-line bg-raised p-2 data-worn-gear>
          <p text-sm font-semibold>
            {{ gearName(g) }} <span class="hint" font-normal>{{ t(SLOT_NAMES[g.slot]) }}</span>
          </p>
          <ul class="grid gap-1" mt-1>
            <li v-for="(k, i) in g.socketKeys" :key="i" flex items-start gap-2 text-sm data-socket>
              <img
                v-if="k && iconOf(k)"
                :src="iconOf(k)"
                alt=""
                w-6
                h-6
                shrink-0
                object-contain
                @error="failed(iconOf(k))"
              />
              <span v-else w-6 shrink-0 text-center class="hint" aria-hidden="true">◆</span>
              <span min-w-0 break-words>
                <template v-if="k">
                  {{ label(k) }}
                  <span class="hint">{{
                    effectText(g.socketEffects[i]?.length ? g.socketEffects[i] : info(k)?.effects)
                  }}</span>
                </template>
                <span v-else class="hint">{{ t('空') }}</span>
              </span>
            </li>
            <li v-if="g.runeKey" flex items-start gap-2 text-sm data-carved>
              <img
                v-if="iconOf(g.runeKey)"
                :src="iconOf(g.runeKey)"
                alt=""
                w-6
                h-6
                shrink-0
                object-contain
                @error="failed(iconOf(g.runeKey))"
              />
              <span v-else w-6 shrink-0 text-center class="hint" aria-hidden="true">✦</span>
              <span min-w-0 break-words>
                {{ label(g.runeKey) }}<template v-if="g.enhance"> +{{ g.enhance }}</template>
                <span class="hint">{{
                  g.runeEffects
                    .map((e) => e.text)
                    .filter(Boolean)
                    .join('、')
                }}</span>
              </span>
            </li>
            <li v-if="g.enchantEffects.length" text-sm class="hint" break-words data-enchant>
              {{ t('附魔') }}：{{
                g.enchantEffects
                  .map((e) => e.text)
                  .filter(Boolean)
                  .join('、')
              }}
            </li>
          </ul>
        </li>
      </ul>

      <div v-if="total.length" data-total>
        <p class="hint">{{ t('全身合計（可換算成傷害的部分）') }}</p>
        <p text-sm break-words>{{ total.map((x) => x.text).join('　') }}</p>
      </div>

      <div v-if="heldRows.length" data-held>
        <p class="hint">{{ t('背包') }}</p>
        <ul class="grid gap-1" mt-1>
          <li v-for="h in heldRows" :key="h.key" flex items-start gap-2 text-sm data-held-row>
            <img
              v-if="iconOf(h.key)"
              :src="iconOf(h.key)"
              alt=""
              w-6
              h-6
              shrink-0
              object-contain
              @error="failed(iconOf(h.key))"
            />
            <span min-w-0 break-words>
              {{ label(h.key) }} ×{{ h.count }}
              <span class="hint">{{ effectText(h.effects?.length ? h.effects : info(h.key)?.effects) }}</span>
            </span>
          </li>
        </ul>
      </div>

      <div v-if="heldRows.length && worn.length" data-suggest>
        <p class="hint">
          {{ t('搭配建議') }}
          <template v-if="hits && hits.length"
            >・{{
              t('依最近 {n} 場的 {m} 擊重算', { n: Math.min(fights, RECENT_FIGHTS), m: hits.length.toLocaleString() })
            }}</template
          >
        </p>
        <p v-if="loading" class="hint">{{ t('讀取中…') }}</p>
        <p v-else-if="!hits || !hits.length" class="hint" data-suggest-none>{{ t('沒有已存的戰鬥可以重算。') }}</p>
        <p v-else-if="!tips.length" class="hint" data-suggest-none>{{ t('背包裡的寶石沒有比現在更好的換法。') }}</p>
        <ul v-else class="grid gap-1" mt-1>
          <li v-for="(s, i) in tips" :key="i" flex items-start justify-between gap-2 text-sm data-tip>
            <span min-w-0 break-words>
              {{ gearOfKey(s.gearKey) ? gearName(gearOfKey(s.gearKey)!) : '' }}
              {{ t('孔 {n}', { n: s.socket + 1 }) }}：{{ s.from ? label(s.from) : t('空') }} → {{ label(s.to) }}
            </span>
            <span shrink-0 text-right>
              <b class="text-green-400" tabular-nums>{{ pct(s.change) }}</b>
              <span class="hint" block text-xs>{{ t(CONF[s.confidence]) }}</span>
            </span>
          </li>
        </ul>
        <p class="hint" mt-1 text-xs>{{ t('只計暴擊率、攻擊力、傷害等能換算的效果；點數類效果不計。') }}</p>
      </div>
    </div>
  </section>
</template>
