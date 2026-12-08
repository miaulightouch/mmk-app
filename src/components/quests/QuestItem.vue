<script setup lang="ts">
// One line of the quest log, for a quest or a part-time job alike: its title (and when it must be done by), who gives
// it, and what it asks with how far it is. A job has no progress to tell: its bar is empty until it is done.
import { t } from '@/lib/i18n'
import { until } from '@/lib/missions'
import type { QuestRow } from '@/lib/quests'

defineProps<{ row: QuestRow; now: number }>()
const pct = (x: number) => `${Math.round(x * 100)}%`
</script>

<template>
  <li
    rounded
    border
    border-line
    px-2.5
    py-2
    min-w-0
    :class="row.status === 'done' ? 'opacity-60' : ''"
    :title="row.description"
    data-quest
  >
    <div flex items-baseline gap-2>
      <b flex-1 min-w-0 text-sm break-words data-title>{{ row.title }}</b>
      <span v-if="row.badge" shrink-0 text-xs text-muted data-badge>{{ row.badge }}</span>
      <span
        v-if="row.deadline"
        shrink-0
        text-xs
        tabular-nums
        :class="row.expired ? 'text-warn' : 'text-muted'"
        data-deadline
      >
        {{ row.expired ? t('已截止') : t('剩餘 {time}', { time: until(row.deadline, now) }) }}
      </span>
    </div>
    <p v-if="row.sub" class="hint" text-xs break-words>{{ row.sub }}</p>
    <ul v-if="row.status === 'accepted' && row.objectives.length" mt-1 flex flex-col gap-1>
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
    <p v-else-if="row.status === 'open' && row.description" class="hint" text-xs mt-0.5 break-words>
      {{ row.description }}
    </p>
  </li>
</template>
