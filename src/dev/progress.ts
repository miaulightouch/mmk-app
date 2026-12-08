// Made-up daily and weekly missions for the dev server and the e2e tests (src/dev/fixture.ts) (titles are not the game's).
import type { BarterProduct, BarterShop, MissionInfo, Progress } from '@/types'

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

export const SAMPLE_MISSIONS: Record<number, MissionInfo> = Object.fromEntries(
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

/** A queue of item 3 from `start`, each work `secs` long, one after another. */
function queue(start: number, secs: number[]) {
  return secs.map((s) => ({ item: 3, start, end: (start += s) }))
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
          arbeit: null,
          // 2 of the paid-in item 1 (one in the bag, one in the account storage), 3 of item 2.
          inventory: {
            items: [
              { key: 1, bag: 1, accountStorage: 1, characterStorage: 0 },
              { key: 2, bag: 3, accountStorage: 0, characterStorage: 0 },
            ],
            wallet: [],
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
              { facility: 'wood', works: [] },
              { facility: 'cloth', works: [] },
              { facility: 'leather', works: queue(now - 90_667, [28_800, 28_800, 22_800, 22_800, 22_800, 3_900]) },
              { facility: 'medicine', works: [] },
              { facility: 'food', works: [] },
            ],
          },
        },
      },
      {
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
export const SAMPLE_RECORD_NAMES = {
  abyssSeasons: { 1: '深淵賽季甲', 2: '深淵賽季乙' },
  raidGroups: { 1: { name: '團隊首領甲', maxRewards: 1 }, 2: { name: '團隊首領乙', maxRewards: 1 } },
  raids: {
    11: { group: 1, difficulty: '普通' },
    12: { group: 1, difficulty: '難度乙' },
    21: { group: 2, difficulty: '普通' },
  },
  alteringItems: {
    1: { name: '錠塊甲', icon: '' },
    2: { name: '錠塊乙', icon: '' },
    3: { name: '皮革甲', icon: '' },
  },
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
  products: x.products.map((p) => ({ ...p, itemIcon: '', priceIcon: '', priceKey: PAID[p.priceItem] ?? 0, priceMoney: 0 })),
}))
