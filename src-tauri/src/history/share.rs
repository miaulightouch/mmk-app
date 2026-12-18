use super::{History, HistoryError, Scope, Summary, guild};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};

// A share keeps opaque account tags only. Never recycle aliases when the
// list changes. The same region and tag can identify a guild archive.
#[derive(Default)]
pub(crate) struct Share {
    aliases: Mutex<HashMap<(i32, String), Alias>>,
}

#[derive(Default)]
struct Alias {
    number: usize,
    battles: bool,
    guild: bool,
}

fn register(aliases: &mut HashMap<(i32, String), Alias>, key: (i32, String)) -> &mut Alias {
    let number = aliases.len() + 1;
    aliases.entry(key).or_insert_with(|| Alias {
        number,
        ..Default::default()
    })
}

#[derive(Serialize)]
pub(crate) struct SharedSummary {
    region: i32,
    alias: usize,
    #[serde(flatten)]
    entry: Summary,
}

#[derive(Serialize)]
pub(crate) struct SharedAccount {
    region: i32,
    alias: usize,
}

impl Share {
    pub(crate) fn guild_accounts(&self, db: &History) -> Result<Vec<SharedAccount>, HistoryError> {
        let accounts = db.guild_accounts()?;
        let mut aliases = self.aliases.lock().map_err(|_| HistoryError::Unavailable)?;
        let mut rows = Vec::with_capacity(accounts.len());
        for (region, tag) in accounts {
            let entry = register(&mut aliases, (region, tag));
            entry.guild = true;
            rows.push(SharedAccount {
                region,
                alias: entry.number,
            });
        }
        rows.sort_by_key(|row| (row.region, row.alias));
        Ok(rows)
    }

    pub(crate) fn guild_page(
        &self,
        db: &History,
        request: guild::SharedRequest,
    ) -> Result<guild::Page, HistoryError> {
        let tag = self
            .aliases
            .lock()
            .map_err(|_| HistoryError::Unavailable)?
            .iter()
            .find(|((region, _), entry)| {
                entry.guild && *region == request.region && entry.number == request.alias
            })
            .map(|((_, tag), _)| tag.clone())
            .ok_or(HistoryError::Invalid)?;
        db.shared_guild_page(request.region, &tag, request.filters)
    }

    pub(crate) fn entries(&self, db: &History) -> Result<Vec<SharedSummary>, HistoryError> {
        let mut rows = db.scan(|id| db.header(id))?;
        rows.sort_by_key(|(_, e)| std::cmp::Reverse((e.saved_ns, e.id)));
        let mut aliases = self.aliases.lock().map_err(|_| HistoryError::Unavailable)?;
        Ok(rows
            .into_iter()
            .map(|(scope, entry)| {
                let region = scope.region as i32;
                let owner = register(&mut aliases, (region, scope.account_tag()));
                owner.battles = true;
                SharedSummary {
                    region,
                    alias: owner.number,
                    entry: entry.into(),
                }
            })
            .collect())
    }

    pub(crate) fn matches(&self, scope: &Scope, region: i32, alias: usize) -> bool {
        region == scope.region as i32
            && self.aliases.lock().is_ok_and(|aliases| {
                aliases
                    .get(&(region, scope.account_tag()))
                    .is_some_and(|entry| entry.battles && entry.number == alias)
            })
    }
}
