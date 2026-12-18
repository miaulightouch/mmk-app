import { computed, ref, watch } from 'vue'
import { CaptureState, Region, type ShopProduct } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import { progressText } from './progressText'
import { nextRestockMs, restockRule, validClock } from './restock'

function localTime(ms: bigint, minutes: number, precise = false) {
  const iso = new Date(Number(ms) + minutes * 60000).toISOString()
  return iso.slice(0, precise ? 23 : 16).replace('T', ' ') + ' UTC+' + minutes / 60
}

export function useRestock(enabled: () => boolean) {
  const core = useCoreStore()
  const settings = useSettingsStore()
  const text = computed(() => progressText[settings.locale])
  const region = computed(() => {
    const selected = Region[core.region]
    const facts = core.combatFacts
    if (!enabled() || !facts.sourceGeneration || core.sourceFailed || !facts.acceptsProcess(facts.processGeneration)
      || core.status?.state === CaptureState.IDLE || (!facts.sourceActive && !core.character.ended)
      || (core.character.region !== undefined && core.character.region !== selected)) return Region.UNSPECIFIED
    return selected
  })
  const live = computed(() => region.value !== Region.UNSPECIFIED &&
    !!core.character.inventory?.liveCapture && core.combatFacts.sourceActive && !core.character.ended)
  const wallMs = ref(0n)
  watch(live, (active, _, cleanup) => {
    if (!active) return
    const tick = () => {
      const now = Date.now()
      wallMs.value = Number.isSafeInteger(now) ? BigInt(now) : 0n
    }
    tick()
    const timer = setInterval(tick, 1000)
    cleanup(() => clearInterval(timer))
  }, { immediate: true })
  const source = computed(() => {
    if (region.value === Region.UNSPECIFIED) return 0n
    if (live.value) return wallMs.value
    if (core.character.inventory?.liveCapture) return 0n
    return core.character.missionSourceMs
  })
  const basis = computed(() => {
    const t = text.value
    if (!validClock(source.value)) return t.noClock
    // A public page may have a timestamp before any personal snapshot
    // establishes the capture type. Such a page uses only source time.
    const replay = core.character.inventory?.liveCapture === false || core.mode === 'recording'
    const label = live.value ? t.liveClock : replay ? t.replayClock : t.sourceClock
    return label + ' ' + localTime(source.value, region.value === Region.TW ? 480 : 540, true)
  })

  function cycle(product?: ShopProduct) {
    const rule = product && restockRule(product, region.value)
    if (!rule) return rule === null ? text.value.noCycle : '—'
    return rule.cycle === 'Weekly' ? text.value.weekly : text.value.daily
  }

  function restock(product?: ShopProduct) {
    const t = text.value
    const rule = product && restockRule(product, region.value)
    if (!rule || !product) return rule === null ? t.noCycle : t.unknownRestock
    const next = nextRestockMs(product, region.value, source.value)
    return next ? localTime(next, rule.minutes) :
      (rule.cycle === 'Daily' ? t.daily : t.monday) + ' 06:00 UTC+' + rule.minutes / 60
  }
  return { restock, cycle, basis }
}
