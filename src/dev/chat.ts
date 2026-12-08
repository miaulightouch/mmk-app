// Made-up guild chat for the stand-in backend (names and words are invented): `lines` oldest first.
import type { ChatGuilds, ChatLine, ChatPage, ChatQuery } from '@/types'

const NAMES = ['小星', '阿木', '月影', 'Rin', '甲乙丙']
const WORDS = ['早安', '今天有人打深淵嗎', '等我一下', 'XD', '我可以+嗎?', '收到', '晚上好', '剛剛那隻好硬', '再來一場', '掉線了抱歉']

/** `n` lines ending at `end` (ms), about a minute and a half apart, numbered upward from 1000. */
export function sampleChat(n: number, end = Date.UTC(2026, 11, 8, 12, 0)): ChatLine[] {
  const out: ChatLine[] = []
  let t = end - n * 90_000
  for (let i = 0; i < n; i++) {
    // The same sender often says a few in a row.
    const who = NAMES[Math.floor(i / 3 + (i % 7 === 0 ? 1 : 0)) % NAMES.length]!
    t += 30_000 + ((i * 7919) % 120_000)
    out.push({ id: String(1000 + i), timeMs: t, sender: who, text: `${WORDS[(i * 3) % WORDS.length]!} ${i}` })
  }
  return out
}

/** What the backend answers (src-tauri/src/chat.rs): the newest lines that match, older than `before`. */
export function queryChat(all: ChatLine[], q: ChatQuery, guild = '1'): ChatPage {
  const limit = Math.min(Math.max(q.limit ?? 200, 1), 1000)
  const end = q.before === null ? all.length : Math.max(all.findIndex((l) => l.id === q.before), 0)
  const needle = (q.search ?? '').trim().toLowerCase()
  const hit = (l: ChatLine) =>
    (q.fromMs === null || l.timeMs >= q.fromMs) &&
    (q.toMs === null || l.timeMs < q.toMs) &&
    (!needle || l.sender.toLowerCase().includes(needle) || l.text.toLowerCase().includes(needle))
  const matched = all.slice(0, end).filter(hit)
  return { guild, lines: matched.slice(-limit), more: matched.length > limit, total: all.length }
}

/** Made-up guilds kept: two in the Taiwan service (one with no name known), one in the Japan service. */
export function sampleGuilds(end = Date.UTC(2026, 11, 8, 12, 0)): ChatGuilds {
  return {
    regions: [
      {
        region: 'tw',
        guilds: [
          { id: '1', name: '星月公會', lines: 450, lastMs: end },
          { id: '2', name: '', lines: 40, lastMs: end - 86_400_000 },
          { id: '0', name: '', lines: 12, lastMs: end - 5 * 86_400_000 },
        ],
      },
      { region: 'jp', guilds: [{ id: '3', name: 'ツキノワ', lines: 40, lastMs: end - 3_600_000 }] },
    ],
  }
}
