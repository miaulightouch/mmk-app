// Display names and icons of skills, monsters, jobs and so on, read by the app from the game client.
import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import { api, iconUrl, useIconsVersion } from '@/lib/backend'
import { effectIcon as iconOfEffect } from '@/lib/effectIcon'
import { setGameTerms } from '@/lib/gameTerms'
import { t } from '@/lib/i18n'
import { EXTRA_SKILL, type ActorView, type GameNames, type Standing } from '@/types'

const EMPTY: GameNames = {
  skills: {},
  monsters: {},
  jobs: {},
  companions: {},
  pets: {},
  zones: {},
  slots: {},
  skillIcons: {},
  jobIcons: {},
  buffs: {},
  hiddenBuffs: [],
  missions: {},
  abyssSeasons: {},
  raidGroups: {},
  raids: {},
  abyssGroups: {},
  abyssDungeons: {},
  abyssSchedules: [],
  raidSchedules: [],
  dimensionHole: null,
  abyssDifficulties: {},
  dimensionHoleIcon: '',
  summonCircleIcon: '',
  arbeits: {},
  arbeitRenewMinutes: 0,
  npcs: {},
  placeSpots: {},
  barterShops: [],
  equipment: {},
  equipmentIcons: {},
  items: {},
  moneys: {},
  socketables: {},
  summonCircleMaxRewards: 0,
  iconsVersion: '',
  buffIcons: {},
  runeIcons: {},
  alteringItems: {},
  alteringFacilities: {},
  alteringFacilityIcons: {},
  questCategories: {},
  uiTerms: {},
  recipes: {},
  unreadStartRows: {},
}

/** How long an icon that did not load waits to be asked for again, the first time; then twice as long each time. */
export const ICON_RETRY_MS = 30_000
export const ICON_RETRY_MAX_MS = 30 * 60_000

export const useNamesStore = defineStore('names', () => {
  const names = shallowRef<GameNames>(EMPTY)
  /** The app has the icons ready to serve. */
  const iconsReady = ref(false)
  /** Item icons drawn in grey with no dye though dyeable (their colours are not known), by icon name. */
  const dyeUnknown = shallowRef(new Set<string>())

  /** Icon URLs that did not load, kept from being asked for on every tile and page (`IconOrSlot`), but not for good:
   * the client may have none, or the network may have dropped for a moment. One is asked for again after a wait that
   * doubles with each failure in a row (ICON_RETRY_MS, up to ICON_RETRY_MAX_MS); one that loads starts over. */
  const brokenIcons = shallowRef(new Set<string>())
  /** Failures in a row, by icon URL. */
  const iconMisses = new Map<string, number>()
  const iconBroken = (url: string) => {
    // Several tiles with the same icon fail together: one failure.
    if (brokenIcons.value.has(url)) return
    const misses = (iconMisses.get(url) ?? 0) + 1
    iconMisses.set(url, misses)
    brokenIcons.value = new Set(brokenIcons.value).add(url)
    setTimeout(
      () => {
        const left = new Set(brokenIcons.value)
        left.delete(url)
        brokenIcons.value = left
      },
      Math.min(ICON_RETRY_MS * 2 ** (misses - 1), ICON_RETRY_MAX_MS),
    )
  }
  const iconLoaded = (url: string) => iconMisses.delete(url)
  /** `url` is an icon to show: given, and not one that failed and waits to be asked for again. */
  const iconShown = (url: string | null | undefined): url is string => !!url && !brokenIcons.value.has(url)

  /** Which item icons have unknown colours: asked once the icons are ready. */
  async function loadDyeUnknown() {
    dyeUnknown.value = new Set(await api.dyeUnknownIcons())
  }

  /** How many times the game's names were read (the places seen, `loadSpots`, do not count). */
  const loads = ref(0)

  async function load() {
    const n = await api.gameNames()
    loads.value++
    useIconsVersion(n?.iconsVersion ?? '')
    names.value = { ...EMPTY, ...n }
    setGameTerms(names.value.uiTerms)
  }

  /** Where we stand in the zone (told once it moved). */
  const standing = ref<Standing | null>(null)

  /** The places the core ships with and those the app has seen since, and where we stand (asked for again). */
  async function loadSpots() {
    const book = await api.placeSpots()
    if (!book) return
    standing.value = book.at
    names.value = { ...names.value, placeSpots: book.spots }
  }

  const monsterName = (key: number | null | undefined) =>
    key != null ? names.value.monsters[key] || undefined : undefined
  const companionName = (key: number | null) => (key != null ? names.value.companions[key] || undefined : undefined)
  const petName = (a: ActorView) => (a.pet ? names.value.pets[a.pet[0]] || undefined : undefined)
  /** Anyone in a fight: by its name, its companion's, pet's or monster's, else its id with the word for one. */
  const actorName = (a: ActorView) =>
    a.name || companionName(a.companion) || petName(a) || monsterName(a.npc) || t('common.actorLabel', { id: a.id })
  /** A target hit (`ActorView.targets`): its monster's name, else its id with the word for one. */
  const targetName = (id: number, kind: number | null | undefined) =>
    monsterName(kind) || t('common.actorLabel', { id })
  const zoneName = (key: number | null | undefined) => (key != null ? names.value.zones[key] || undefined : undefined)
  const skillName = (id: number) =>
    id === 0 ? t('common.dotOrOther') : id === EXTRA_SKILL ? t('common.extraDamage') : names.value.skills[id] || t('common.skillId', { id })
  const jobName = (a: ActorView) =>
    a.job != null ? names.value.jobs[a.job] || undefined : a.companion != null ? t('common.npc') : a.pet ? t('common.pet') : undefined
  const buffName = (key: number) => names.value.buffs[key] || t('common.effectLabel', { key })
  /** Status effects whose icon the game hides, as a set (shown without one). */
  const hiddenBuffs = computed(() => new Set(names.value.hiddenBuffs))
  const skillSlot = (id: number) => names.value.slots[id]
  const skillIcon = (id: number) => {
    const n = iconsReady.value ? names.value.skillIcons[id] : undefined
    return n ? iconUrl('skill', n) : undefined
  }
  /** A status effect's icon: a rune's own for the effects a rune puts on, else the one the game shows it with; none
   * for one whose icon the game hides. */
  const effectIcon = (key: number) => {
    const i = iconsReady.value ? iconOfEffect(names.value, key, hiddenBuffs.value) : null
    return i ? iconUrl(i.kind, i.name) : undefined
  }
  /** A piece of gear: as the game names it, else its key with the word for one. */
  const gearName = (key: number) => names.value.equipment[key] || t('character.equipment', { key })
  /** An item's, rune's or money's icon, by its label (`ItemLabel`, `Socketable`, `HeldItem`, `HeldMoney`). */
  const itemIcon = (x: { icon: string; rune: boolean } | null | undefined) =>
    iconsReady.value && x?.icon ? iconUrl(x.rune ? 'rune' : 'item', x.icon) : undefined
  const jobIcon = (a: ActorView) => {
    const n = iconsReady.value && a.job != null ? names.value.jobIcons[a.job] : undefined
    return n ? iconUrl('job', n) : undefined
  }

  return {
    names,
    iconsReady,
    brokenIcons,
    iconBroken,
    iconLoaded,
    iconShown,
    gearName,
    itemIcon,
    dyeUnknown,
    loadDyeUnknown,
    load,
    loads,
    loadSpots,
    standing,
    monsterName,
    actorName,
    targetName,
    zoneName,
    skillName,
    jobName,
    buffName,
    hiddenBuffs,
    skillSlot,
    skillIcon,
    effectIcon,
    jobIcon,
  }
})
