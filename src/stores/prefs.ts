// Display preferences. The app keeps the shared ones (in its config), so other devices show the same;
// each device also remembers them, to start with them before the app answers.
import { defineStore } from 'pinia'
import { watch } from 'vue'
import { api, readOnly } from '@/lib/backend'
import { units } from '@/lib/format'
import { lang } from '@/lib/i18n'
import { usePersisted } from '@/lib/persisted'
import { MIN_SMOOTH } from '@/lib/series'
import { DEFAULT_PREFS, type Prefs } from '@/types'

/** Our own characters marked by hand; the oldest go past this many. */
const MAX_SELF = 8

export const usePrefsStore = defineStore('prefs', () => {
  const showPets = usePersisted('mmk.showPets', DEFAULT_PREFS.showPets)
  /** Chart line averaging window, seconds; at least MIN_SMOOTH. */
  const smoothSecs = usePersisted('mmk.smoothSecs', DEFAULT_PREFS.smoothSecs)
  if (!(smoothSecs.value >= MIN_SMOOTH)) smoothSecs.value = DEFAULT_PREFS.smoothSecs
  /** Names marked as our own characters by hand (in addition to the one detected). */
  const selfNames = usePersisted<string[]>('mmk.selfNames', [...DEFAULT_PREFS.selfNames])
  // Empty until chosen: then the language's (萬／億 in 正體中文 and 日本語, K／M／B in English).
  const storedUnits = usePersisted<string>('mmk.units', '')
  const byLanguage = () => (lang.value === 'en' ? 'en' : 'cjk')
  const chosen = () => storedUnits.value === 'en' || storedUnits.value === 'cjk'
  units.value = chosen() ? (storedUnits.value as 'en' | 'cjk') : byLanguage()
  watch(lang, () => {
    if (!chosen()) units.value = byLanguage()
  })

  /** Fight analysis: pets in their owner's row; rows under 1% left out of a long list. */
  const foldPets = usePersisted('mmk.foldPets', DEFAULT_PREFS.foldPets)
  const hideSmall = usePersisted('mmk.hideSmall', DEFAULT_PREFS.hideSmall)
  /** Daily and weekly missions: those needing a membership the account lacks left out. */
  const hideMembershipMissions = usePersisted('mmk.hideMembershipMissions', DEFAULT_PREFS.hideMembershipMissions)
  /** The character page: wallet moneys not shown (a money not listed is shown). */
  const hiddenMoneys = usePersisted<number[]>('mmk.hiddenMoneys', [...DEFAULT_PREFS.hiddenMoneys])

  /** This device only: summary cards for our own character instead of our whole side. */
  const personal = usePersisted('mmk.personalCards', false)

  const prefs = (): Prefs => ({
    showPets: showPets.value,
    smoothSecs: smoothSecs.value,
    units: units.value,
    selfNames: selfNames.value,
    foldPets: foldPets.value,
    hideSmall: hideSmall.value,
    hideMembershipMissions: hideMembershipMissions.value,
    hiddenMoneys: hiddenMoneys.value,
  })
  function applyPrefs(p: Prefs) {
    showPets.value = p.showPets
    smoothSecs.value = Math.max(MIN_SMOOTH, p.smoothSecs)
    selfNames.value = p.selfNames
    foldPets.value = p.foldPets
    hideSmall.value = p.hideSmall
    hideMembershipMissions.value = p.hideMembershipMissions
    hiddenMoneys.value = p.hiddenMoneys
    // A change of units is a choice; carrying the language's own along is not.
    const next = p.units === 'en' ? 'en' : 'cjk'
    if (chosen() || next !== units.value) storedUnits.value = next
    units.value = next
  }
  /** Change some preferences; a viewer's changes stay on that device. */
  async function setPrefs(p: Partial<Prefs>) {
    applyPrefs({ ...prefs(), ...p })
    if (!readOnly()) await api.setPrefs(prefs())
  }

  /** Mark or unmark a character as our own. */
  function toggleSelf(name: string | null) {
    if (!name) return
    const s = new Set(selfNames.value)
    if (s.has(name)) s.delete(name)
    else s.add(name)
    void setPrefs({ selfNames: [...s].slice(-MAX_SELF) })
  }

  return {
    showPets,
    smoothSecs,
    selfNames,
    foldPets,
    hideSmall,
    hideMembershipMissions,
    hiddenMoneys,
    units,
    personal,
    prefs,
    applyPrefs,
    setPrefs,
    toggleSelf,
  }
})
