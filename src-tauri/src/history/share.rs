use super::{History, HistoryError, Scope, Summary};
use serde::Serialize;
use std::{collections::HashMap, sync::Mutex};

// A share keeps opaque account tags only. Never recycle aliases when the
// list changes. The same region and tag can identify a guild archive.
#[derive(Default)]
pub(crate) struct Share {
    aliases: Mutex<HashMap<(i32, String), usize>>,
}

#[derive(Serialize)]
pub(crate) struct SharedSummary {
    region: i32,
    alias: usize,
    #[serde(flatten)]
    entry: Summary,
}

impl Share {
    pub(crate) fn entries(&self, db: &History) -> Result<Vec<SharedSummary>, HistoryError> {
        let mut rows = db.scan(|id| db.header(id))?;
        rows.sort_by_key(|(_, e)| std::cmp::Reverse((e.saved_ns, e.id)));
        let mut aliases = self.aliases.lock().map_err(|_| HistoryError::Unavailable)?;
        Ok(rows
            .into_iter()
            .map(|(scope, entry)| {
                let region = scope.region as i32;
                let next = aliases.len() + 1;
                let alias = *aliases.entry((region, scope.account_tag())).or_insert(next);
                SharedSummary {
                    region,
                    alias,
                    entry: entry.into(),
                }
            })
            .collect())
    }

    pub(crate) fn matches(&self, scope: &Scope, region: i32, alias: usize) -> bool {
        region == scope.region as i32
            && self
                .aliases
                .lock()
                .is_ok_and(|aliases| aliases.get(&(region, scope.account_tag())) == Some(&alias))
    }
}
