// Made-up daily and weekly missions for the dev server and the e2e tests (src/dev/fixture.ts) (titles are not the game's).
import type { MissionInfo, Progress } from '@/types'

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
    },
  ]),
)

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
}
