// The hits our own character dealt in the last few saved fights (the player's and their pets'), for working out what
// a change of gear would have done to them. Read when asked, once per set of fights.
import { api } from '@/lib/backend'
import type { HitView } from '@/types'
import { report } from '@/lib/report'

/** How many of the latest saved fights are read. */
export const RECENT_FIGHTS = 10

export async function recentOwnHits(limit = RECENT_FIGHTS): Promise<{ hits: HitView[]; fights: number }> {
  const saved = (await api.fights())
    .filter((f) => !f.current && f.hits > 0)
    .sort((a, b) => b.start - a.start)
    .slice(0, limit)
  const hits: HitView[] = []
  let fights = 0
  for (const f of saved) {
    try {
      const view = await api.fight(f.id)
      const me = view?.actors.find((a) => a.kind === 'self')
      if (!me) continue
      const who = [me.id, ...view!.actors.filter((a) => a.pet?.[1] === me.id).map((a) => a.id)]
      const log = await api.fightHits(f.id, who)
      hits.push(...log.hits.filter((h) => who.includes(h.src)))
      fights++
    } catch (e) {
      // A fight whose record cannot be read (gone, or broken): left out, and said.
      report(`recentOwnHits ${f.id}`)(e)
    }
  }
  return { hits, fights }
}
