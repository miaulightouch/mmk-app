<script setup lang="ts">
// One row of the quest log, for a quest or a part-time job alike, laid out like the game's quest cards: its giver's
// portrait at the left; the title, who gives it and the small labels (its kind, or a job's difficulty and what it is
// about) in the middle, with what it asks and how far it is (an estimate) under them; and at the right where it is (not accepted, in
// progress, ready, done: on every row) with the time it has left. A job tells no progress: it has no bar.
import Icon from '@/components/Icon.vue'
import GameIcon from '@/components/barter/GameIcon.vue'
import { t } from '@/lib/i18n'
import { until } from '@/lib/missions'
import { PHASE, type QuestPhase, type QuestRow } from '@/lib/quests'

defineProps<{ row: QuestRow; now: number }>()
const pct = (x: number) => `${Math.round(x * 100)}%`
/** The state's look: it must be seen from afar, on a job above all. */
const LOOK: Record<QuestPhase, string> = {
  open: 'border-line text-muted',
  accepted: 'border-accent text-accent bg-accent/10',
  ready: 'border-good text-good bg-good/10',
  done: 'border-line text-muted bg-raised',
}
</script>

<template>
  <li
    flex
    gap-2.5
    rounded
    border
    border-line
    px-2.5
    py-2
    min-w-0
    :class="row.phase === 'done' ? 'opacity-60' : ''"
    :title="row.description"
    :data-phase="row.phase"
    data-quest
  >
    <GameIcon kind="npc" :name="row.icon" :size="48" bare>
      <!-- No portrait (a giver the client has none for): the kind of thing it is, not an empty box. -->
      <span size-full flex items-center justify-center text-muted data-fallback>
        <Icon :name="row.job ? 'hammer' : 'tasks'" :size="26" />
      </span>
    </GameIcon>
    <div flex-1 min-w-0>
      <div flex items-start gap-2>
        <b flex-1 min-w-0 text-sm break-words data-title>{{ row.title }}</b>
        <span
          shrink-0
          rounded-full
          border
          px-2
          py-px
          text-xs
          font-semibold
          whitespace-nowrap
          :class="LOOK[row.phase]"
          data-badge
          >{{ t(PHASE[row.phase]) }}</span
        >
      </div>
      <div flex items-baseline gap-2>
        <p v-if="row.sub" class="hint" flex-1 min-w-0 text-xs break-words>{{ row.sub }}</p>
        <!-- How far a job is: an estimate (the game sends none), said so on the number and in its tip. -->
        <span
          v-if="row.far"
          shrink-0
          text-xs
          text-muted
          tabular-nums
          underline
          decoration-dotted
          cursor-help
          :title="t('quests.distanceTip')"
          data-distance
          >{{ row.far }}</span
        >
        <span
          v-if="row.deadline"
          ml-auto
          shrink-0
          text-xs
          tabular-nums
          :class="row.expired ? 'text-warn' : 'text-muted'"
          data-deadline
        >
          {{ row.expired ? t('quests.expired') : t('quests.timeLeft', { time: until(row.deadline, now) }) }}
        </span>
      </div>
      <p v-if="row.phase === 'open' && row.description" class="hint" text-xs mt-0.5 break-words>
        {{ row.description }}
      </p>
      <div v-if="row.tags.length" flex flex-wrap gap-1 mt-1>
        <span v-for="x in row.tags" :key="x" rounded bg-raised px-1.5 py-px text-xs text-muted data-tag>{{ x }}</span>
      </div>
      <ul v-if="row.phase !== 'open' && row.phase !== 'done' && row.objectives.length" mt-1.5 flex flex-col gap-1>
        <li v-for="(o, i) in row.objectives" :key="i" text-xs data-objective>
          <div flex items-baseline gap-2>
            <span flex-1 min-w-0 break-words :class="o.done ? 'text-muted' : ''">{{ o.text }}</span>
            <span shrink-0 tabular-nums :class="o.done ? 'text-good' : ''"
              >{{ o.count }}<template v-if="o.goal">/{{ o.goal }}</template></span
            >
          </div>
          <div v-if="o.goal" h-1 rounded bg-raised overflow-hidden mt-0.5>
            <div
              h-full
              :class="o.done ? 'bg-good' : 'bg-accent'"
              :style="{ width: pct(Math.min(1, o.count / o.goal)) }"
            />
          </div>
        </li>
      </ul>
    </div>
  </li>
</template>
