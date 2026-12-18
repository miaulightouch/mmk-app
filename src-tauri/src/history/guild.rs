//! Guild messages are admitted in reader order. Only a captured, scoped
//! message enters the writer queue, never a mutable session or inventory.
use super::{History, HistoryError, Identity, Scope, SourceKey};
use mmk_proto::v1::{self, fact::Body};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{fmt::Write, path::PathBuf};

pub(crate) struct Message {
    pub(super) scope: Scope,
    pub(super) line: Line,
}

#[derive(Serialize)]
pub(crate) struct Line {
    pub(super) ms: i64,
    pub(super) text: String,
}

impl Identity {
    pub(crate) fn invalidate_guild(&mut self) {
        self.blocked = true;
    }

    pub(crate) fn guild_scope(&self, visit: u64) -> Option<Scope> {
        if self.visit != Some(visit) || self.configured_region == 0 || self.player.is_none() {
            return None;
        }
        self.scope()
    }

    pub(crate) fn observe_guild(&mut self, fact: &v1::Fact) -> Option<Message> {
        if !self.eligible {
            return None;
        }
        // A new visit is the only way to restore trust after loss or revocation.
        if let Some(Body::Inventory(inv)) = &fact.body {
            let text = inv.guild_line.as_ref()?;
            if !inv.live_capture
                || inv.source_ms != fact.ts_ns / 1_000_000
                || !self.matches(fact)
                || !self.player.as_ref().is_some_and(|(instance, actor)| {
                    *instance == inv.instance_id && actor == &inv.character_id
                })
            {
                return None;
            }
            return Some(Message {
                scope: self.guild_scope(fact.source_zone?)?,
                line: Line {
                    ms: inv.source_ms,
                    text: text.clone(),
                },
            });
        }
        if let Some(Body::Entity(entity)) = &fact.body
            && entity.is_local != Some(true)
            && self
                .player
                .as_ref()
                .is_some_and(|p| p.0 == entity.instance_id)
        {
            self.invalidate_guild();
        }
        self.observe(fact);
        None
    }
}

#[derive(Deserialize)]
pub(crate) struct Request {
    pub(crate) source: SourceKey,
    pub(crate) visit: String,
    pub(super) start: Option<i64>,
    pub(super) end: Option<i64>,
    pub(super) search: String,
    pub(super) before: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Page {
    pub(super) rows: Vec<Line>,
    pub(super) before: Option<String>,
}

impl Scope {
    pub(super) fn account_tag(&self) -> String {
        let key = format!("guild-v1/{}/{}", self.region as i32, self.account_id);
        let mut tag = String::new();
        for byte in digest(&SHA256, key.as_bytes()).as_ref() {
            write!(tag, "{byte:02x}").unwrap();
        }
        tag
    }
}

impl History {
    fn guild_path(&self, scope: &Scope) -> (PathBuf, String) {
        let tag = scope.account_tag();
        (
            self.directory.join("guild").join(format!("{tag}.sqlite")),
            tag,
        )
    }

    pub(super) fn append_guild(&self, messages: &[Message]) -> Result<(), HistoryError> {
        for group in messages.chunk_by(|a, b| a.scope == b.scope) {
            let scope = &group[0].scope;
            let (path, tag) = self.guild_path(scope);
            std::fs::create_dir_all(self.directory.join("guild"))?;
            let mut db = Connection::open(path)?;
            let tx = db.transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS messages(
                id INTEGER PRIMARY KEY, region INTEGER NOT NULL, account TEXT NOT NULL,
                ms INTEGER NOT NULL, body TEXT NOT NULL)",
            )?;
            {
                let mut stmt =
                    tx.prepare("INSERT INTO messages(region,account,ms,body) VALUES(?,?,?,?)")?;
                for msg in group {
                    stmt.execute(params![
                        scope.region as i32,
                        tag,
                        msg.line.ms,
                        msg.line.text
                    ])?;
                }
            }
            tx.commit()?;
        }
        Ok(())
    }

    pub(crate) fn guild_page(&self, scope: &Scope, request: Request) -> Result<Page, HistoryError> {
        let (path, tag) = self.guild_path(scope);
        let mut page = Page {
            rows: vec![],
            before: None,
        };
        if !path.try_exists()? {
            return Ok(page);
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let before = request
            .before
            .map(|s| s.parse::<i64>())
            .transpose()
            .map_err(|_| HistoryError::Invalid)?
            .unwrap_or(i64::MAX);
        let mut stmt = db.prepare(
            "SELECT id,ms,body FROM messages
            WHERE region=? AND account=? AND id<? AND ms>=? AND ms<? ORDER BY id DESC",
        )?;
        let mut records = stmt.query(params![
            scope.region as i32,
            tag,
            before,
            request.start.unwrap_or(i64::MIN),
            request.end.unwrap_or(i64::MAX)
        ])?;
        let word = request.search.trim().to_lowercase();
        let mut last = None;
        while let Some(record) = records.next()? {
            let text: String = record.get(2)?;
            if !word.is_empty() && !text.to_lowercase().contains(&word) {
                continue;
            }
            if page.rows.len() == 100 {
                page.before = last;
                break;
            }
            last = Some(record.get::<_, i64>(0)?.to_string());
            page.rows.push(Line {
                ms: record.get(1)?,
                text,
            });
        }
        Ok(page)
    }
}
