<script setup lang="ts">
// The runes and gems on the gear worn, what they give in all, those held, and what putting a held one in a socket
// would do to the damage of our latest fights (worked out hit by hit: lib/runePlan.ts).
import { computed, onMounted, ref } from 'vue'
import { iconUrl } from '@/lib/backend'
import { SLOT_NAMES } from '@/lib/character'
import { N, t, type Key } from '@/lib/i18n'
import { type Confidence, gearEffects, suggest, sumEffects } from '@/lib/runePlan'
import { RECENT_FIGHTS, recentOwnHits } from '@/lib/recentHits'
import { useNamesStore } from '@/stores/names'
import type { Gear, GearEffect, GearEffectKind, HitView, Socketable, SocketableStockState } from '@/types'
import { report } from '@/lib/report'

const props = defineProps<{
  gear: Gear[]
  held: SocketableStockState[]
}>()
const names = useNamesStore()

const sockets = computed(() => names.names.socketables ?? {})
const info = (key: number): Socketable | undefined => sockets.value[key]
const label = (key: number) => info(key)?.name || t('character.gemRune', { key })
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
    .join(t('common.listSeparator'))
const gearName = (g: Gear) => names.names.equipment[g.key] || t('character.equipment', { key: g.key })

const KIND_NAME: Record<GearEffectKind, Key | ''> = {
  text: '',
  attack: N('character.attack'),
  attackFlat: N('character.attackFlat'),
  damage: N('common.damage'),
  final: N('common.finalDamage'),
  critRate: N('common.critRate'),
  critDamage: N('character.critDamage'),
  powerfulDamage: N('character.powerfulHitDamage'),
  rapidDamage: N('character.rapidHitDamage'),
}
const pct = (v: number) => `${v >= 0 ? '+' : '−'}${(Math.round(Math.abs(v) * 1000) / 10).toString()}%`
const total = computed(() => {
  const sum = sumEffects(props.gear.flatMap((g) => gearEffects(g, sockets.value)))
  return (Object.entries(sum) as [GearEffectKind, number][]).map(([k, v]) => {
    const name = KIND_NAME[k]
    return {
      kind: k,
      text: `${name && t(name)} ${k === 'attackFlat' ? `+${Math.round(v)}` : pct(v)}`,
    }
  })
})

/** A held stock's own effects; where the core gives none (a rune carries no rolls of its own), the effects of the gem or rune as the game has it. */
const heldEffects = (h: SocketableStockState) => (h.effects.length ? h.effects : info(h.key)?.effects)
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
  } catch (e) {
    // Shown as no suggestions; what failed is said in the status bar.
    report('recentOwnHits', { show: true })(e)
    hits.value = []
  } finally {
    loading.value = false
  }
}
onMounted(load)
const CONF: Record<Confidence, Key> = { mid: N('character.confidenceMedium'), low: N('character.confidenceLow') }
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
      <h2 class="card-title">{{ t('character.rune') }}</h2>
    </div>
    <div class="grid gap-3 px-3 pb-3">
      <p v-if="!worn.length && !heldRows.length" class="hint" data-runes-empty>{{ t('character.noRuneData') }}</p>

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
                <span v-else class="hint">{{ t('character.slotEmpty') }}</span>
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
                <span class="hint">{{ effectText(g.runeEffects) }}</span>
              </span>
            </li>
            <li v-if="g.enchantEffects.length" text-sm class="hint" break-words data-enchant>
              {{ t('character.enchantment') }}：{{ effectText(g.enchantEffects) }}
            </li>
          </ul>
        </li>
      </ul>

      <div v-if="total.length" data-total>
        <p class="hint">{{ t('character.gearTotal') }}</p>
        <p text-sm break-words>{{ total.map((x) => x.text).join('　') }}</p>
      </div>

      <div v-if="heldRows.length" data-held>
        <p class="hint">{{ t('common.bag') }}</p>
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
              <span class="hint">{{ effectText(heldEffects(h)) }}</span>
            </span>
          </li>
        </ul>
      </div>

      <div v-if="heldRows.length && worn.length" data-suggest>
        <p class="hint">
          {{ t('character.suggestions') }}
          <template v-if="hits && hits.length"
            >{{ t('common.sep') }}{{
              t('character.workedOutOver', { n: Math.min(fights, RECENT_FIGHTS), m: hits.length.toLocaleString() })
            }}</template
          >
        </p>
        <p v-if="loading" class="hint">{{ t('common.loading') }}</p>
        <p v-else-if="!hits || !hits.length" class="hint" data-suggest-none>{{ t('character.noSavedFights') }}</p>
        <p v-else-if="!tips.length" class="hint" data-suggest-none>{{ t('character.noBetterGem') }}</p>
        <ul v-else class="grid gap-1" mt-1>
          <li v-for="(s, i) in tips" :key="i" flex items-start justify-between gap-2 text-sm data-tip>
            <span min-w-0 break-words>
              {{ gearOfKey(s.gearKey) ? gearName(gearOfKey(s.gearKey)!) : '' }}
              {{ t('character.socket', { n: s.socket + 1 }) }}：{{
                s.from ? label(s.from) : t('character.slotEmpty')
              }}
              → {{ label(s.to) }}
            </span>
            <span shrink-0 text-right>
              <b class="text-green-400" tabular-nums>{{ pct(s.change) }}</b>
              <span class="hint" block text-xs>{{ t(CONF[s.confidence]) }}</span>
            </span>
          </li>
        </ul>
        <p class="hint" mt-1 text-xs>{{ t('character.convertibleOnly') }}</p>
      </div>
    </div>
  </section>
</template>
