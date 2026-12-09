<script setup lang="ts">
// What the character's altering (加工) facilities are making, as it goes: each facility's works in order, each with how
// far it is and how long it has left (counted each second on this device's clock), and how long the facility has left
// in all. As last told: a result taken while MMK was not listening still shows here as ready.
import { useIntervalFn } from '@vueuse/core'
import { computed, onMounted, ref } from 'vue'
import AlteringSlot from '@/components/altering/AlteringSlot.vue'
import PageMeta from '@/components/PageMeta.vue'
import Icon from '@/components/Icon.vue'
import { clock, FACILITY_NAME, facilities } from '@/lib/altering'
import { iconUrl } from '@/lib/backend'
import { t } from '@/lib/i18n'
import { useNamesStore } from '@/stores/names'
import { useProgressStore } from '@/stores/progress'
import type { AlteringFacility } from '@/types'

const store = useProgressStore()
const names = useNamesStore()
onMounted(() => void store.load())
const now = ref(Date.now() / 1000)
useIntervalFn(() => (now.value = Date.now() / 1000), 1000)

const pick = ref<string | null>(null)
const chars = computed(() => store.progress.characters)
const char = computed(() => chars.value.find((c) => c.name === pick.value) ?? chars.value[0])
const altering = computed(() => char.value?.records?.altering ?? null)
const board = computed(() => altering.value && facilities(altering.value, names.names, now.value))

const facilityName = (f: AlteringFacility) => names.names.alteringFacilities?.[f] || t(FACILITY_NAME[f])
// The facility's own icon, where the game data names one and it loads; none else (no stand-in).
const failed = ref(new Set<AlteringFacility>())
const facilityIcon = (f: AlteringFacility) => {
  const n = names.names.alteringFacilityIcons?.[f]
  return names.iconsReady && n && !failed.value.has(f) ? iconUrl('facility', n) : ''
}
const updated = computed(() => {
  const s = char.value?.records?.updated
  return s
    ? new Date(s * 1000).toLocaleString(undefined, {
        month: 'numeric',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      })
    : ''
})
</script>

<template>
  <main class="page" min-h-0 overflow-auto p-2 flex flex-col gap-2>
    <p v-if="!char" class="empty" h-full grid place-items-center text-center>
      {{ t('還沒有角色資料：進遊戲後換一次區域（或傳送）就會出現。') }}
    </p>
    <template v-else>
      <div flex flex-wrap items-center gap-1.5>
        <button
          v-for="c in chars"
          :key="c.name"
          class="btn"
          :class="c.name === char.name ? 'border-accent text-accent' : ''"
          :aria-pressed="c.name === char.name"
          @click="pick = c.name"
        >
          {{ c.name }}
        </button>
        <PageMeta v-if="board && updated" data-updated>{{ t('{time} 的資料', { time: updated }) }}</PageMeta>
      </div>

      <div v-if="!board" flex-1 grid place-items-center data-empty>
        <div flex flex-col items-center gap-3 max-w-sm text-center px-4>
          <span size-16 grid place-items-center rounded-full bg-raised border border-line text-accent
            ><Icon name="hammer" :size="32"
          /></span>
          <h2 text-base font-semibold>{{ t('加工追蹤') }}</h2>
          <p class="hint" text-sm>
            {{ t('還沒有這個角色的加工資料：進遊戲後換一次區域（或傳送）就會出現。') }}
          </p>
        </div>
      </div>

      <template v-else>
        <ul grid gap-2 class="grid-cols-1 lg:grid-cols-2" data-facilities>
          <li
            v-for="f in board.all"
            :key="f.facility"
            class="card"
            min-w-0
            flex
            flex-col
            data-facility
            :data-idle="f.works.length ? undefined : true"
          >
            <header flex items-center gap-2 px-3 pt-2 pb-1>
              <img
                v-if="facilityIcon(f.facility)"
                :src="facilityIcon(f.facility)"
                alt=""
                size-6
                shrink-0
                object-contain
                class="-my-0.5"
                data-facility-icon
                @error="failed = new Set(failed).add(f.facility)"
              />
              <b flex-1 min-w-0 truncate text-sm>{{ facilityName(f.facility) }}</b>
              <span
                v-if="f.works.length"
                shrink-0
                text-sm
                font-semibold
                tabular-nums
                :class="f.left ? 'text-accent' : 'text-good'"
                :title="t('全部完成還要多久')"
                data-total
                >{{ f.left ? t('全部完成 {time}', { time: clock(f.left) }) : t('全部完成') }}</span
              >
              <span v-if="f.works.length" class="hint" shrink-0 ml-2 tabular-nums data-count
                >{{ f.done }}/{{ f.works.length }}</span
              >
            </header>
            <p v-if="!f.works.length" class="hint" px-3 pt-1 pb-3 text-sm>{{ t('目前沒有加工中的項目。') }}</p>
            <ul v-else grid gap-x-0.5 gap-y-2.5 pt-1 pb-3 class="grid-cols-6 px-1 sm:grid-cols-7 sm:gap-x-1 sm:px-2">
              <AlteringSlot v-for="(w, i) in f.works" :key="i" :work="w" />
            </ul>
          </li>
        </ul>
      </template>
    </template>
  </main>
</template>
