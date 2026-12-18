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
    #[serde(flatten)]
    pub(super) filters: Filters,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SharedRequest {
    pub(super) region: i32,
    pub(super) alias: usize,
    #[serde(flatten)]
    pub(super) filters: Filters,
}

#[derive(Deserialize)]
pub(super) struct Filters {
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
        if messages.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(self.directory.join("guild"))?;
        // Keep writing independent archives. The worker reports partial failure without retrying.
        let mut result = Ok(());
        for group in messages.chunk_by(|a, b| a.scope == b.scope) {
            if let Err(error) = self.append_guild_group(group) {
                result = Err(error);
            }
        }
        result
    }

    fn append_guild_group(&self, group: &[Message]) -> Result<(), HistoryError> {
        let scope = &group[0].scope;
        let (path, tag) = self.guild_path(scope);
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
        Ok(())
    }

    pub(crate) fn guild_page(&self, scope: &Scope, request: Request) -> Result<Page, HistoryError> {
        let (path, tag) = self.guild_path(scope);
        if !path.try_exists()? {
            return Ok(Page {
                rows: vec![],
                before: None,
            });
        }
        Self::read_guild(path, scope.region as i32, &tag, request.filters)
    }

    pub(super) fn guild_accounts(&self) -> Result<Vec<(i32, String)>, HistoryError> {
        let dir = self.directory.join("guild");
        if !dir.try_exists()? {
            return Ok(vec![]);
        }
        if !dir.symlink_metadata()?.is_dir() {
            return Err(HistoryError::Invalid);
        }
        let mut accounts = Vec::new();
        for file in std::fs::read_dir(dir)? {
            let file = file?;
            let name = file.file_name();
            let Some(tag) = name.to_str().and_then(|s| s.strip_suffix(".sqlite")) else {
                continue;
            };
            if tag.len() != 64
                || !tag.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                || !file.file_type()?.is_file()
            {
                continue;
            }
            // A damaged or misplaced archive must not hide unrelated accounts.
            let Ok(db) = Connection::open_with_flags(file.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)
            else {
                continue;
            };
            if let Ok(region) = db.query_row(
                "SELECT region FROM messages WHERE account=? LIMIT 1",
                [tag],
                |row| row.get::<_, i32>(0),
            ) && matches!(
                v1::Region::try_from(region),
                Ok(v1::Region::Tw | v1::Region::Jp)
            ) {
                accounts.push((region, tag.to_owned()));
            }
        }
        Ok(accounts)
    }

    pub(super) fn shared_guild_page(
        &self,
        region: i32,
        tag: &str,
        filters: Filters,
    ) -> Result<Page, HistoryError> {
        let dir = self.directory.join("guild");
        let path = dir.join(format!("{tag}.sqlite"));
        if !dir.symlink_metadata()?.is_dir() || !path.symlink_metadata()?.is_file() {
            return Err(HistoryError::Invalid);
        }
        Self::read_guild(path, region, tag, filters)
    }

    fn read_guild(
        path: PathBuf,
        region: i32,
        tag: &str,
        request: Filters,
    ) -> Result<Page, HistoryError> {
        let mut page = Page {
            rows: vec![],
            before: None,
        };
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
            region,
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
