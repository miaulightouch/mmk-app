import { describe, expect, it } from 'vitest'
import { arbeitBoard, shownTitle } from '@/lib/arbeit'
import type { ArbeitJobState, Records } from '@/types'

const job = (quest: number, status: ArbeitJobState['status'], npc = ''): ArbeitJobState => ({
  quest,
  title: `工作${quest}`,
  status,
  accepted: 0,
  deadline: 0,
  rewarded: status === 'done',
  npc,
  npcIcon: npc.toLowerCase(),
})

const records = (jobs: ArbeitJobState[], renewed: number) => ({ arbeit: { jobs, renewed } }) as unknown as Records

const names = {
  arbeits: {
    1: {
      title: '甲$Item,X$乙',
      npc: '',
      place: '某地',
      kind: 'basic' as const,
      difficulty: 'easy' as const,
      reward: '',
    },
    2: { title: '丙', npc: '丁', place: '某處', kind: 'special' as const, difficulty: 'hard' as const, reward: '' },
  },
  arbeitRenewMinutes: 720,
  npcs: { Someone: '某人' },
}

describe('arbeitBoard', () => {
  it('names the jobs, taken ones first, done ones last, and when the board is renewed', () => {
    const b = arbeitBoard(records([job(2, 'done'), job(1, 'open', 'Someone'), job(3, 'accepted')], 1000), names, 2000)!
    expect(b.rows.map((r) => [r.quest, r.title, r.npc, r.status])).toEqual([
      [3, '工作3', '', 'accepted'],
      [1, '甲…乙', '某人', 'open'],
      [2, '丙', '丁', 'done'],
    ])
    expect([b.done, b.next, b.stale]).toEqual([1, 1000 + 720 * 60, false])
  })

  it('is of the board before once past its renewal, and absent until told', () => {
    expect(arbeitBoard(records([], 1000), names, 1000 + 720 * 60)!.stale).toBe(true)
    expect(arbeitBoard({ arbeit: null } as unknown as Records, names, 0)).toBeNull()
  })

  it('leaves the game’s markers out of a title', () => {
    expect(shownTitle('偵察$gate, Town_Gate$某門')).toBe('偵察…某門')
    expect(shownTitle('$npc,Bird$的一餐', { Bird: '小鳥' })).toBe('小鳥的一餐')
    expect(shownTitle('$npc, Cat$的一餐', { Cat_Black: '黑貓' })).toBe('黑貓的一餐')
    expect(shownTitle('$npc,Dog$的一餐', {})).toBe('…的一餐')
  })
})

describe('titleGate', () => {
  it('reads the moon gate a scouting job names', async () => {
    const { titleGate } = await import('@/lib/arbeit')
    expect(titleGate('偵察$moongate, Gairech_MoonGate_SW$月之門')).toBe('Gairech_MoonGate_SW')
    expect(titleGate('偵察$npc,Duncan$')).toBeUndefined()
  })
})
