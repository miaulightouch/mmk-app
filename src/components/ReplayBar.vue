<script setup lang="ts">
// Controls of the saved fight on screen, played again in this window (or page) alone: play from the start or pause,
// jump, speed, and back to the live fight. Shown with every saved fight, which opens at its end. One low row at every
// width; on a touch screen each button takes a finger anywhere in the row's height and a little to each side.
import { computed } from 'vue'
import Icon from '@/components/Icon.vue'
import Select from '@/components/ui/Select.vue'
import { dur } from '@/lib/format'
import { host, t } from '@/lib/i18n'
import { useMeterStore } from '@/stores/meter'

const meter = useMeterStore()
const r = computed(() => meter.replay)
const SPEEDS = [1, 2, 4, 8, 16].map((s) => ({ value: s, text: t('common.times', { n: s }) }))
const speed = computed({ get: () => r.value?.speed ?? 1, set: (s: number) => meter.setSpeed(s) })
/** How far in, as a share of the fight (fills the track up to the handle). */
const done = computed(() => (r.value?.end ? Math.min(r.value.at / r.value.end, 1) : 0))
/** A finger may land anywhere in the row's height and a little to each side: the bar's padding (4 px) past the 1 px border. */
const HIT = 'relative after:(content-empty absolute -inset-1.25)'
const BTN = 'size-8 shrink-0 px-0'
const STOP = 'h-8 min-w-8 shrink-0 max-sm:px-0'
</script>

<template>
  <div
    v-if="r"
    role="group" :aria-label="t('settings.packets.replayStart')"
    class="replaybar"
    flex items-center gap-3 px-3 py-1 bg-raised border-t border-line text-sm text-muted whitespace-nowrap max-sm:(gap-2 px-2)
  >
    <span shrink-0 text-accent font-semibold max-sm:hidden>{{ t('settings.packets.replayStart') }}</span>
    <button type="button" class="btn-primary" :class="[BTN, HIT]" :title="r.playing ? t('replay.pause') : t('replay.playStart')" :aria-label="r.playing ? t('replay.pause') : t('replay.play')" @click="meter.togglePlay()">
      <Icon :name="r.playing ? 'pause' : 'play'" :size="18" />
    </button>
    <div flex items-center gap-3 flex-1 min-w-0 max-sm:gap-1.5>
      <input
        type="range" class="seek" flex-1 min-w-12 :min="0" :max="r.end ?? 0" step="0.1" :value="r.at" :disabled="r.end === null"
        :style="{ '--done': `${done * 100}%` }"
        :aria-label="t('replay.replayPosition')" :aria-valuetext="`${dur(r.at)} / ${r.end === null ? '—' : dur(r.end)}`"
        @input="meter.seek(Number(($event.target as HTMLInputElement).value))"
      />
      <span shrink-0 font-mono text-text max-sm:text-xs>{{ r.end === null ? '—' : dur(r.at) }} / {{ r.end === null ? '—' : dur(r.end) }}</span>
    </div>
    <Select v-model="speed" :options="SPEEDS" :label="t('replay.replaySpeed')" large h-8 w-18 shrink-0 :class="HIT" class="max-sm:w-17" />
    <button type="button" class="btn" border-line-strong :class="[STOP, HIT]" :title="t('replay.backLive')" :aria-label="t('replay.backLive')" @click="meter.follow()">
      <Icon name="stop" :size="16" /><span max-sm:hidden>{{ t('replay.backLive') }}</span>
    </button>
    <span v-if="r.error" min-w-0 truncate class="max-w-1/3" text-bad :title="host(r.error)">{{ host(r.error) }}</span>
  </div>
</template>
