<script setup lang="ts">
// Our character as it is now: its gear in two columns around who it is (name, level, job, combat score) and
// where it is (what it is doing, and the quest it is on, the game does not tell: not shown). Dyed gear shows as dyed
// (colored by the app as the game does, as near as known). Under it, the runes, and the equipment plan. What is not known is
// left out, not guessed. What it carries is the bag and storage page.
import { computed, ref } from 'vue'
import DyeUnknownMark from '@/components/character/DyeUnknownMark.vue'
import EnhancePanel from '@/components/character/EnhancePanel.vue'
import RunePanel from '@/components/character/RunePanel.vue'
import Icon from '@/components/Icon.vue'
import MoneyChoices from '@/components/MoneyChoices.vue'
import Modal from '@/components/ui/Modal.vue'
import { iconUrl } from '@/lib/backend'
import { LEFT, type Place, RIGHT, SLOT_NAMES, column, known, others, wallet } from '@/lib/character'
import { t } from '@/lib/i18n'
import { useCurrentCharacter } from '@/lib/currentCharacter'
import { questText } from '@/lib/quests'
import { tileStyle } from '@/lib/rarity'
import { useNamesStore } from '@/stores/names'
import { usePrefsStore } from '@/stores/prefs'
import type { Gear } from '@/types'

const names = useNamesStore()
const prefs = usePrefsStore()
const { c, records } = useCurrentCharacter()

const left = computed(() => column(c.value, LEFT))
const right = computed(() => column(c.value, RIGHT))
const extra = computed(() => others(c.value))

const jobName = computed(() => (c.value?.job != null ? names.names.jobs[c.value.job] : undefined))
const jobIcon = computed(() => {
  const n = names.iconsReady && c.value?.job != null ? names.names.jobIcons[c.value.job] : undefined
  return n ? iconUrl('job', n) : undefined
})
/** The title the game shows over the name; one the client has no name for is left out (not guessed). */
const titleName = computed(() => (c.value?.title != null ? names.names.titles?.[c.value.title] : undefined))
const zoneName = computed(() => {
  const z = c.value?.zone
  if (z == null) return undefined
  return names.zoneName(z) ?? (z ? t('character.zone', { key: z }) : t('character.unknownZone'))
})

/** Icons the app could not give (the client has none): the slot's letter stands in; not asked for twice. */
const broken = ref(new Set<string>())
const gearIcon = (g: Gear) => {
  const n = names.iconsReady ? names.names.equipmentIcons?.[g.key] : undefined
  // A dyed piece's as dyed (made by the app when first asked for).
  const url = n ? iconUrl('item', g.dye ? `${n}.${g.dye}` : n) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const failed = (url: string | undefined) => {
  if (url) broken.value = new Set(broken.value).add(url)
}
/** A dyeable piece whose dye is not told: its icon is the shape in grey, not its colours. */
const dyeUnknown = (g: Gear) => {
  const n = names.names.equipmentIcons?.[g.key]
  return !g.dye && !!n && names.dyeUnknown.has(n)
}
/** The wallet: the moneys chosen to show (here, or on the settings page), as the game names them. */
const shown = (x: string) => questText(x, names.names.npcs, names.names.questWords ?? {})
const moneyName = (m: { money: number; name: string }) => shown(m.name) || t('common.currencyLabel', { key: m.money })
const moneyIcon = (m: { icon: string; rune: boolean }) => {
  const url = names.iconsReady && m.icon ? iconUrl(m.rune ? 'rune' : 'item', m.icon) : undefined
  return url && !broken.value.has(url) ? url : undefined
}
const money = computed(() =>
  wallet(records.value?.inventory, names.names.moneys ?? {}).filter((m) => !prefs.hiddenMoneys.includes(m.money)),
)
const moneyChoices = ref(false)
const gearName = (g: Gear) => names.names.equipment[g.key] || t('character.equipment', { key: g.key })
/** Everything known of a piece, for its tooltip. */
const gearTip = (g: Gear) =>
  [
    gearName(g),
    g.enhance ? `+${g.enhance}` : null,
    dyeUnknown(g) ? t('character.dyeUnknown') : null,
    t('character.attributeBase', { n: g.attribute.toLocaleString(), base: g.baseAttribute.toLocaleString() }),
    g.durability != null ? t('character.durability', { n: g.durability }) : null,
    g.sockets ? t('character.sockets', { n: g.socketed, max: g.sockets }) : null,
    g.amplify ? t('character.amplified', { n: g.amplify }) : null,
    g.rune ? t('character.runeEngraved') : null,
    g.enchanted ? t('character.enchanted') : null,
  ]
    .filter(Boolean)
    .join('\n')
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-3 max-sm:p-2>
    <p v-if="!known(c)" class="hint" grid place-items-center text-center h-full p-4 data-empty>
      {{ t('common.noCharacterData') }}
    </p>

    <div v-else class="grid gap-3 content-start">
      <!-- Who, and what it wears. -->
      <section
        class="card p-3 grid gap-3 grid-cols-2 md:grid-cols-[minmax(9rem,14rem)_1fr_minmax(9rem,14rem)]"
        data-gear
      >
        <template v-for="(col, side) in [left, right]" :key="side">
          <ul
            grid
            gap-2
            content-start
            :class="side === 0 ? 'md:order-1 order-2' : 'md:order-3 order-3'"
            :data-column="side === 0 ? 'left' : 'right'"
          >
            <li
              v-for="s in col"
              :key="s.slot"
              flex
              items-center
              gap-2
              rounded-lg
              border
              border-line
              bg-raised
              p-1.5
              min-w-0
              :title="s.gear ? gearTip(s.gear) : undefined"
              data-slot
              :data-name="s.slot"
              :data-empty="!s.gear || undefined"
            >
              <span v-if="s.gear && gearIcon(s.gear)" relative shrink-0 w-10 h-10>
                <img
                  :src="gearIcon(s.gear)"
                  alt=""
                  @error="failed(gearIcon(s.gear!))"
                  w-10
                  h-10
                  rounded-md
                  border
                  :style="tileStyle()"
                  object-contain
                  data-gear-icon
                />
                <DyeUnknownMark v-if="dyeUnknown(s.gear)" />
              </span>
              <!-- No icon: the slot's first letter. -->
              <span
                v-else
                grid
                place-items-center
                shrink-0
                w-10
                h-10
                rounded-md
                border
                :style="tileStyle()"
                text-muted
                text-xs
                aria-hidden="true"
              >
                {{ t(SLOT_NAMES[s.slot]).slice(0, 1) }}
              </span>
              <span min-w-0 flex-1>
                <span class="hint" block truncate>{{ t(SLOT_NAMES[s.slot]) }}</span>
                <template v-if="s.gear">
                  <span block text-sm break-words data-gear-name>{{ gearName(s.gear) }}</span>
                  <span flex items-center gap-1.5 text-xs>
                    <b v-if="s.gear.enhance" text-accent tabular-nums data-enhance>+{{ s.gear.enhance }}</b>
                    <span v-if="s.gear.sockets" class="hint" tabular-nums data-sockets
                      >◆ {{ s.gear.socketed }}/{{ s.gear.sockets }}</span
                    >
                    <span v-if="s.gear.rune" class="hint" data-rune>{{ t('character.rune') }}</span>
                  </span>
                </template>
                <span v-else class="hint" block>{{ c?.equipmentKnown ? t('character.unequipped') : '—' }}</span>
              </span>
            </li>
          </ul>
        </template>

        <!-- Who it is. -->
        <div
          order-1
          md:order-2
          col-span-2
          md:col-span-1
          grid
          content-start
          justify-items-center
          gap-2
          text-center
          py-2
          data-profile
        >
          <!-- Like the game's own HUD: the round portrait (the job's emblem: the app has no picture of the
               character), the level on a disc at its foot, the title over the name beside it. The game's ring (the
               progress of points other than experience: their maximum is not known) and its bars (HP: the current value is not readable; the
               job's skill resource) are left out. -->
          <div flex items-center gap-3 pb-2 text-left max-w-full data-hud>
            <span relative shrink-0 w-20 h-20>
              <span
                grid
                place-items-center
                w-full
                h-full
                rounded-full
                border-4
                border-hud-frame
                bg-bg
                overflow-hidden
                data-portrait
              >
                <img v-if="jobIcon" :src="jobIcon" alt="" w-14 h-14 object-contain />
                <Icon v-else name="person" :size="36" />
              </span>
              <span
                v-if="c?.level != null"
                absolute
                right--1
                bottom--1
                grid
                place-items-center
                min-w-8
                h-8
                px-1
                rounded-full
                bg-hud-level
                text-hud-frame
                font-bold
                tabular-nums
                data-level
                >{{ c.level }}</span
              >
            </span>
            <span grid gap-0.5 min-w-0>
              <span v-if="titleName" text-sm text-strong text-shadow-sm break-words data-title>{{ titleName }}</span>
              <h2 text-lg font-bold text-strong text-shadow-sm break-words data-name>
                {{ c?.name ?? t('character.nameUnknown') }}
              </h2>
              <span v-if="jobName" text-sm text-muted data-job>{{ jobName }}</span>
            </span>
          </div>
          <p v-if="c?.combatScore != null" data-combat-score>
            <span class="hint" block>{{ t('character.combatScore') }}</span>
            <span text-2xl font-semibold tabular-nums>{{ c.combatScore.toLocaleString() }}</span>
          </p>
          <p v-if="zoneName" inline-flex items-center justify-center gap-1 text-sm text-muted data-zone>
            <Icon name="pin" :size="14" />{{ zoneName }}
          </p>
          <p v-if="c && !c.equipmentKnown" class="hint" data-gear-unknown>{{ t('character.equipmentAfterZone') }}</p>
          <ul v-if="extra.length" class="hint" data-other-gear>
            <li v-for="g in extra" :key="g.key">
              {{ gearName(g) }}<template v-if="g.enhance"> +{{ g.enhance }}</template>
            </li>
          </ul>
        </div>
      </section>

      <!-- The wallet: which moneys show is chosen here (or on the settings page). -->
      <button
        type="button"
        class="card"
        flex
        flex-wrap
        items-center
        gap-x-3
        gap-y-1
        px-3
        py-2
        text-sm
        text-left
        cursor-pointer
        hover:bg-raised
        :title="t('character.chooseCurrencies')"
        data-currencies
        @click="moneyChoices = true"
      >
        <span class="hint">{{ t('character.currencies') }}</span>
        <span
          v-for="m in money"
          :key="m.money"
          inline-flex
          items-center
          gap-1
          :title="moneyName(m)"
          data-money
          :data-key="m.money"
        >
          <img v-if="moneyIcon(m)" :src="moneyIcon(m)" alt="" w-5 h-5 object-contain @error="failed(moneyIcon(m))" />
          <span v-else class="hint">{{ moneyName(m) }}</span>
          <span tabular-nums>{{ m.amount.toLocaleString() }}</span>
        </span>
        <span v-if="!money.length" class="hint">—</span>
        <Icon name="settings" :size="14" ml-auto text-muted />
      </button>
      <Modal v-model:open="moneyChoices" :title="t('common.walletOnCharacterPage')" narrow>
        <MoneyChoices />
        <template #actions>
          <button type="button" class="btn" data-money-choices-close @click="moneyChoices = false">
            {{ t('common.close') }}
          </button>
        </template>
      </Modal>
      <div grid gap-3 md:grid-cols-2>
        <RunePanel :gear="c?.equipment ?? []" :held="records?.inventory?.socketables ?? []" />
        <EnhancePanel :gear="c?.equipment ?? []" :inventory="records?.inventory" />
      </div>
    </div>
  </main>
</template>
