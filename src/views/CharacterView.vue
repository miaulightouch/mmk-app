<script setup lang="ts">
import { remote } from '../remote'
import RemoteDevices from './RemoteDevices.vue'
import PartyMap from './PartyMap.vue'
import InventoryView from './InventoryView.vue'
import { progressText } from './progressText'
import ProgressView from './ProgressView.vue'
import { computed, ref, watch } from 'vue'
import { create } from '@bufbuild/protobuf'
import { queryContent } from '../core/content'
import { RouterLink } from 'vue-router'
import { ContentQuerySchema, ContentStatus, NameKind, Region } from '../proto/gen/mmk_pb'
import { useCoreStore } from '../stores/core'
import { useSettingsStore } from '../stores/settings'
import { characterText } from './characterText'

const core = useCoreStore()
const { character } = core
const settings = useSettingsStore()
const locale = computed(() => settings.locale)
const text = computed(() => characterText[locale.value])
const region = computed(() => character.region === Region.TW ? text.value.tw
  : character.region === Region.JP ? text.value.jp : text.value.unknown)
const source = computed(() => core.sourceFailed ? text.value.failed
  : character.ended ? text.value.ended
  : core.combatFacts.sourceActive ? text.value.active : text.value.idle)
const current = () => [core.combatFacts.processGeneration, core.combatFacts.sourceGeneration] as const
const area = ref('')
const titles = ref<string[]>([])
// Include the local session and visit even when both return to the same area.
watch([() => current()[0], () => current()[1], () => character.region,
  () => character.guildSession, () => character.position?.zoneGeneration,
  () => character.zoneId, () => character.titleKeys],
([, sourceGeneration, region, , , zone, titleKeys], _, cleanup) => {
  let cancelled = false
  let retry: ReturnType<typeof setTimeout> | undefined
  cleanup(() => {
    cancelled = true
    clearTimeout(retry)
  })
  area.value = ''
  titles.value = []
  if (!character.confirmed || !region || !sourceGeneration) return
  const keys = titleKeys.map(key => ({ kind: NameKind.TITLE, key }))
  if (zone) keys.unshift({ kind: NameKind.ZONE, key: String(zone) })
  if (!keys.length) return
  const query = create(ContentQuerySchema, {
    region, sourceGeneration, body: { case: 'names', value: { keys } },
  })
  async function lookup(delay: number) {
    try {
      const reply = await queryContent(query, current)
      if (cancelled) return
      if (reply.status === ContentStatus.NOT_READY || reply.status === ContentStatus.BUSY) {
        retry = setTimeout(() => void lookup(Math.min(4000, delay * 2)), delay)
        return
      }
      if (reply.status !== ContentStatus.OK || reply.body.case !== 'names' ||
          reply.body.value.items.length !== keys.length) return
      const names = reply.body.value.items.map(item =>
        item.status === ContentStatus.OK ? item.text?.trim() ?? '' : '')
      if (zone) area.value = names.shift() ?? ''
      titles.value = names.filter(Boolean)
    } catch {
      // Unverified labels stay absent. Never display raw lookup keys.
    }
  }
  void lookup(250)
}, { immediate: true })
const party = computed(() => character.partySize === undefined ? text.value.unknown
  : character.partySize === 0 ? text.value.solo : text.value.members(character.partySize))
const clock = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'medium' }))
const updated = computed(() => character.position
  ? new Date(Number(character.position.tsNs / 1_000_000n)) : undefined)
const coordinate = computed(() => new Intl.NumberFormat(locale.value, { useGrouping: false, maximumSignificantDigits: 9 }))
const attributes = computed(() => {
  const p = character.power
  if (!p) return []
  const labels = {
    'zh-TW': ['等級','戰力','生活力','攻擊','防禦','力量','敏捷','智力','意志','幸運','暴擊'],
    ja: ['レベル','戦闘力','生活力','攻撃','防御','力','敏捷','知力','意志','幸運','クリティカル'],
    en: ['Level','Combat score','Life score','Attack','Defence','Strength','Dexterity','Intelligence','Will','Luck','Critical'],
  }[locale.value]
  return [p.level,p.combatScore,p.livingScore,p.attack,p.defence,p.strength,p.dexterity,p.intelligence,p.will,p.luck,p.critical]
    .map((v,i) => ({ label: labels[i], value: v == null || (typeof v === 'number' && !Number.isFinite(v)) ? text.value.unknown : v.toLocaleString(locale.value) }))
})
const inventory = computed(() => {
  const i = character.inventory
  if (!i) return []
  const labels = {
    'zh-TW': ['裝備欄紀錄','背包裝備','倉庫裝備','背包消耗品堆疊','角色倉庫堆疊','帳號倉庫堆疊','金幣'],
    ja: ['装備枠','所持装備','倉庫装備','消耗品スタック','キャラ倉庫','共有倉庫','ゴールド'],
    en: ['Slot entries','Equipment','Stored gear','Consumable stacks','Personal storage stacks','Shared storage stacks','Gold'],
  }[locale.value]
  return [i.equipped,i.equipment,i.stored,i.stacks,i.personalStacks,i.sharedStacks,i.gold]
    .map((v,n) => ({ label: labels[n], value: v.toLocaleString(locale.value) }))
})
</script>

<template>
  <main :lang="locale">
    <article>
      <header>
        <h1><RouterLink to="/" :aria-label="text.home">MMK</RouterLink> ／ {{ text.title }}</h1>
        <RouterLink to="/guild">{{ text.guild(character.guildLines.length) }}</RouterLink>
        <RemoteDevices v-if="remote" :locale="locale" />
        <span>{{ region }} · {{ source }}</span>
      </header>
      <section>
        <b>{{ text.current }}</b>
        <template v-if="core.sourceFailed">
          <h2 role="alert">{{ text.failed }}</h2>
          <p>{{ text.failedReason }}</p>
        </template>
        <template v-else-if="character.confirmed">
          <h2>{{ text.confirmed }}</h2>
          <dl>
            <div><dt>{{ text.area }}</dt><dd>{{ area || text.unknown }}</dd></div>
            <div><dt>{{ text.party }}</dt><dd>{{ party }}</dd></div>
            <div>
              <dt>{{ text.position }}</dt>
              <dd v-if="character.position" class="axes">
                <span>X {{ coordinate.format(character.position.x) }}</span>
                <span>Y {{ coordinate.format(character.position.y) }}</span>
              </dd>
              <dd v-else>{{ text.unknown }}</dd>
            </div>
            <div>
              <dt>{{ text.time }}</dt>
              <dd>
                <time v-if="updated" :datetime="updated.toISOString()">{{ clock.format(updated) }}</time>
                <template v-else>{{ text.unknown }}</template>
              </dd>
            </div>
            <div v-if="titles.length"><dt>{{ text.titles }}</dt><dd>{{ titles.join(' · ') }}</dd></div>
          </dl>
          <PartyMap v-if="character.position" />
          <template v-if="attributes.length">
            <b>{{ locale === 'ja' ? '出現時の能力値' : locale === 'en' ? 'Stats on appearance' : '出現時素質' }}</b>
            <dl class="attributes">
              <div v-for="item in attributes" :key="item.label"><dt>{{item.label}}</dt><dd>{{item.value}}</dd></div>
            </dl>
          </template>
          <p v-else>{{ text.missing }}</p>
          <ProgressView :work-source-ms="character.workSourceMs" :cycles="character.missionCycles" :mission-source-ms="character.missionSourceMs" :updated-missions="character.updatedMissions" :source-ms="character.sourceMs" :live="character.inventory?.liveCapture && core.combatFacts.sourceActive && !character.ended" v-if="character.inventory?.progress" :progress="character.inventory.progress" />
          <p v-else>{{ progressText[locale].noQuestData }}</p>
          <template v-if="character.inventory">
            <b>{{ locale === 'ja' ? '所持品の記録' : locale === 'en' ? 'Inventory snapshot' : '物品快照' }}</b>
            <dl class="attributes">
              <div v-for="item in inventory" :key="item.label"><dt>{{item.label}}</dt><dd>{{item.value}}</dd></div>
            </dl>
            <p v-if="character.inventoryMs">{{ clock.format(Number(character.inventoryMs)) }}</p>
            <p v-if="character.itemUpdateMs">
              {{ locale === 'ja' ? '装着品・バッグ・倉庫の最終更新' : locale === 'en' ? 'Last equipped item, bag or storage update' : '穿戴、背包或倉庫最後更新' }}
              {{ clock.format(Number(character.itemUpdateMs)) }}
            </p>
            <p v-if="character.walletUpdateMs !== undefined">
              {{ locale === 'ja' ? '通貨の最終更新' : locale === 'en' ? 'Last currency update' : '貨幣最後更新' }}
              {{ clock.format(Number(character.walletUpdateMs)) }}
            </p>
            <InventoryView :updated-items="character.updatedItems" v-if="character.inventory.details" :details="character.inventory.details" />
          </template>
        </template>
        <template v-else>
          <h2>{{ character.ended ? text.unconfirmed : text.waiting }}</h2>
          <p>{{ character.ended ? text.endedReason : text.reason }}</p>
        </template>
      </section>
      <footer v-if="character.confirmed && !character.accountKnown">{{ text.temporary }}</footer>
    </article>
  </main>
</template>

<style scoped>
.attributes { display:grid; grid-template-columns:repeat(auto-fit,minmax(130px,1fr)); gap:8px; }
.attributes > div { display:block; }
main {
  box-sizing: border-box;
  min-height: 100dvh;
  padding: clamp(16px, 5vh, 56px) 4%;
  background: #100f0d;
  color: #f5ead7;
  font: 16px/1.6 "Segoe UI", "Microsoft JhengHei", sans-serif;
  overflow-wrap: anywhere;
}
article {
  max-width: 820px;
  margin: auto;
  background: #1c1915;
  border: 1px solid #514432;
  border-radius: 14px;
}
header, footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 4px 16px;
  flex-wrap: wrap;
  padding: 16px 6%;
  background: #161411;
  font-size: 14px;
  border-radius: 14px 14px 0 0;
}
footer { border-radius: 0 0 14px 14px; color: #ccbeaa }
section { padding: clamp(20px, 5vh, 44px) 6% }
h1, b { font-size: 14px; font-weight: 700; color: #ecc887; letter-spacing: .06em }
a { text-decoration: underline; text-underline-offset: 4px }
h2 { font-size: clamp(21px, 3vw, 25px); font-weight: 700; margin: 4px 0 20px }
dl {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 20px 14px;
  padding: 20px 0;
  border-block: 1px solid #534433;
  margin-bottom: 20px;
}
dt { font-size: 14px }
p, dt { color: #ccbeaa }
dd { margin-top: 4px; font-size: 18px; font-variant-numeric: tabular-nums }
.axes { display: flex; flex-wrap: wrap; column-gap: 1em }
@media (max-width: 520px) {
  dl { grid-template-columns: 1fr; gap: 14px }
}
</style>
