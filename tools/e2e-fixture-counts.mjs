// Fills the hit-kind counts (powerful, rapid, double; per actor and per skill) of e2e/fixtures/<id>.json from the
// tags of the fight's own hit logs: at each frame, the hits up to that moment (hit.t <= frame.at) of that source.
// Actors without a hit log (only a few players of a big fight have one) keep 0, so only a fight whose every
// player has a log (3, 123, 200) has true rates. Run: node tools/e2e-fixture-counts.mjs
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'

const dir = new URL('../e2e/fixtures/', import.meta.url)
const KINDS = { powerful: 'powerful', rapid: 'rapid', double: 'doubleHit' }
for (const file of readdirSync(dir).filter((f) => /^\d+\.json$/.test(f))) {
  const fx = JSON.parse(readFileSync(new URL(file, dir), 'utf8'))
  const hits = fx.hits.flatMap((h) => h.log.hits)
  const bySrc = new Map()
  for (const h of hits) (bySrc.get(h.src) ?? bySrc.set(h.src, []).get(h.src)).push(h)
  for (const fr of fx.frames)
    for (const a of fr.view.actors) {
      const mine = (bySrc.get(a.id) ?? []).filter((h) => h.t <= fr.at)
      for (const [k, tag] of Object.entries(KINDS)) a[k] = mine.filter((h) => h.tags.includes(tag)).length
      for (const s of a.skills)
        for (const [k, tag] of Object.entries(KINDS))
          s[k] = mine.filter((h) => h.skill === s.id && h.tags.includes(tag)).length
    }
  writeFileSync(new URL(file, dir), JSON.stringify(fx))
  console.log(file, 'ok')
}
