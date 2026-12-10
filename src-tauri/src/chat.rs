//! The guild channels' lines, as heard while MMK ran, kept between runs: one file for each guild of each game
//! service (`<data>/<service>/guild-chat/<guild id>.jsonl`, a line of JSON each; the guild's name is kept in lines
//! of its own, the last one counting). Lines told without a guild (guild id 0) are kept under 0, until a recording
//! made again tells their guild.
//!
//! A line may be told more than once (a recording played again); its number tells lines apart, and
//! [`ChatBook::event`] keeps each number once.
//!
//! The files are what is kept; in memory are only each guild's newest lines ([`RECENT`]) and every line's number
//! with its guild. A page asked for that the newest lines do not answer (further up, or a search or days that
//! reach past them) is read from the guild's file.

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
/// Lines of each guild kept in memory, the newest: two of the largest pages.
pub const RECENT: usize = 2 * MAX_LIMIT;

#[derive(Default)]
struct GuildLog {
    name: String,
    /// The newest lines (at most the book's `recent`), oldest first.
    lines: Vec<ChatLine>,
    /// Lines kept for the guild, in memory or only in its file.
    total: usize,
    /// When the last line was said (milliseconds since the Unix epoch).
    last_ms: i64,
}

/// New to the log: what to write to a guild's file.
pub struct Fresh {
    pub guild: u64,
    pub name: Option<String>,
    pub lines: Vec<ChatLine>,
}

pub struct ChatBook {
    /// The service's data folder the files are in; none: nothing is kept but what is in memory.
    dir: Option<PathBuf>,
    /// Lines of each guild kept in memory ([`RECENT`]).
    recent: usize,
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

impl Default for ChatBook {
    fn default() -> Self {
        Self {
            dir: None,
            recent: RECENT,
            guilds: BTreeMap::new(),
            seen: HashMap::new(),
            fresh: BTreeMap::new(),
            renamed: BTreeSet::new(),
            last: None,
        }
    }
}

/// Order lines as kept: by when they were said, then by number.
fn order(l: &ChatLine) -> (i64, u64) {
    (l.time_ms, l.id.parse::<u64>().unwrap_or(0))
}

fn file(dir: &Path, guild: u64) -> PathBuf {
    dir.join("guild-chat").join(format!("{guild}.jsonl"))
}

impl ChatBook {
    /// The lines kept in `dir` (a service's data folder), by the time they were said. A line a guild's file and
    /// guild 0's both have is the guild's; one it cannot read is left out.
    pub fn load(dir: &Path, found: &crate::fs::Found) -> Self {
        Self::load_keeping(dir, found, RECENT)
    }

    /// [`ChatBook::load`], keeping `recent` lines of each guild in memory.
    fn load_keeping(dir: &Path, found: &crate::fs::Found, recent: usize) -> Self {
        let mut b = Self::load_files(dir, found, recent);
        b.compact_unknown(dir, found);
        for log in b.guilds.values_mut() {
            let over = log.lines.len().saturating_sub(recent);
            log.lines.drain(..over);
        }
        b
    }

    fn load_files(dir: &Path, found: &crate::fs::Found, recent: usize) -> Self {
        let mut b = Self {
            dir: Some(dir.to_path_buf()),
            recent,
            ..Self::default()
        };
        let Some(rd) = crate::fs::read_dir("chat", &dir.join("guild-chat")) else {
            return b;
        };
        let mut files: Vec<(u64, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                Some((
                    e.path().file_stem()?.to_str()?.parse::<u64>().ok()?,
                    e.path(),
                ))
            })
            .filter(|(_, p)| p.extension().is_some_and(|x| x == "jsonl"))
            .collect();
        // Guilds first, then the lines told with none.
        files.sort_by_key(|(g, _)| (*g == 0, *g));
        for (guild, path) in files {
            // One that is not text is set aside (logged): what comes next is kept in a new file, not after it.
            let Some(text) = crate::fs::load_with("chat", &path, found, |b| {
                std::str::from_utf8(b).map(str::to_owned)
            })
            .read() else {
                continue;
            };
            let log = b.guilds.entry(guild).or_default();
            let mut lines = vec![];
            let mut bad = 0usize;
            let rows: Vec<Row> = text
                .lines()
                .filter_map(|l| serde_json::from_str::<Row>(l).map_err(|_| bad += 1).ok())
                .collect();
            if bad > 0 {
                crate::log::warn(format_args!(
                    "chat: {}: {bad} lines not read",
                    path.display()
                ));
            }
            for row in rows {
                match row {
                    Row::Name { guild_name } => log.name = guild_name,
                    Row::Line(l) => lines.push(l),
                }
            }
            lines.sort_by_key(order);
            for l in lines {
                let Ok(id) = l.id.parse::<u64>() else {
                    continue;
                };
                // Kept under the first guild it is in (guild 0's file is read last); `insert` would put it under the last.
                if let std::collections::hash_map::Entry::Vacant(e) = b.seen.entry(id) {
                    e.insert(guild);
                    log.total += 1;
                    log.last_ms = log.last_ms.max(l.time_ms);
                    log.lines.push(l);
                }
            }
        }
        b.guilds.retain(|g, l| *g != 0 || l.total > 0);
        b
    }

    /// A fact counted: true when it was a new line.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        let Some(Kind::GuildChat(c)) = &e.kind else {
            return false;
        };
        match self.seen.get(&c.id) {
            Some(&g) if g == c.guild_id || c.guild_id == 0 => return false,
            // Told with its guild now: it was kept with none (its line in guild 0's file leaves at the next load).
            Some(&0) => {
                if let Some(log) = self.guilds.get_mut(&0) {
                    log.lines.retain(|l| l.id != c.id.to_string());
                    log.total = log.total.saturating_sub(1);
                }
            }
            Some(_) => return false,
            None => {}
        }
        self.seen.insert(c.id, c.guild_id);
        let line = ChatLine {
            id: c.id.to_string(),
            time_ms: c.time_ms,
            sender: c.sender.clone(),
            text: c.text.clone(),
        };
        let log = self.guilds.entry(c.guild_id).or_default();
        if c.guild_id != 0 && !c.guild_name.is_empty() && log.name != c.guild_name {
            log.name = c.guild_name.clone();
            self.renamed.insert(c.guild_id);
        }
        log.lines.push(line.clone());
        let over = log.lines.len().saturating_sub(self.recent);
        log.lines.drain(..over);
        log.total += 1;
        log.last_ms = log.last_ms.max(line.time_ms);
        self.fresh.entry(c.guild_id).or_default().push(line);
        self.last = Some(c.guild_id);
        true
    }

    /// What was heard since the last call, by guild (and the name of one that is to be written).
    pub fn take_new(&mut self) -> Vec<Fresh> {
        let fresh = std::mem::take(&mut self.fresh);
        let renamed = std::mem::take(&mut self.renamed);
        fresh
            .into_iter()
            .map(|(guild, lines)| Fresh {
                guild,
                name: renamed
                    .contains(&guild)
                    .then(|| self.guilds[&guild].name.clone()),
                lines,
            })
            .collect()
    }

    /// Every guild kept, the one heard last first.
    pub fn guilds(&self) -> Vec<ChatGuild> {
        let mut v: Vec<ChatGuild> = self
            .guilds
            .iter()
            .filter(|(_, l)| l.total > 0)
            .map(|(g, l)| ChatGuild {
                id: g.to_string(),
                name: l.name.clone(),
                lines: l.total,
                last_ms: l.last_ms,
            })
            .collect();
        v.sort_by(|a, b| b.last_ms.cmp(&a.last_ms).then(a.id.cmp(&b.id)));
        v
    }

    pub fn query(&self, q: &ChatQuery) -> ChatPage {
        let guild = q
            .guild
            .as_deref()
            .and_then(|g| g.parse::<u64>().ok())
            .or_else(|| self.guilds().first().and_then(|g| g.id.parse().ok()))
            .unwrap_or(0);
        let empty = GuildLog::default();
        let log = self.guilds.get(&guild).unwrap_or(&empty);
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let whole = log.lines.len() >= log.total;
        // The newest lines answer it when they hold the line asked from and more matches than are asked for, or
        // when they are all there is; else the guild's file is read.
        let (lines, more) = match pick(&log.lines, q, limit) {
            Some((lines, more)) if more || whole => (lines, more),
            _ => {
                let all = self.read(guild, log);
                pick(&all, q, limit).unwrap_or_default()
            }
        };
        ChatPage {
            guild: guild.to_string(),
            lines,
            more,
            total: log.total,
        }
    }

    /// Every line kept for `guild`, oldest first: its file's (the lines kept under it, see `seen`) and those in
    /// memory not written yet. One that cannot be read is logged, and what is in memory is all there is.
    fn read(&self, guild: u64, log: &GuildLog) -> Vec<ChatLine> {
        let mut all: Vec<ChatLine> = vec![];
        if let Some(bytes) = self
            .dir
            .as_deref()
            .and_then(|d| crate::fs::read("chat", &file(d, guild)))
        {
            all = String::from_utf8_lossy(&bytes)
                .lines()
                .filter_map(|l| match serde_json::from_str::<Row>(l) {
                    Ok(Row::Line(x)) => Some(x),
                    _ => None,
                })
                .collect();
        }
        all.extend(log.lines.iter().cloned());
        let mut ids = BTreeSet::new();
        all.retain(|l| {
            l.id.parse::<u64>()
                .is_ok_and(|id| self.seen.get(&id) == Some(&guild) && ids.insert(id))
        });
        all.sort_by_key(order);
        all
    }
}

impl ChatBook {
    /// Keep in guild 0's file only the lines kept under no other guild: those moved to a guild (given theirs later, or
    /// told again with it) leave it, and the file with them when none is left.
    fn compact_unknown(&self, dir: &Path, found: &crate::fs::Found) {
        let path = file(dir, 0);
        let Some(text) = crate::fs::load_with("chat", &path, found, |b| {
            std::str::from_utf8(b).map(str::to_owned)
        })
        .read() else {
            return;
        };
        // Kept under guild 0: those no other guild's file has.
        let keep = |id: &str| {
            id.parse::<u64>()
                .is_ok_and(|id| self.seen.get(&id) == Some(&0))
        };
        let rows: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        // A line that cannot be read is kept as it is: only lines known to be elsewhere leave.
        let mut unread = 0;
        let kept: Vec<&str> = rows
            .iter()
            .copied()
            .filter(|l| match serde_json::from_str::<ChatLine>(l) {
                Ok(x) => keep(&x.id),
                Err(_) => {
                    unread += 1;
                    true
                }
            })
            .collect();
        if unread > 0 {
            crate::log::warn(format_args!(
                "chat: {}: {unread} line(s) cannot be read; kept as they are",
                path.display()
            ));
        }
        if kept.len() == rows.len() {
            return;
        }
        if kept.is_empty() {
            crate::fs::remove("chat", &path, false);
            return;
        }
        let body = kept.join("\n") + "\n";
        crate::fs::logged(
            "chat",
            &path,
            crate::fs::write_atomic(&path, body.as_bytes()),
        );
    }
}

/// The newest `limit` of `all` (oldest first) that match `q`, older than `q.before`, and whether older ones match
/// too; None when `q.before` is not among them.
fn pick(all: &[ChatLine], q: &ChatQuery, limit: usize) -> Option<(Vec<ChatLine>, bool)> {
    let end = match q.before.as_deref() {
        Some(b) => all.iter().position(|l| l.id == b)?,
        None => all.len(),
    };
    let needle = q
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let hit = |l: &&ChatLine| {
        q.from_ms.is_none_or(|f| l.time_ms >= f)
            && q.to_ms.is_none_or(|t| l.time_ms < t)
            && needle.as_ref().is_none_or(|n| {
                l.sender.to_lowercase().contains(n) || l.text.to_lowercase().contains(n)
            })
    };
    let mut matched: Vec<&ChatLine> = all[..end]
        .iter()
        .rev()
        .filter(hit)
        .take(limit + 1)
        .collect();
    let more = matched.len() > limit;
    matched.truncate(limit);
    matched.reverse();
    Some((matched.into_iter().cloned().collect(), more))
}

/// Add `lines` (and the guild's `name`, when it is new) to the guild's file in `dir` (made if there is none). A
/// failed write is the caller's to report.
pub fn append(
    dir: &Path,
    guild: u64,
    name: Option<&str>,
    lines: &[ChatLine],
) -> std::io::Result<()> {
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
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(buf.as_bytes())
}

/// The guilds kept for each of `regions`: the one followed from `book`, another from the folder `dir_of` gives
/// (the newest profile of that service, see profile.rs), if any.
pub fn guilds_of(
    active: &str,
    book: &ChatBook,
    regions: &[&str],
    dir_of: impl Fn(&str) -> Option<PathBuf>,
    found: &crate::fs::Found,
) -> ChatGuilds {
    let regions = regions
        .iter()
        .filter_map(|r| {
            let guilds = if *r == active {
                book.guilds()
            } else {
                dir_of(r)
                    .map(|d| ChatBook::load(&d, found).guilds())
                    .unwrap_or_default()
            };
            (*r == active || !guilds.is_empty()).then(|| ChatRegion {
                region: r.to_string(),
                guilds,
            })
        })
        .collect();
    ChatGuilds { regions }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: u64, time_ms: i64, guild: u64, name: &str, sender: &str, text: &str) -> v1::Event {
        v1::Event {
            kind: Some(Kind::GuildChat(v1::GuildChat {
                t: 0.0,
                time_ms,
                sender: sender.into(),
                text: text.into(),
                id,
                guild_id: guild,
                guild_name: name.into(),
            })),
        }
    }

    fn book() -> ChatBook {
        let mut b = ChatBook::default();
        for (i, (g, n, s, t)) in [
            (7, "甲會", "甲", "hello"),
            (7, "甲會", "乙", "World"),
            (9, "乙會", "甲", "again"),
            (7, "甲會", "甲", "last"),
        ]
        .iter()
        .enumerate()
        {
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
        let q = |g: &str| ChatQuery {
            guild: Some(g.into()),
            ..Default::default()
        };
        assert_eq!(ids(&b.query(&q("7"))), ["1", "2", "4"]);
        assert_eq!(ids(&b.query(&q("9"))), ["3"]);
        // None named: the one heard last.
        assert_eq!(b.query(&ChatQuery::default()).guild, "7");
        let g = b.guilds();
        assert_eq!(
            (g[0].id.as_str(), g[0].name.as_str(), g[0].lines),
            ("7", "甲會", 3)
        );
        assert_eq!(g[1].id, "9");
    }

    #[test]
    fn a_line_heard_again_is_kept_once() {
        let mut b = book();
        assert!(!b.event(&said(2, 2_000, 7, "甲會", "乙", "World")));
        assert!(!b.event(&said(2, 2_000, 0, "", "乙", "World")));
        assert!(
            !b.event(&said(2, 2_000, 9, "乙會", "乙", "World")),
            "kept under its first guild"
        );
        assert_eq!(b.take_new().iter().map(|f| f.lines.len()).sum::<usize>(), 4);
        assert!(b.take_new().is_empty());
    }

    #[test]
    fn the_newest_lines_come_with_whether_older_ones_match() {
        let b = book();
        let q = |before: Option<&str>| ChatQuery {
            guild: Some("7".into()),
            limit: Some(2),
            before: before.map(Into::into),
            ..Default::default()
        };
        let p = b.query(&q(None));
        assert_eq!((ids(&p), p.more, p.total), (vec!["2", "4"], true, 3));
        let p = b.query(&q(Some("2")));
        assert_eq!((ids(&p), p.more), (vec!["1"], false));
    }

    #[test]
    fn search_and_days_narrow_the_lines() {
        let b = book();
        let s = |q: ChatQuery| {
            ids(&b.query(&ChatQuery {
                guild: Some("7".into()),
                ..q
            }))
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(
            s(ChatQuery {
                search: Some(" WORLD ".into()),
                ..Default::default()
            }),
            ["2"]
        );
        assert_eq!(
            s(ChatQuery {
                search: Some("甲".into()),
                ..Default::default()
            }),
            ["1", "4"]
        );
        assert_eq!(
            s(ChatQuery {
                from_ms: Some(2_000),
                to_ms: Some(3_000),
                ..Default::default()
            }),
            ["2"]
        );
    }

    #[test]
    fn a_line_told_with_its_guild_later_leaves_guild_0() {
        let mut b = ChatBook::default();
        assert!(b.event(&said(1, 1_000, 0, "", "甲", "hi")));
        assert!(b.event(&said(1, 1_000, 7, "甲會", "甲", "hi")));
        let g: Vec<_> = b.guilds().into_iter().map(|g| (g.id, g.lines)).collect();
        assert_eq!(
            g,
            [("7".to_string(), 1)],
            "guild 0 is not listed once it is empty"
        );
    }

    #[test]
    fn lines_are_kept_between_runs_and_a_bad_one_is_skipped() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-test-{}", std::process::id()));
        let mut b = book();
        for f in b.take_new() {
            append(&dir, f.guild, f.name.as_deref(), &f.lines).unwrap();
        }
        std::fs::OpenOptions::new()
            .append(true)
            .open(file(&dir, 7))
            .unwrap()
            .write_all(b"not json\n")
            .unwrap();
        let mut again = ChatBook::load(&dir, &crate::fs::Found::default());
        let q = ChatQuery {
            guild: Some("7".into()),
            ..Default::default()
        };
        assert_eq!(again.query(&q).lines, book().query(&q).lines);
        assert_eq!(again.guilds().len(), 2);
        assert_eq!(
            again.guilds().iter().find(|g| g.id == "7").unwrap().name,
            "甲會"
        );
        // Loaded lines are not new, and are not told again.
        assert!(
            !again.event(&said(1, 1_000, 7, "甲會", "甲", "hello")) && again.take_new().is_empty()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn compacting_guild_0_keeps_a_line_it_cannot_read() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-compact-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let line = |id: &str, t: i64| ChatLine {
            id: id.into(),
            time_ms: t,
            sender: "丙".into(),
            text: "y".into(),
        };
        append(&dir, 0, None, &[line("3", 3_000)]).unwrap();
        let bad = "{not a line";
        let mut body = std::fs::read_to_string(file(&dir, 0)).unwrap();
        body.push_str(bad);
        body.push('\n');
        std::fs::write(file(&dir, 0), body).unwrap();
        // "3" moves to guild 7: guild 0's file is rewritten, and the unreadable line stays in it.
        append(&dir, 7, Some("甲會"), &[line("3", 3_000)]).unwrap();
        ChatBook::load(&dir, &crate::fs::Found::default());
        let left = std::fs::read_to_string(file(&dir, 0)).unwrap();
        assert_eq!(left.lines().collect::<Vec<_>>(), vec![bad]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_line_kept_under_guild_0_and_a_guild_leaves_guild_0s_file() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-compact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let line = |id: &str, t: i64| ChatLine {
            id: id.into(),
            time_ms: t,
            sender: "丙".into(),
            text: "y".into(),
        };
        append(&dir, 0, None, &[line("3", 3_000), line("11", 11_000)]).unwrap();
        append(&dir, 7, Some("甲會"), &[line("3", 3_000)]).unwrap();
        let b = ChatBook::load(&dir, &crate::fs::Found::default());
        let q = |g: &str| {
            ids(&b.query(&ChatQuery {
                guild: Some(g.into()),
                ..Default::default()
            }))
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
        };
        assert_eq!(
            (q("7"), q("0")),
            (vec!["3".to_string()], vec!["11".to_string()])
        );
        assert_eq!(
            std::fs::read_to_string(file(&dir, 0))
                .unwrap()
                .lines()
                .count(),
            1
        );
        // None left: no file.
        append(&dir, 7, None, &[line("11", 11_000)]).unwrap();
        let b = ChatBook::load(&dir, &crate::fs::Found::default());
        assert!(
            !file(&dir, 0).exists()
                && b.query(&ChatQuery {
                    guild: Some("0".into()),
                    ..Default::default()
                })
                .lines
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Ten lines of guild 7 in its file, loaded keeping 3 in memory.
    fn kept_ten(name: &str) -> (PathBuf, ChatBook) {
        let dir = std::env::temp_dir().join(format!("mmk-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lines: Vec<ChatLine> = (1..=10)
            .map(|i| ChatLine {
                id: i.to_string(),
                time_ms: i * 1_000,
                sender: "甲".into(),
                text: format!("w{i}x"),
            })
            .collect();
        append(&dir, 7, Some("甲會"), &lines).unwrap();
        let b = ChatBook::load_keeping(&dir, &crate::fs::Found::default(), 3);
        (dir, b)
    }

    fn page(b: &ChatBook, q: ChatQuery) -> (Vec<String>, bool, usize) {
        let p = b.query(&ChatQuery {
            guild: Some("7".into()),
            ..q
        });
        (
            p.lines.iter().map(|l| l.id.clone()).collect(),
            p.more,
            p.total,
        )
    }

    fn strs(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_the_newest_lines_stay_in_memory_and_the_rest_are_read_from_the_file() {
        let (dir, mut b) = kept_ten("recent");
        assert_eq!(b.guilds[&7].lines.len(), 3);
        assert_eq!(b.guilds()[0].lines, 10, "the count is of every line kept");
        let q = |before: Option<&str>, limit: usize| ChatQuery {
            limit: Some(limit),
            before: before.map(Into::into),
            ..Default::default()
        };
        // From memory.
        assert_eq!(page(&b, q(None, 2)), (strs(&["9", "10"]), true, 10));
        // Further up than memory holds: from the file.
        assert_eq!(page(&b, q(Some("8"), 2)), (strs(&["6", "7"]), true, 10));
        assert_eq!(page(&b, q(Some("3"), 5)), (strs(&["1", "2"]), false, 10));
        assert_eq!(page(&b, q(None, 20)).0.len(), 10);
        // A search or days reaching past memory.
        let found = page(
            &b,
            ChatQuery {
                search: Some("W2X".into()),
                ..Default::default()
            },
        );
        assert_eq!(found, (strs(&["2"]), false, 10));
        let days = page(
            &b,
            ChatQuery {
                from_ms: Some(1_000),
                to_ms: Some(3_000),
                ..Default::default()
            },
        );
        assert_eq!(days.0, strs(&["1", "2"]));
        // A line heard and not written yet is read with the file's; memory stays at 3.
        assert!(b.event(&said(11, 11_000, 7, "甲會", "甲", "w11x")));
        assert_eq!(b.guilds[&7].lines.len(), 3);
        let all = page(&b, q(None, 20));
        assert_eq!(
            (all.0.len(), all.0.last().unwrap().as_str(), all.2),
            (11, "11", 11)
        );
        assert_eq!(page(&b, q(Some("9"), 2)), (strs(&["7", "8"]), true, 11));
        // A line asked from that is kept nowhere: nothing, not the newest again.
        assert_eq!(page(&b, q(Some("99"), 2)), (vec![], false, 11));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_line_moved_out_of_guild_0_is_not_read_from_its_file() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-moved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lines: Vec<ChatLine> = (1..=5)
            .map(|i| ChatLine {
                id: i.to_string(),
                time_ms: i * 1_000,
                sender: "丙".into(),
                text: "y".into(),
            })
            .collect();
        append(&dir, 0, None, &lines).unwrap();
        let mut b = ChatBook::load_keeping(&dir, &crate::fs::Found::default(), 2);
        // "1" is only in guild 0's file (memory holds 4 and 5); told with its guild, it leaves guild 0.
        assert!(b.event(&said(1, 1_000, 7, "甲會", "丙", "y")));
        let p = b.query(&ChatQuery {
            guild: Some("0".into()),
            limit: Some(20),
            ..Default::default()
        });
        assert_eq!(
            (
                p.lines.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(),
                p.total
            ),
            (vec!["2", "3", "4", "5"], 4)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_cannot_be_read_leaves_what_is_in_memory() {
        let (dir, b) = kept_ten("unreadable");
        std::fs::remove_dir_all(&dir).unwrap();
        let p = page(
            &b,
            ChatQuery {
                limit: Some(20),
                ..Default::default()
            },
        );
        assert_eq!(p, (strs(&["8", "9", "10"]), false, 10));
    }
}
