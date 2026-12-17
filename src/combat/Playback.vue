<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { useCombatStore } from '../stores/combat'
import { clock, formatMemory, strings } from './i18n'

defineOptions({ name: 'CombatPlayback' })

const combat = useCombatStore()
const text = computed(() => strings[combat.locale])
const duration = computed(() => combat.last - combat.first)
const elapsed = computed(() => combat.head - combat.first)
const capturing = computed(() => !!combat.live && !combat.live.ended)
const active = computed(() => !combat.saved && capturing.value)
const speed = ref(1)
const canPlay = computed(() => duration.value > 0n)
const running = computed(() => combat.playing || (active.value && combat.position === null))
const steps = 1_000_000n

const battles = computed(() => combat.saved ? [] : combat.page?.battles ?? [])
const activeBattle = computed(() => battles.value.findIndex(b =>
  b.firstIngestOrder === combat.encounter?.encounter.firstIngestOrder))
function jump(event: Event) {
  const battle = battles.value[Number((event.target as HTMLSelectElement).value)]
  if (!battle) return
  combat.selection = null
  combat.recent = false
  const end = battle.end
  const time = end ? BigInt(end.tsNs) - (end.reason === 'zone' || end.reason === 'boss' ? 1n : 0n) : combat.last
  void combat.seek(time < BigInt(battle.lastTsNs) ? BigInt(battle.lastTsNs) : time)
}

function scrub(event: Event) {
  const fraction = BigInt((event.target as HTMLInputElement).value)
  void combat.seek(combat.first + duration.value * fraction / steps)
}

function toggle() {
  if (running.value) {
    void combat.pause()
    return
  }
  if (combat.head === combat.last && !active.value) void combat.seek(combat.first, true)
  else combat.playing = true
}

// This clock moves through the already received source interval. It never
// sends playback commands to the capture process.
watch(() => combat.playing, (playing, _, cleanup) => {
  if (!playing) return
  let previous: number | undefined
  let sampledAt: number | undefined
  let frame = requestAnimationFrame(tick)
  function tick(time: number) {
    if (!combat.playing) return
    sampledAt ??= time
    if (previous !== undefined) {
      const delta = BigInt(Math.round((time - previous) * 1e6 * speed.value))
      // Avoid rebuilding the full source summary at display refresh rate.
      const sample = time - sampledAt >= 250
      if (sample) sampledAt = time
      void combat.advance(delta, sample)
    }
    previous = time
    if (combat.playing) frame = requestAnimationFrame(tick)
  }
  cleanup(() => cancelAnimationFrame(frame))
})
onUnmounted(() => {
  if (combat.playing) void combat.pause()
})
</script>

<template>
  <div class="transport bg-stone-900 border-stone-700">
    <select v-if="battles.length > 1" class="bg-stone-800" :aria-label="text.thisSession" :value="activeBattle" @change="jump">
      <option disabled value="-1">{{ text.thisSession }}</option>
      <option v-for="(battle,i) in battles" :key="battle.firstIngestOrder" :value="i">
        #{{ i + 1 }} · {{ clock(BigInt(battle.firstTsNs) - combat.first) }} · {{ text.hit }} {{ battle.hits }}
      </option>
    </select>
    <button class="play bg-yellow-400 text-stone-950" :aria-label="running ? text.pause : text.play"
            :disabled="!canPlay" @click="toggle">{{ running ? 'Ⅱ' : '▶' }}</button>
    <button :disabled="!canPlay" :aria-label="text.back" @click="combat.seek(combat.head - 10_000_000_000n)">↶ 10 {{ text.seconds }}</button>
    <span>{{ clock(elapsed) }}</span>
    <input type="range" class="accent-yellow-400" :aria-label="text.seek"
           :value="canPlay ? String(elapsed * steps / duration) : 0" :disabled="!canPlay"
           min="0" :max="String(steps)" @input="scrub">
    <span class="text-stone-400">{{ clock(duration) }}</span>
    <select v-model.number="speed" class="bg-stone-800" :aria-label="text.speed">
      <option v-for="factor in [1, 2, 4]" :key="factor" :value="factor">{{ factor }}×</option>
    </select>
  </div>
  <footer class="bg-stone-950 text-stone-400">
    <span class="text-stone-100" role="status"><i :class="capturing ? 'bg-emerald-400' : 'bg-stone-400'"/>
      {{ capturing ? text.capturing : text.stopped }}</span>
    <span>{{ text.latency }} <b>—</b></span>
    <span class="ml-auto">CPU <b>—</b></span>
    <span>RAM <b>{{ formatMemory(null) }}</b></span>
  </footer>
</template>

<style scoped>
.transport, footer { display: flex; align-items: center; gap: var(--gap); padding: 4px var(--side); font-size: var(--small); flex-wrap: wrap }
.transport { border-block: 1px solid; border-color: var(--colors-stone-700); min-width: 0 }
footer { column-gap: max(10px, calc(1.5 * var(--gap))) }
footer i { display: inline-block; width: 8px; height: 8px; border-radius: 100% }
b { color: var(--colors-stone-100) }
input { flex: 1; width: 0; min-width: 32px }
.play { width: 2.2em; height: 2.2em; border-radius: 50%; font-weight: bold }
select { padding: 3px; border-radius: 4px }
</style>
