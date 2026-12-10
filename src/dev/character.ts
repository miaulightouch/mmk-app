// A made-up character for the dev server and the e2e tests (src/dev/fixture.ts): its gear's names are not the game's,
// and its keys are of the fixture's names (e2e/fixtures/names.json).
import type { Character, EquipSlot, Gear } from '@/types'

const SLOTS: EquipSlot[] = [
  'weapon',
  'head',
  'top',
  'bottom',
  'gloves',
  'shoes',
  'ring1',
  'ring2',
  'necklace',
  'emblem',
]

/** Names of the sample's gear, by key (`GameNames.equipment`). */
/** The sample character's title (`Character.title`), made up. */
export const SAMPLE_TITLE_NAMES: Record<number, string> = { 100001: '樣本稱號' }

export const SAMPLE_EQUIPMENT_NAMES: Record<number, string> = Object.fromEntries(
  SLOTS.map((s, i) => [900001 + i, `樣本裝備 ${String(i + 1).padStart(2, '0')}`]),
)

/** Icons of the sample's gear (GameNames.equipmentIcons): the weapon's, the dyeable head piece's (dyed) and the dyeable
 * top's (its dye not told). */
export const SAMPLE_EQUIPMENT_ICONS: Record<number, string> = {
  900001: 'sample_weapon',
  900002: 'sample_helmet',
  900003: 'sample_top',
}
/** The sample's item icons drawn in grey for want of a dye (`dye_unknown_icons`). */
export const SAMPLE_DYE_UNKNOWN = ['sample_top']

export function sampleCharacter(): Character {
  const equipment = SLOTS.map((slot, i): Gear => ({
    slot,
    key: 900001 + i,
    enhance: [9, 7, 7, 6, 8, 5, 3, 3, 4, 0][i]!,
    attribute: 1200 - i * 60,
    baseAttribute: 900 - i * 50,
    durability: slot === 'emblem' ? null : 100 - i * 3,
    rune: i < 2,
    sockets: i < 6 ? 2 : 1,
    socketed: i < 4 ? 2 : i < 6 ? 1 : 0,
    amplify: i % 3,
    slotBonus: i * 10,
    enchanted: i % 2 === 0,
    // The head piece dyed red in its first channel.
    dye: slot === 'head' ? 'dyeff0000ff' + '0'.repeat(40) : '',
    // Sockets: the first piece's hold gem 1 and 2, the rest's one gem 1 (or nothing).
    socketKeys: i === 0 ? [900101, 900102] : i < 4 ? [900101, 0] : i < 6 ? [900101] : [],
    runeKey: i < 2 ? 900104 : 0,
    runeEffects: i < 2 ? [{ text: '攻擊力 +4%', kind: 'attack', value: 0.04 }] : [],
    enchantEffects: i % 2 === 0 ? [{ text: '最大生命 +67', kind: 'text', value: 0 }] : [],
    // The gems' own effects and what they rolled.
    socketEffects:
      i === 0
        ? [
            [
              { text: '最大體力 +320', kind: 'text', value: 0 },
              { text: '將#強擊技能的冷卻時間減少 0.65%', kind: 'text', value: 0 },
            ],
            [],
          ]
        : [],
    // The first two pieces' runes can be enhanced further.
    runeEnhance:
      i < 2
        ? {
            points: 61915,
            base: 42067,
            steps: [
              {
                step: [9, 7][i]! + 1,
                success: 0.03,
                points: 90534,
                gold: 386145,
                // The first needs more of item 2 than is held (3), the second no more than is held of item 1 (2).
                materials: [i === 0 ? { key: 2, amount: 5 } : { key: 1, amount: 2 }],
                // The first step can use a catalyst (of which none is held); the second cannot.
                catalyst: i === 0 ? { key: 11, amount: 5 } : null,
              },
            ],
          }
        : null,
  }))
  return {
    // The first sample character's (src/dev/progress.ts), so that its quests and items show.
    id: '81604378624',
    name: '角色甲',
    job: 100005,
    level: 85,
    combatScore: 42367,
    title: 100001,
    zone: 100002,
    bag: { weight: 869.7, capacity: 1230 },
    accountStorage: { weight: 3120.5, capacity: 5000 },
    characterStorage: { weight: null, capacity: 2000 },
    equipment,
    equipmentKnown: true,
  }
}
