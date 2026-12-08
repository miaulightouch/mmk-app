//! The guild channel's lines, as heard while MMK ran, kept between runs in one file (a line of JSON each).
//!
//! A line is told once when it is said, and again whenever it is heard again (a recording played again, the same
//! line from two connections); its number tells them apart ([`ChatBook::event`] keeps each number once).

use mmk_proto::v1::{self, event::Kind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;

/// One line said in the guild channel.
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

/// What the UI asks of the log: the newest lines (`limit`, at most `MAX_LIMIT`) of those that match, older than `before`.
#[derive(Clone, Debug, Default, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct ChatQuery {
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
    pub lines: Vec<ChatLine>,
    /// Older lines match too.
    pub more: bool,
    /// Lines kept in all.
    pub total: usize,
}

pub const DEFAULT_LIMIT: usize = 200;
pub const MAX_LIMIT: usize = 1000;

#[derive(Default)]
pub struct ChatBook {
    /// In the order heard.
    lines: Vec<ChatLine>,
    seen: HashSet<u64>,
    /// Heard since [`ChatBook::take_new`].
    fresh: Vec<ChatLine>,
}

impl ChatBook {
    /// The lines `path` holds (one it cannot read is left out), by the time they were said.
    pub fn load(path: &Path) -> Self {
        let mut b = Self::default();
        let Ok(text) = std::fs::read_to_string(path) else { return b };
        let mut lines: Vec<(u64, ChatLine)> = text.lines().filter_map(|l| serde_json::from_str::<ChatLine>(l).ok()).filter_map(|l| Some((l.id.parse().ok()?, l))).collect();
        lines.sort_by_key(|(id, l)| (l.time_ms, *id));
        for (id, l) in lines {
            if b.seen.insert(id) {
                b.lines.push(l);
            }
        }
        b
    }

    /// A fact counted: true when it was a new line.
    pub fn event(&mut self, e: &v1::Event) -> bool {
        let Some(Kind::GuildChat(c)) = &e.kind else { return false };
        if !self.seen.insert(c.id) {
            return false;
        }
        let line = ChatLine { id: c.id.to_string(), time_ms: c.time_ms, sender: c.sender.clone(), text: c.text.clone() };
        self.lines.push(line.clone());
        self.fresh.push(line);
        true
    }

    /// The lines heard since the last call.
    pub fn take_new(&mut self) -> Vec<ChatLine> {
        std::mem::take(&mut self.fresh)
    }

    pub fn query(&self, q: &ChatQuery) -> ChatPage {
        let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
        let end = q.before.as_deref().and_then(|b| self.lines.iter().position(|l| l.id == b)).unwrap_or(self.lines.len());
        let needle = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_lowercase);
        let hit = |l: &&ChatLine| {
            q.from_ms.is_none_or(|f| l.time_ms >= f)
                && q.to_ms.is_none_or(|t| l.time_ms < t)
                && needle.as_ref().is_none_or(|n| l.sender.to_lowercase().contains(n) || l.text.to_lowercase().contains(n))
        };
        let mut matched: Vec<&ChatLine> = self.lines[..end].iter().rev().filter(hit).take(limit + 1).collect();
        let more = matched.len() > limit;
        matched.truncate(limit);
        matched.reverse();
        ChatPage { lines: matched.into_iter().cloned().collect(), more, total: self.lines.len() }
    }
}

/// Add `lines` to the file (made if there is none). A failed write is the caller's to report.
pub fn append(path: &Path, lines: &[ChatLine]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut buf = String::new();
    for l in lines {
        buf.push_str(&serde_json::to_string(l).map_err(std::io::Error::other)?);
        buf.push('\n');
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(buf.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(id: u64, time_ms: i64, sender: &str, text: &str) -> v1::Event {
        v1::Event { kind: Some(Kind::GuildChat(v1::GuildChat { t: 0.0, time_ms, sender: sender.into(), text: text.into(), id })) }
    }

    fn book() -> ChatBook {
        let mut b = ChatBook::default();
        for (i, (s, t)) in [("甲", "hello"), ("乙", "World"), ("甲", "again")].iter().enumerate() {
            assert!(b.event(&said(i as u64 + 1, 1_000 * (i as i64 + 1), s, t)));
        }
        b
    }

    #[test]
    fn a_line_heard_again_is_kept_once() {
        let mut b = book();
        assert!(!b.event(&said(2, 2_000, "乙", "World")));
        assert_eq!(b.take_new().len(), 3);
        assert!(b.take_new().is_empty());
        assert_eq!(b.query(&ChatQuery::default()).total, 3);
    }

    #[test]
    fn the_newest_lines_come_with_whether_older_ones_match() {
        let b = book();
        let p = b.query(&ChatQuery { limit: Some(2), ..Default::default() });
        assert_eq!(p.lines.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["2", "3"]);
        assert!(p.more);
        let p = b.query(&ChatQuery { limit: Some(2), before: Some("2".into()), ..Default::default() });
        assert_eq!(p.lines.len(), 1);
        assert!(!p.more);
    }

    #[test]
    fn search_and_days_narrow_the_lines() {
        let b = book();
        let s = |q: ChatQuery| b.query(&q).lines.iter().map(|l| l.id.clone()).collect::<Vec<_>>();
        assert_eq!(s(ChatQuery { search: Some(" WORLD ".into()), ..Default::default() }), ["2"]);
        assert_eq!(s(ChatQuery { search: Some("甲".into()), ..Default::default() }), ["1", "3"]);
        assert_eq!(s(ChatQuery { from_ms: Some(2_000), to_ms: Some(3_000), ..Default::default() }), ["2"]);
    }

    #[test]
    fn lines_are_kept_between_runs_and_a_bad_one_is_skipped() {
        let dir = std::env::temp_dir().join(format!("mmk-chat-test-{}", std::process::id()));
        let path = dir.join("guild-chat.jsonl");
        let mut b = book();
        append(&path, &b.take_new()).unwrap();
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"not json\n").unwrap();
        let again = ChatBook::load(&path);
        assert_eq!(again.query(&ChatQuery::default()).lines, book().query(&ChatQuery::default()).lines);
        // Loaded lines are not new, and are not told again.
        let mut again = again;
        assert!(!again.event(&said(1, 1_000, "甲", "hello")) && again.take_new().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
