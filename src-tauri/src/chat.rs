//! The guild channels' lines, as heard while MMK ran, kept between runs: one file for each guild of each game
//! service (`<data>/<service>/guild-chat/<guild id>.jsonl`, a line of JSON each; the guild's name is kept in lines
//! of its own, the last one counting). Lines told without a guild (guild id 0) are kept under 0, until a recording
//! made again tells their guild.
//!
//! A line may be told more than once (a recording played again); its number tells lines apart, and
//! [`ChatBook::event`] keeps each number once.

use mmk_proto::v1::{self, event::Kind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};

/// One line said in a guild channel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatLine {
    /// The line's number (a string: it does not fit a JS number). It grows with each line said.
    pub id: String,
    /// When it was said (milliseconds since the Unix epoch, the server's clock).
    pub time_ms: i64,
    pub sender: String,
    pub text: String,
}

/// One line of a guild's file: its name, or a line said.
#[derive(Deserialize)]
#[serde(untagged)]
enum Row {
    Name {
        #[serde(rename = "guildName")]
        guild_name: String,
    },
    Line(ChatLine),
}

/// A guild whose lines are kept.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatGuild {
    /// The guild's id as a string (it does not fit a JS number); "0": lines told with no guild.
    pub id: String,
    /// Empty when not known.
    pub name: String,
    pub lines: usize,
    /// When the last line was said (milliseconds since the Unix epoch).
    pub last_ms: i64,
}

/// What the UI asks of the log: the newest lines (`limit`, at most `MAX_LIMIT`) of one guild's that match, older than `before`.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatQuery {
    /// The game service ("tw", "jp"); none: the one followed.
    pub region: Option<String>,
    /// The guild (`ChatGuild.id`); none: the one heard last.
    pub guild: Option<String>,
    pub limit: Option<usize>,
    /// Only lines before this one (a line's `id`), for the next page up.
    pub before: Option<String>,
    /// Lines with this in their sender or text (case does not matter).
    pub search: Option<String>,
    /// Lines said from this time (inclusive) until that (exclusive), in milliseconds since the Unix epoch.
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
}

/// The answer: lines oldest first.
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatPage {
    /// The guild they are of (the one asked for, or the one heard last).
    pub guild: String,
    pub lines: Vec<ChatLine>,
    /// Older lines match too.
    pub more: bool,
    /// Lines kept for the guild.
    pub total: usize,
}

/// The guilds kept, by game service.
#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatGuilds {
    pub regions: Vec<ChatRegion>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatRegion {
    /// "tw", "jp".
    pub region: String,
    /// The one heard last first.
    pub guilds: Vec<ChatGuild>,
}

/// What a line heard live is told with: its game service and guild.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatHeard {
    pub region: String,
    pub guild: String,
    pub name: String,
    pub lines: Vec<ChatLine>,
}

pub const DEFAULT_LIMIT: usize = 200;
pub const MAX_LIMIT: usize = 1000;

#[derive(Default)]
struct GuildLog {
    name: String,
    /// In the order heard.
    lines: Vec<ChatLine>,
}

/// New to the log: what to write to a guild's file.
pub struct Fresh {
    pub guild: u64,
    pub name: Option<String>,
    pub lines: Vec<ChatLine>,
}

#[derive(Default)]
pub struct ChatBook {
    guilds: BTreeMap<u64, GuildLog>,
    /// Each line's number, and the guild it is kept under.
    seen: HashMap<u64, u64>,
    /// Heard since [`ChatBook::take_new`], by guild.
    fresh: BTreeMap<u64, Vec<ChatLine>>,
    /// Guilds whose name is to be written.
    renamed: BTreeSet<u64>,
    /// The guild a line was heard in last.
    last: Option<u64>,
}

fn file(dir: &Path, guild: u64) -> PathBuf {
    dir.join("guild-chat").join(format!("{guild}.jsonl"))
}

impl ChatBook {
    /// The lines kept in `dir` (a service's data folder), by the time they were said. A line a guild's file and
    /// guild 0's both have is the guild's; one it cannot read is left out. Lines of the older single file
    /// (`guild-chat.jsonl`) are moved to guild 0's.
    pub fn load(dir: &Path) -> Self {
        migrate(dir);
        let mut b = Self::load_files(dir);
        b.attribute_legacy(dir);
        b.compact_unknown(dir);
        b
    }

    fn load_files(dir: &Path) -> Self {
        let mut b = Self::default();
        let Ok(rd) = std::fs::read_dir(dir.join("guild-chat")) else { return b };
        let mut files: Vec<(u64, PathBuf)> =
            rd.flatten().filter_map(|e| Some((e.path().file_stem()?.to_str()?.parse::<u64>().ok()?, e.path()))).filter(|(_, p)| p.extension().is_some_and(|x| x == "jsonl")).collect();
        // Guilds first, then the lines told with none.
        files.sort_by_key(|(g, _)| (*g == 0, *g));
        for (guild, path) in files {
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let log = b.guilds.entry(guild).or_default();
            let mut lines = vec![];
            for row in text.lines().filter_map(|l| serde_json::from_str::<Row>(l).ok()) {
                match row {
                    Row::Name { guild_name } => log.name = guild_name,
                    Row::Line(l) => lines.push(l),
                }
            }
            lines.sort_by_key(|l| (l.time_ms, l.id.parse::<u64>().unwrap_or(0)));
            for l in lines {
                let Ok(id) = l.id.parse::<u64>() else { continue };
                if b.seen.insert(id, guild).is_none() {
                    log.lines.push(l);
                }
            }
        }
        b.guilds.retain(|g, l| *g != 0 || !l.lines.is_empty());
        b
    }

    /// A fact counted: true when it was a new line.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        let Some(Kind::GuildChat(c)) = &e.kind else { return false };
        match self.seen.get(&c.id) {
            Some(&g) if g == c.guild_id || c.guild_id == 0 => return false,
            // Told with its guild now: it was kept with none.
            Some(&0) => {
                if let Some(log) = self.guilds.get_mut(&0) {
                    log.lines.retain(|l| l.id != c.id.to_string());
                }
            }
            Some(_) => return false,
            None => {}
        }
        self.seen.insert(c.id, c.guild_id);
        let line = ChatLine { id: c.id.to_string(), time_ms: c.time_ms, sender: c.sender.clone(), text: c.text.clone() };
        let log = self.guilds.entry(c.guild_id).or_default();
        if c.guild_id != 0 && !c.guild_name.is_empty() && log.name != c.guild_name {
            log.name = c.guild_name.clone();
            self.renamed.insert(c.guild_id);
        }
        log.lines.push(line.clone());
        self.fresh.entry(c.guild_id).or_default().push(line);
        self.last = Some(c.guild_id);
        true
    }

    /// What was heard since the last call, by guild (and the name of one that is to be written).
    pub fn take_new(&mut self) -> Vec<Fresh> {
        let fresh = std::mem::take(&mut self.fresh);
        let renamed = std::mem::take(&mut self.renamed);
        fresh.into_iter().map(|(guild, lines)| Fresh { guild, name: renamed.contains(&guild).then(|| self.guilds[&guild].name.clone()), lines }).collect()
    }

    /// Every guild kept, the one heard last first.
    pub fn guilds(&self) -> Vec<ChatGuild> {
        let mut v: Vec<ChatGuild> = self
            .guilds
            .iter()
            .filter(|(_, l)| !l.lines.is_empty())
            .map(|(g, l)| ChatGuild { id: g.to_string(), name: l.name.clone(), lines: l.lines.len(), last_ms: l.lines.iter().map(|x| x.time_ms).max().unwrap_or(0) })
            .collect();
        v.sort_by(|a, b| b.last_ms.cmp(&a.last_ms).then(a.id.cmp(&b.id)));
        v
    }

    pub fn query(&self, q: &ChatQuery) -> ChatPage {
        let guild = q.guild.as_deref().and_then(|g| g.parse::<u64>().ok()).or_else(|| self.guilds().first().and_then(|g| g.id.parse().ok())).unwrap_or(0);
        let empty = GuildLog::default();
        let all = &self.guilds.get(&guild).unwrap_or(&empty).lines;
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let end = q.before.as_deref().and_then(|b| all.iter().position(|l| l.id == b)).unwrap_or(all.len());
        let needle = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase);
        let hit = |l: &&ChatLine| {
            q.from_ms.is_none_or(|f| l.time_ms >= f)
                && q.to_ms.is_none_or(|t| l.time_ms < t)
                && needle.as_ref().is_none_or(|n| l.sender.to_lowercase().contains(n) || l.text.to_lowercase().contains(n))
        };
        let mut matched: Vec<&ChatLine> = all[..end].iter().rev().filter(hit).take(limit + 1).collect();
        let more = matched.len() > limit;
        matched.truncate(limit);
        matched.reverse();
        ChatPage { guild: guild.to_string(), lines: matched.into_iter().cloned().collect(), more, total: all.len() }
    }

    /// Everything kept, by guild (id, name, lines): to write elsewhere.
    pub fn all(&self) -> impl Iterator<Item = (u64, &str, &[ChatLine])> {
        self.guilds.iter().map(|(g, l)| (*g, l.name.as_str(), l.lines.as_slice()))
    }
}

/// Marks that the lines kept before guilds were told apart were given theirs (a file of the guild-chat folder that
/// is not a guild's); it holds the time before which lines were.
const LEGACY_MARK: &str = "legacy-attributed";

impl ChatBook {
    /// Once: give the lines kept with no guild before guilds were told apart (said before the first line told with a
    /// guild) the guild of their sender when the sender spoke in exactly one guild's lines (seen), else the only
    /// guild kept when there is just one (inferred: the account was in one guild, which nothing here proves).
    /// Returns (seen, inferred).
    fn attribute_legacy(&mut self, dir: &Path) -> (usize, usize) {
        let mark = dir.join("guild-chat").join(LEGACY_MARK);
        if mark.exists() {
            return (0, 0);
        }
        let named: Vec<u64> = self.guilds.iter().filter(|(g, l)| **g != 0 && !l.lines.is_empty()).map(|(g, _)| *g).collect();
        // Nothing to attribute to (or from): try again when a guild is kept.
        let Some(cutoff) = named.iter().flat_map(|g| self.guilds[g].lines.iter().map(|l| l.time_ms)).min() else { return (0, 0) };
        let Some(legacy) = self.guilds.get(&0).map(|l| l.lines.iter().filter(|x| x.time_ms < cutoff).cloned().collect::<Vec<_>>()) else {
            let _ = std::fs::write(mark, format!("{cutoff} 0 0"));
            return (0, 0);
        };
        let (mut seen, mut inferred) = (0, 0);
        let mut moved: BTreeMap<u64, Vec<ChatLine>> = BTreeMap::new();
        for l in legacy {
            let spoke: Vec<u64> = named.iter().copied().filter(|g| self.guilds[g].lines.iter().any(|x| x.sender == l.sender)).collect();
            let to = match (spoke.as_slice(), named.as_slice()) {
                ([g], _) => {
                    seen += 1;
                    *g
                }
                ([], [g]) => {
                    inferred += 1;
                    *g
                }
                _ => continue,
            };
            moved.entry(to).or_default().push(l);
        }
        for (to, lines) in moved {
            if append(dir, to, None, &lines).is_err() {
                // Not written: not marked, tried again at the next start.
                return (0, 0);
            }
            let ids: BTreeSet<String> = lines.iter().map(|l| l.id.clone()).collect();
            if let Some(z) = self.guilds.get_mut(&0) {
                z.lines.retain(|l| !ids.contains(&l.id));
            }
            let log = self.guilds.entry(to).or_default();
            for l in lines {
                self.seen.insert(l.id.parse().unwrap_or(0), to);
                log.lines.push(l);
            }
            log.lines.sort_by_key(|l| (l.time_ms, l.id.parse::<u64>().unwrap_or(0)));
        }
        let _ = std::fs::write(mark, format!("{cutoff} {seen} {inferred}"));
        (seen, inferred)
    }
}

impl ChatBook {
    /// Keep in guild 0's file only the lines kept under no other guild: those moved to a guild (given theirs later, or
    /// told again with it) leave it, and the file with them when none is left.
    fn compact_unknown(&self, dir: &Path) {
        let path = file(dir, 0);
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let keep: BTreeSet<&str> = self.guilds.get(&0).map(|l| l.lines.iter().map(|x| x.id.as_str()).collect()).unwrap_or_default();
        let rows: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let kept: Vec<&str> = rows.iter().copied().filter(|l| serde_json::from_str::<ChatLine>(l).is_ok_and(|x| keep.contains(x.id.as_str()))).collect();
        if kept.len() == rows.len() {
            return;
        }
        if kept.is_empty() {
            let _ = std::fs::remove_file(&path);
            return;
        }
        let tmp = path.with_extension("jsonl.tmp");
        let body = kept.join("\n") + "\n";
        if std::fs::write(&tmp, body).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Move the lines of the older single file (`guild-chat.jsonl`) to guild 0's file.
fn migrate(dir: &Path) {
    let old = dir.join("guild-chat.jsonl");
    let Ok(text) = std::fs::read_to_string(&old) else { return };
    let lines: Vec<ChatLine> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    if append(dir, 0, None, &lines).is_ok() {
        let _ = std::fs::remove_file(old);
    }
}

/// Add `lines` (and the guild's `name`, when it is new) to the guild's file in `dir` (made if there is none). A
/// failed write is the caller's to report.
pub fn append(dir: &Path, guild: u64, name: Option<&str>, lines: &[ChatLine]) -> std::io::Result<()> {
    let path = file(dir, guild);
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut buf = String::new();
    if let Some(n) = name {
        buf.push_str(&serde_json::json!({ "guildName": n }).to_string());
        buf.push('\n');
    }
    for l in lines {
        buf.push_str(&serde_json::to_string(l).map_err(std::io::Error::other)?);
        buf.push('\n');
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(buf.as_bytes())
}

/// The guilds kept for each of `regions`: the one followed from `book`, another from the folder `dir_of` gives
/// (the newest profile of that service, see profile.rs), if any.
pub fn guilds_of(active: &str, book: &ChatBook, regions: &[&str], dir_of: impl Fn(&str) -> Option<PathBuf>) -> ChatGuilds {
    let regions = regions
        .iter()
        .filter_map(|r| {
            let guilds = if *r == active { book.guilds() } else { dir_of(r).map(|d| ChatBook::load(&d).guilds()).unwrap_or_default() };
            (*r == active || !guilds.is_empty()).then(|| ChatRegion { region: r.to_string(), guilds })
        })
        .collect();
    ChatGuilds { regions }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: u64, time_ms: i64, guild: u64, name: &str, sender: &str, text: &str) -> v1::Event {
        v1::Event { kind: Some(Kind::GuildChat(v1::GuildChat { t: 0.0, time_ms, sender: sender.into(), text: text.into(), id, guild_id: guild, guild_name: name.into() })) }
    }

    fn book() -> ChatBook {
        let mut b = ChatBook::default();
        for (i, (g, n, s, t)) in [(7, "甲會", "甲", "hello"), (7, "甲會", "乙", "World"), (9, "乙會", "甲", "again"), (7, "甲會", "甲", "last")].iter().enumerate() {
            assert!(b.event(&said(i as u64 + 1, 1_000 * (i as i64 + 1), *g, n, s, t)));
        }
        b
    }

    fn ids(p: &ChatPage) -> Vec<&str> {
        p.lines.iter().map(|l| l.id.as_str()).collect()
    }

    #[test]
    fn each_guild_keeps_its_own_lines() {
        let b = book();
        let q = |g: &str| ChatQuery { guild: Some(g.into()), ..Default::default() };
        assert_eq!(ids(&b.query(&q("7"))), ["1", "2", "4"]);
        assert_eq!(ids(&b.query(&q("9"))), ["3"]);
        // None named: the one heard last.
        assert_eq!(b.query(&ChatQuery::default()).guild, "7");
        let g = b.guilds();
        assert_eq!((g[0].id.as_str(), g[0].name.as_str(), g[0].lines), ("7", "甲會", 3));
        assert_eq!(g[1].id, "9");
    }

    #[test]
    fn a_line_heard_again_is_kept_once() {
        let mut b = book();
        assert!(!b.event(&said(2, 2_000, 7, "甲會", "乙", "World")));
        assert!(!b.event(&said(2, 2_000, 0, "", "乙", "World")));
        assert!(!b.event(&said(2, 2_000, 9, "乙會", "乙", "World")), "kept under its first guild");
        assert_eq!(b.take_new().iter().map(|f| f.lines.len()).sum::<usize>(), 4);
        assert!(b.take_new().is_empty());
    }

    #[test]
    fn the_newest_lines_come_with_whether_older_ones_match() {
        let b = book();
        let q = |before: Option<&str>| ChatQuery { guild: Some("7".into()), limit: Some(2), before: before.map(Into::into), ..Default::default() };
        let p = b.query(&q(None));
        assert_eq!((ids(&p), p.more, p.total), (vec!["2", "4"], true, 3));
        let p = b.query(&q(Some("2")));
        assert_eq!((ids(&p), p.more), (vec!["1"], false));
    }

    #[test]
    fn search_and_days_narrow_the_lines() {
        let b = book();
        let s = |q: ChatQuery| ids(&b.query(&ChatQuery { guild: Some("7".into()), ..q })).iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(s(ChatQuery { search: Some(" WORLD ".into()), ..Default::default() }), ["2"]);
        assert_eq!(s(ChatQuery { search: Some("甲".into()), ..Default::default() }), ["1", "4"]);
        assert_eq!(s(ChatQuery { from_ms: Some(2_000), to_ms: Some(3_000), ..Default::default() }), ["2"]);
    }

    #[test]
    fn a_line_told_with_its_guild_later_leaves_guild_0() {
        let mut b = ChatBook::default();
        assert!(b.event(&said(1, 1_000, 0, "", "甲", "hi")));
        assert!(b.event(&said(1, 1_000, 7, "甲會", "甲", "hi")));
        let g: Vec<_> = b.guilds().into_iter().map(|g| (g.id, g.lines)).collect();
        assert_eq!(g, [("7".to_string(), 1)], "guild 0 is not listed once it is empty");
    }

    #[test]
    fn lines_are_kept_between_runs_and_a_bad_one_is_skipped() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-test-{}", std::process::id()));
        let mut b = book();
        for f in b.take_new() {
            append(&dir, f.guild, f.name.as_deref(), &f.lines).unwrap();
        }
        std::fs::OpenOptions::new().append(true).open(file(&dir, 7)).unwrap().write_all(b"not json\n").unwrap();
        let mut again = ChatBook::load(&dir);
        let q = ChatQuery { guild: Some("7".into()), ..Default::default() };
        assert_eq!(again.query(&q).lines, book().query(&q).lines);
        assert_eq!(again.guilds().len(), 2);
        assert_eq!(again.guilds().iter().find(|g| g.id == "7").unwrap().name, "甲會");
        // Loaded lines are not new, and are not told again.
        assert!(!again.event(&said(1, 1_000, 7, "甲會", "甲", "hello")) && again.take_new().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lines_kept_before_guilds_were_told_apart_go_to_their_senders_guild_once() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Guild 7 spoke from time 10_000 on: 甲 in it. Guild 0 holds lines of 甲 (seen), 丙 (nobody seen), and one later.
        append(&dir, 7, Some("甲會"), &[ChatLine { id: "10".into(), time_ms: 10_000, sender: "甲".into(), text: "x".into() }]).unwrap();
        let old = |id: &str, t: i64, who: &str| ChatLine { id: id.into(), time_ms: t, sender: who.into(), text: "y".into() };
        append(&dir, 0, None, &[old("1", 1_000, "甲"), old("2", 2_000, "丙"), old("11", 11_000, "丙")]).unwrap();
        let b = ChatBook::load(&dir);
        let q = |g: &str| ids(&b.query(&ChatQuery { guild: Some(g.into()), ..Default::default() })).iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // One guild kept: both old lines are its (one seen, one inferred); the one after the first told is left.
        assert_eq!(q("7"), ["1", "2", "10"]);
        assert_eq!(q("0"), ["11"]);
        // The two moved leave guild 0's file: only the one left is in it.
        assert_eq!(std::fs::read_to_string(file(&dir, 0)).unwrap().lines().count(), 1);
        assert_eq!(std::fs::read_to_string(dir.join("guild-chat").join(LEGACY_MARK)).unwrap(), "10000 1 1");
        // Once: a line put with none now stays.
        append(&dir, 0, None, &[old("3", 3_000, "丙")]).unwrap();
        assert_eq!(ids(&ChatBook::load(&dir).query(&ChatQuery { guild: Some("0".into()), ..Default::default() })), ["3", "11"]);
        // None left: no file.
        append(&dir, 7, None, &[old("3", 3_000, "丙"), old("11", 11_000, "丙")]).unwrap();
        let b = ChatBook::load(&dir);
        assert!(!file(&dir, 0).exists() && b.query(&ChatQuery { guild: Some("0".into()), ..Default::default() }).lines.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_older_single_file_moves_to_guild_0() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("guild-chat.jsonl"), "{\"id\":\"5\",\"timeMs\":1000,\"sender\":\"甲\",\"text\":\"hi\"}\n").unwrap();
        let b = ChatBook::load(&dir);
        assert_eq!(b.query(&ChatQuery { guild: Some("0".into()), ..Default::default() }).lines.len(), 1);
        assert!(!dir.join("guild-chat.jsonl").exists());
        // Told with its guild later (a recording made again), it is the guild's.
        let mut b = b;
        assert!(b.event(&said(5, 1_000, 7, "甲會", "甲", "hi")));
        assert!(b.guilds().iter().any(|g| (g.id.as_str(), g.lines) == ("7", 1)));
        let _ = std::fs::remove_dir_all(dir);
    }
}
