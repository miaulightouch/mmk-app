// Made-up daily and weekly missions for the dev server and the e2e tests (src/dev/fixture.ts) (titles are not the game's).
import type { BarterProduct, BarterShop, GameNames, MissionEntry, Progress } from '@/types'

const DAILY = [
  '擊敗怪物',
  '完成副本',
  '使用體力',
  '強化裝備',
  '採集素材',
  '完成委託',
  '參加深淵',
  '製作道具',
  '與夥伴對話',
  '登入遊戲',
]
const WEEKLY = [
  '完成團隊副本',
  '擊敗首領',
  '完成每日任務',
  '提升好感度',
  '參加活動',
  '挑戰塔',
  '完成兼職',
  '收集碎片',
  '交易',
  '探索地區',
  '使用技能',
  '升級',
]

export const SAMPLE_MISSIONS: Record<number, MissionEntry> = Object.fromEntries(
  [
    ...DAILY.map((t, i) => [101 + i, t, 1 + (i % 4) * 2] as const),
    ...WEEKLY.map((t, i) => [201 + i, t, 3 + (i % 3) * 5] as const),
  ].map(([k, t, g]) => [
    k,
    // The last two daily missions and the last weekly one need a membership.
    {
      title: t,
      description: `${t} ${g} 次`,
      goal: g,
      membership: [109, 110, 212].includes(k) ? 1 : 0,
      membershipName: [109, 110, 212].includes(k) ? '會員甲' : '',
      start: 0,
      end: 0,
    },
  ]),
)

/** A queue of `item` from `start`, each work `secs` long, one after another. */
function queue(start: number, secs: number[], item: number | number[] = 3) {
  return secs.map((s, i) => ({ item: Array.isArray(item) ? item[i % item.length]! : item, start, end: (start += s) }))
}

/** Two characters: one heard just now, one last played before the reset. */
export function sampleProgress(now = Date.now() / 1000): Progress {
  const day = 86400
  const reset = Math.ceil((now - 22 * 3600) / day) * day + 22 * 3600
  const week = reset + ((7 - ((Math.floor(reset / day) + 3) % 7)) % 7) * day
  const missions = (keys: number[], f: (i: number) => [number, boolean]) =>
    keys.map((key, i) => {
      const [count, rewarded] = f(i)
      return { key, count, rewarded }
    })
  const goal = (k: number) => SAMPLE_MISSIONS[k]!.goal
  const daily = DAILY.map((_, i) => 101 + i)
  const weekly = WEEKLY.map((_, i) => 201 + i)
  return {
    characters: [
      {
        id: '81604378624',
        name: '角色甲',
        updated: now - 120,
        daily: missions(daily, (i) =>
          i < 4 ? [goal(daily[i]!), true] : i < 6 ? [goal(daily[i]!), false] : [i % 2, false],
        ),
        weekly: missions(weekly, (i) =>
          i < 5 ? [goal(weekly[i]!), true] : [Math.min(i - 4, goal(weekly[i]!)), false],
        ),
        dailyMilestones: [1],
        weeklyMilestones: [],
        dailyReset: reset,
        weeklyReset: week,
        // The account has no membership (told by this character).
        records: {
          updated: now - 120,
          abyssSeasons: [
            { key: 1, cycleStart: week - 7 * day, rewardsTaken: 2 },
            { key: 2, cycleStart: week - 7 * day, rewardsTaken: 0 },
          ],
          abyssDungeons: [],
          raidGroups: [
            { key: 1, extraRewards: 0, extraRewardIncrements: 0 },
            { key: 2, extraRewards: 1, extraRewardIncrements: 0 },
          ],
          raids: [
            { key: 11, clears: 4, rewardsTaken: 1 },
            { key: 12, clears: 2, rewardsTaken: 0 },
            { key: 21, clears: 11, rewardsTaken: 1 },
          ],
          dimension: { availableToday: 8, availableTotal: 14, daily: 0, weekly: 0 },
          memberships: [],
          summonCircleRewards: 7,
          // Two jobs on the board: one taken and due in two hours, one open; one done.
          arbeit: {
            renewed: now - 3600,
            jobs: [
              {
                quest: 1,
                title: '兼職甲',
                status: 'accepted',
                accepted: now - 1800,
                deadline: now + 7200,
                rewarded: false,
                npc: 'NpcA',
                npcIcon: 'npca',
              },
              {
                quest: 2,
                title: '兼職乙',
                status: 'open',
                accepted: 0,
                deadline: 0,
                rewarded: false,
                npc: 'NpcA',
                npcIcon: 'npca',
              },
              {
                quest: 3,
                title: '兼職丙',
                status: 'done',
                accepted: now - 7200,
                deadline: 0,
                rewarded: true,
                npc: 'NpcA',
                npcIcon: 'npca',
              },
            ],
          },
          // As the game's quest log would: two in progress (one with two things to do, one due soon), one not
          // accepted, one done. The titles are made up.
          quests: [
            {
              instance: 11,
              quest: 1101,
              kind: 'main',
              name: 'Main_Test',
              title: '主線任務甲',
              description: '向%npc,NpcA%打聽消息。',
              npc: 'NpcA',
              npcIcon: 'npca',
              status: 'accepted',
              accepted: now - 3600,
              deadline: 0,
              rewarded: false,
              step: 0,
              stepTitle: '第一步',
              objectives: [
                { text: '收集素材', count: 3, goal: 5 },
                { text: '與%npc,NpcA%對話', count: 0, goal: 1 },
              ],
              repeatable: false,
            },
            {
              instance: 12,
              quest: 1102,
              kind: 'side',
              name: 'Side_Test',
              title: '支線任務乙',
              description: '',
              npc: 'NpcA',
              npcIcon: 'npca',
              status: 'accepted',
              accepted: now - 600,
              deadline: now + 3 * 3600,
              rewarded: false,
              step: 0,
              stepTitle: '',
              objectives: [{ text: '擊敗怪物', count: 5, goal: 5 }],
              repeatable: true,
            },
            {
              instance: 13,
              quest: 1103,
              kind: 'side',
              name: 'Side_Open',
              title: '支線任務丙',
              description: '聽%npc,NpcA%的故事',
              npc: 'NpcA',
              npcIcon: 'npca',
              status: 'open',
              accepted: 0,
              deadline: 0,
              rewarded: false,
              step: -1,
              stepTitle: '',
              objectives: [],
              repeatable: false,
            },
            {
              instance: 14,
              quest: 1104,
              kind: 'subMain',
              name: 'SubMain_Done',
              title: '每週目標丁',
              description: '',
              npc: '',
              status: 'done',
              accepted: now - day,
              deadline: 0,
              rewarded: true,
              step: 2147483647,
              stepTitle: '',
              objectives: [],
              repeatable: false,
              npcIcon: '',
            },
          ],
          // 2 of the paid-in item 1 (one in the bag, one in the account storage), 3 of item 2.
          inventory: {
            items: [
              { key: 1, bag: 1, accountStorage: 1, characterStorage: 0 },
              { key: 2, bag: 3, accountStorage: 0, characterStorage: 0 },
              // One the client has no picture of (the fixture's icon route answers it 404).
              { key: 3, bag: 2, accountStorage: 0, characterStorage: 0 },
            ],
            wallet: [{ money: 99, amount: 12345 }],
            socketables: [
              { key: 900101, count: 3, effects: [] },
              { key: 900102, count: 1, effects: [] },
              { key: 900103, count: 2, effects: [] },
            ],
            equipment: [],
          },
          // Product 1002 was bought once this week (twice: its limit), 2001 once today; 3001 was last week.
          barter: [
            { product: 1002, lastBuy: week - 3 * day, count: 2 },
            { product: 2001, lastBuy: reset - 3600, count: 1 },
            { product: 1003, lastBuy: week - 9 * day, count: 1 },
          ],
          // Metal: one done, one half made, one waiting. Leather: the shape of a recorded queue (six works of these lengths,
          // started 90,667 s ago), so its fourth work is at 45% and turns 46% some 220 s later, as the game showed it;
          // the items are made up. The rest idle.
          altering: {
            queues: [
              {
                facility: 'metal',
                works: [
                  { item: 1, start: now - 7200, end: now - 3600 },
                  { item: 2, start: now - 3600, end: now + 3600 },
                  { item: 2, start: now + 3600, end: now + 10800 },
                ],
              },
              // Wood: the most a queue holds (7, at level 6), one waiting work of the longest time shown.
              {
                facility: 'wood',
                works: queue(now - 1000, [3_600, 39_233, 1_800, 1_800, 1_800, 1_800, 1_800], 4),
              },
              { facility: 'cloth', works: [] },
              {
                facility: 'leather',
                works: queue(now - 90_667, [28_800, 28_800, 22_800, 22_800, 22_800, 3_900], [3, 5, 6, 3, 7, 4]),
              },
              { facility: 'medicine', works: [] },
              { facility: 'food', works: [] },
            ],
          },
        },
      },
      {
        id: '81604378625',
        name: '小號',
        updated: now - 2 * day,
        daily: missions(daily, (i) => [goal(daily[i]!), true]),
        weekly: missions(weekly, (i) => [i, false]),
        dailyMilestones: [1, 2, 3],
        weeklyMilestones: [1],
        dailyReset: reset - 2 * day,
        weeklyReset: week,
        records: null,
      },
    ],
  }
}

/** Made-up names for the records above. */
/** Gems and a rune of the sample (`GameNames.socketables`): a damage gem, a better one, and one that is words only. The
 * first gem and the rune have pictures, the others none. */
export const SAMPLE_SOCKETABLES: GameNames['socketables'] = {
  900101: {
    name: '樣本寶石甲',
    icon: 'sample_gem',
    rune: false,
    rarity: 'unknown',
    effects: [{ text: '傷害 +2%', kind: 'damage', value: 0.02 }],
  },
  900102: {
    name: '樣本寶石乙',
    icon: '',
    rune: false,
    rarity: 'unknown',
    effects: [{ text: '傷害 +5%', kind: 'damage', value: 0.05 }],
  },
  900103: {
    name: '樣本寶石丙',
    icon: '',
    rune: false,
    rarity: 'unknown',
    effects: [
      { text: '暴擊率 +10%', kind: 'critRate', value: 0.1 },
      { text: '冷卻時間 −3%', kind: 'text', value: 0 },
    ],
  },
  900104: {
    name: '樣本符文',
    icon: 'sample_rune',
    rune: true,
    rarity: 'unknown',
    effects: [{ text: '攻擊力 +4%', kind: 'attack', value: 0.04 }],
  },
}

export const SAMPLE_RECORD_NAMES = {
  abyssSeasons: { 1: '深淵賽季甲', 2: '深淵賽季乙' },
  raidGroups: { 1: { name: '團隊首領甲', maxRewards: 1 }, 2: { name: '團隊首領乙', maxRewards: 1 } },
  raids: {
    11: { group: 1, difficulty: '普通' },
    12: { group: 1, difficulty: '難度乙' },
    21: { group: 2, difficulty: '普通' },
  },
  npcs: { NpcA: '商人甲' },
  // The black holes' picture (`GameNames.dimensionHoleIcon`); the summoning barrier's left out, to show a tile with none.
  dimensionHoleIcon: 'sample_hole',
  // The sample character's job's picture (src/dev/character.ts).
  jobIcons: { 100005: 'sample_job' },
  arbeitRenewMinutes: 720,
  // Side_Test is a guide quest, Side_Open a repeating one (by the client's side quest category); the others are not side quests.
  questCategories: { Side_Test: 'Guide', Side_Open: 'Repeat' },
  uiTerms: {},
  arbeits: {
    1: { title: '兼職甲', npc: '', place: '村莊', kind: 'basic', difficulty: 'easy', reward: '' },
    2: { title: '兼職乙', npc: '', place: '城市', kind: 'basic', difficulty: 'hard', reward: '' },
    3: { title: '兼職丙', npc: '', place: '村莊', kind: 'special', difficulty: 'normal', reward: '' },
  },
  alteringItems: {
    1: { name: '錠塊甲', icon: '' },
    2: { name: '錠塊乙', icon: '' },
    3: { name: '皮革甲', icon: '' },
    4: { name: '木板甲', icon: '' },
    // Longer ones, to see names share two lines on a phone: six and seven characters, and one past two lines.
    5: { name: '特級皮革甲+', icon: '' },
    6: { name: '稀有合成孢子乙', icon: '' },
    7: { name: '特級精煉礦石合金甲乙丙', icon: '' },
  },
  // The altering facilities' icons as the game names them (the leather one's is …_cloth, the cloth one's
  // …_fabric); food's left out, to show a facility with none.
  alteringFacilityIcons: {
    metal: 'facility_altering_metal',
    wood: 'facility_altering_wood',
    cloth: 'facility_altering_fabric',
    leather: 'facility_altering_cloth',
    medicine: 'facility_altering_herb',
  },
  // The character page's items and wallet: one plain icon, one dyeable drawn in grey (its dye not told), one missing.
  items: {
    1: { name: '錠塊甲', icon: 'sample_ingot', rune: false, rarity: 'rare' },
    2: { name: '錠塊乙', icon: 'sample_top', rune: false, rarity: 'epic' },
    3: { name: '無圖道具', icon: 'sample_missing', rune: false, rarity: 'unknown' },
    // What the made ones below are made of.
    4: { name: '米', icon: '', rune: false, rarity: 'unknown' },
    11: { name: '合金粉', icon: '', rune: false, rarity: 'unknown' },
    12: { name: '木炭', icon: '', rune: false, rarity: 'unknown' },
    13: { name: '鐵礦石', icon: '', rune: false, rarity: 'unknown' },
    14: { name: '銅礦石', icon: '', rune: false, rarity: 'unknown' },
  },
  // How the paid-in items are made: item 1 of alloy powder (made of ore) and charcoal; items 2 and 4 either of ore alone or of
  // charcoal and copper ore (the second takes fewer base materials, so it is the one to start with); 4 of ore or of copper ore.
  recipes: {
    1: [
      {
        ingredients: [
          { key: 11, amount: 2 },
          { key: 12, amount: 1 },
        ],
        amount: 1,
        facility: 0,
        start: 0,
      },
    ],
    11: [{ ingredients: [{ key: 13, amount: 3 }], amount: 2, facility: 0, start: 0 }],
    2: [
      { ingredients: [{ key: 13, amount: 5 }], amount: 1, facility: 0, start: 0 },
      {
        ingredients: [
          { key: 12, amount: 1 },
          { key: 14, amount: 1 },
        ],
        amount: 1,
        facility: 0,
        start: 0,
      },
    ],
    4: [
      { ingredients: [{ key: 13, amount: 1 }], amount: 5, facility: 0, start: 0 },
      { ingredients: [{ key: 14, amount: 3 }], amount: 5, facility: 0, start: 0 },
    ],
  },
  moneys: { 99: { name: '代幣甲', icon: 'sample_coin', rune: false, rarity: 'unknown' } },
  socketables: SAMPLE_SOCKETABLES,
}

/** Made-up barter shops: two with weekly stock, one daily; one product of each kind of limit. */
type RawShop = Omit<BarterShop, 'key' | 'region' | 'regionKey' | 'npcIcon' | 'products'> & {
  products: Omit<BarterProduct, 'itemIcon' | 'priceIcon' | 'priceKey' | 'priceMoney'>[]
}
const SAMPLE_RAW: RawShop[] = [
  {
    npc: '商人甲',
    name: '甲的雜貨店',
    cycle: 'weekly',
    products: [
      {
        key: 1001,
        item: '木材',
        amount: 5,
        price: 2,
        priceItem: '湯',
        limit: 2,
        scope: 'character',
        start: 0,
        end: 0,
        conditional: false,
      },
      {
        key: 1002,
        item: '皮革',
        amount: 1,
        price: 1,
        priceItem: '湯',
        limit: 2,
        scope: 'character',
        start: 0,
        end: 0,
        conditional: false,
      },
      {
        key: 1003,
        item: '鐵錠',
        amount: 10,
        price: 3,
        priceItem: '飯',
        limit: 1,
        scope: 'account',
        start: 0,
        end: 0,
        conditional: true,
      },
      {
        key: 1004,
        item: '舊貨',
        amount: 1,
        price: 1,
        priceItem: '飯',
        limit: 1,
        scope: 'account',
        start: 0,
        end: 1,
        conditional: false,
      },
    ],
  },
  {
    npc: '商人乙',
    name: '乙的武器店',
    cycle: 'weekly',
    products: [
      {
        key: 1101,
        item: '',
        amount: 7,
        price: 7,
        priceItem: '石',
        limit: 5,
        scope: 'account',
        start: 0,
        end: 0,
        conditional: false,
      },
    ],
  },
  {
    npc: '商人丙',
    name: '丙的食堂',
    cycle: 'daily',
    products: [
      {
        key: 2001,
        item: '麵粉',
        amount: 10,
        price: 30,
        priceItem: '米',
        limit: 1,
        scope: 'character',
        start: 0,
        end: 0,
        conditional: false,
      },
      {
        key: 2002,
        item: '糖',
        amount: 3,
        price: 5,
        priceItem: '米',
        limit: 3,
        scope: 'character',
        start: 0,
        end: 0,
        conditional: false,
      },
    ],
  },
]
/** The keys of what the made-up products are paid in. */
const PAID: Record<string, number> = { 湯: 1, 飯: 2, 石: 3, 米: 4 }

export const SAMPLE_BARTER_SHOPS: BarterShop[] = SAMPLE_RAW.map((x, i) => ({
  ...x,
  key: 900 + i,
  region: i < 2 ? '地區甲' : '',
  regionKey: i < 2 ? 'a' : '',
  npcIcon: '',
  products: x.products.map((p) => ({
    ...p,
    itemIcon: '',
    priceIcon: '',
    priceKey: PAID[p.priceItem] ?? 0,
    priceMoney: 0,
  })),
}))

/** The moment the fake backend's `progress_now` is made at (src/dev/progress-now.json): moved to now when served. */
export const RULES_AT = 1_800_000_000

/** What the game's rules (src-tauri/src/rules.rs) take of the samples: the progress at `RULES_AT` and the names the
 * fake backend's `game_names` gives them. Kept as src/dev/rules-input.json (`npm run fixture:rules`). */
/** `?sameName`: the characters share the first one's name and records (they are told apart by their keys). */
export function withSameName(p: Progress): Progress {
  const first = p.characters[0]!
  return {
    ...p,
    characters: p.characters.map((c) => ({ ...c, name: first.name, records: c.records ?? first.records })),
  }
}

/** The fake backend's progress samples, by name: the plain one and each variant a page can be opened with. */
export type SampleKind = 'plain' | 'sameName'

export function rulesInput() {
  const plain = sampleProgress(RULES_AT)
  const progress: Record<SampleKind, Progress> = { plain, sameName: withSameName(plain) }
  return {
    at: RULES_AT,
    progress,
    names: {
      missions: SAMPLE_MISSIONS,
      barterShops: SAMPLE_BARTER_SHOPS,
      npcs: SAMPLE_RECORD_NAMES.npcs,
      questCategories: SAMPLE_RECORD_NAMES.questCategories,
      arbeits: SAMPLE_RECORD_NAMES.arbeits as GameNames['arbeits'],
      arbeitRenewMinutes: SAMPLE_RECORD_NAMES.arbeitRenewMinutes,
    } satisfies Pick<
      GameNames,
      'missions' | 'barterShops' | 'npcs' | 'questCategories' | 'arbeits' | 'arbeitRenewMinutes'
    >,
  }
}
