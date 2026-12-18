//! One local page, one witnessed visit, and one in-flight public catalog check.
//! Selection and verification are separate. Only a verified intersection inserts a Job.
use super::*;
use std::time::{Duration, Instant};
const DAY: i64 = 86_400_000;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(3);
const LEASE: Duration = Duration::from_secs(120);

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Intent {
    page: u64,
    subscription: u64,
    process: String,
    source: String,
    visit: String,
    revision: String,
    sequence: u64,
    #[serde(default)]
    policy: u64,
    // At most the outstanding selections, oldest first. A skipped sequence
    // without proof of continuity cannot keep an old ticket alive.
    #[serde(default)]
    preceding: Vec<Vec<String>>,
    products: Vec<String>,
}

#[derive(Default)]
struct Page {
    generation: u64,
    subscription: u64,
    sequence: u64,
    connected: bool,
    closing: bool,
    policy: u64,
}

#[derive(Default)]
pub(super) struct Restock {
    page: Page,
    region: Option<v1::Region>,
    zone: Option<u64>,
    identity_zone: Option<u64>,
    identified: bool,
    full_ns: Option<i64>,
    visit: u64,
    witnessed: bool,
    index: Option<u32>,
    revision: u64,
    retired: u64,
    selected: BTreeSet<String>,
    renewed: Option<Instant>,
    window: Option<Window>,
    pending: Option<Probe>,
    // Keep outstanding request identity even when the source or intent changes.
    serial: u64,
    busy: bool,
    last_wall: Option<i64>,
}
struct Window {
    finish: i64,
    attempts: u8,
    retry_after: Option<Instant>,
    verified: BTreeSet<String>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Probe {
    serial: u64,
    source: SourceKey,
    revision: u64,
    region: v1::Region,
    finish: i64,
    started: Instant,
}

fn valid(ms: i64) -> bool {
    (946684800000..4102444800000).contains(&ms)
}
fn offset(region: v1::Region) -> Option<i32> {
    match region {
        v1::Region::Tw => Some(480),
        v1::Region::Jp => Some(540),
        _ => None,
    }
}
fn canonical(key: &str) -> bool {
    key.parse::<u32>()
        .is_ok_and(|n| n != 0 && n.to_string() == key)
}
impl Probe {
    pub(crate) fn request(self) -> v1::request::Body {
        v1::request::Body::Content(v1::ContentQuery {
            region: self.region as i32,
            source_generation: self.source.source,
            body: Some(v1::content_query::Body::Page(v1::PageQuery {
                kind: v1::PageKind::ShopProduct as i32,
                limit: 2048,
                cursor: String::new(),
            })),
        })
    }
    fn matches(self, r: &v1::ContentReply) -> bool {
        r.region == self.region as i32
            && r.source_generation == self.source.source
            && r.revision == self.revision
    }
    fn catalog(self, r: &v1::ContentReply) -> Option<BTreeSet<String>> {
        if !self.matches(r) || r.status() != v1::ContentStatus::Ok || r.stale_cursor == Some(true) {
            return None;
        }
        let v1::content_reply::Body::Page(page) = r.body.as_ref()? else {
            return None;
        };
        if !page.next_cursor.is_empty() || !(1..=2048).contains(&page.items.len()) {
            return None;
        }
        let minutes = offset(self.region)?;
        let monday = (self.finish + i64::from(minutes - 360) * 60000)
            .div_euclid(DAY)
            .rem_euclid(7)
            == 4;
        let mut seen = BTreeSet::new();
        let mut due = BTreeSet::new();
        for item in &page.items {
            let v1::content_entry::Body::ShopProduct(row) = item.body.as_ref()? else {
                return None;
            };
            if !canonical(&row.key) || !seen.insert(&row.key) {
                return None;
            }
            if row.payment_item != 0
                && row.base_price != 0
                && row.restock_utc_offset_minutes == Some(minutes)
                && (row.restock_cycle == "Daily" || (monday && row.restock_cycle == "Weekly"))
            {
                due.insert(row.key.clone());
            }
        }
        Some(due)
    }
}

impl Restock {
    pub(super) fn new_source(&mut self) -> Self {
        Self {
            page: std::mem::take(&mut self.page),
            serial: self.serial,
            busy: self.busy,
            ..Default::default()
        }
    }
    fn reset(&mut self) {
        self.visit += 1;
        self.witnessed = false;
        self.index = None;
        self.renewed = None;
        self.selected.clear();
        self.window = None;
        self.pending = None;
    }
}

impl Work {
    pub(crate) fn restock_live(&mut self, region: i32) {
        if self.source.is_some() {
            self.restock.region = v1::Region::try_from(region)
                .ok()
                .filter(|&r| offset(r).is_some());
        }
    }
    fn withdraw(&mut self) {
        self.jobs.retain(|job| job.kind != Kind::Restock);
        for ((job, _), claim) in &mut self.warned {
            if job.kind == Kind::Restock {
                claim.batch = None;
            }
        }
    }
    fn clear_selection(&mut self) {
        let r = &mut self.restock;
        r.selected.clear();
        r.renewed = None;
        r.window = None;
        r.pending = None;
        self.withdraw();
    }
    pub(crate) fn restock_lost(&mut self) {
        self.restock.full_ns = None;
        self.restock_visit_lost();
    }
    fn restock_visit_lost(&mut self) {
        self.restock.identified = false;
        self.restock.identity_zone = None;
        self.restock.reset();
        self.withdraw();
    }
    pub(crate) fn restock_batch(&mut self) {
        self.restock.index = None
    }
    pub(crate) fn restock_fact(&mut self, f: &v1::Fact, index: u32) {
        let r = &mut self.restock;
        if r.region.is_none() || r.region != Some(f.region()) {
            return;
        }
        let zone = f.personal_zone.or(f.source_zone);
        let foreign = f
            .personal_zone
            .zip(f.source_zone)
            .is_some_and(|(a, b)| a != b)
            || zone.zip(r.zone).is_some_and(|(a, b)| a != b);
        match &f.body {
            Some(Body::Zone(z)) if z.zone_generation > r.zone.unwrap_or(0) => {
                // CharacterOverview retains ordinary inventory across zones.
                r.zone = Some(z.zone_generation);
                self.restock_visit_lost();
            }
            Some(Body::Entity(e)) if e.is_local == Some(true) && e.instance_id != 0 => {
                if foreign || self.owner.is_none() {
                    self.restock_lost();
                    return;
                }
                r.identified = true;
                r.identity_zone = zone;
            }
            Some(Body::Inventory(i))
                if i.guild_line.is_none()
                    && !i.job_reset_update
                    && !i.shop_update
                    && i.item_update.is_none()
                    && i.quest_update.is_none()
                    && !i.mission_update
                    && i.facility_update.is_none() =>
            {
                if foreign || zone.is_some() && zone != r.zone.or(r.identity_zone) {
                    return;
                }
                let Some((id, owner)) = &self.owner else {
                    return;
                };
                // As in CharacterOverview, only full inventory observations
                // advance this cursor. An earlier queued first snapshot is valid.
                if r.full_ns.is_some_and(|last| f.ts_ns < last) {
                    return;
                }
                if i.instance_id != *id
                    || i.character_id != owner.character
                    || f.account_id != owner.account
                {
                    r.reset();
                    self.withdraw();
                    return;
                }
                // Missing details also replace the UI's inventory and must
                // prevent an older full in the same millisecond being tagged.
                r.full_ns = Some(f.ts_ns);
                if !r.identified
                    || !i.live_capture
                    || i.details.is_none()
                    || i.progress.is_none()
                    || !valid(i.source_ms)
                    || self.last != Some(i.source_ms)
                    || (f.ts_ns != 0 && f.ts_ns / 1000000 != i.source_ms)
                {
                    r.reset();
                    self.withdraw();
                    return;
                }
                if r.page.connected {
                    r.witnessed = true;
                    r.index = Some(index);
                }
            }
            _ => {}
        }
    }
    pub(crate) fn witness(&self) -> Option<(u64, u32)> {
        Some((self.restock.visit, self.restock.index?))
    }
    pub(crate) fn restock_page(&mut self) -> u64 {
        self.restock.reset();
        self.withdraw();
        let page = self.restock.page.generation + 1;
        self.restock.page = Page {
            generation: page,
            closing: self.restock.page.closing,
            policy: self.restock.page.policy,
            ..Default::default()
        };
        page
    }
    pub(crate) fn page(&self) -> u64 {
        self.restock.page.generation
    }
    pub(crate) fn restock_bind(&mut self, page: u64, subscription: u64) -> bool {
        if self.restock.page.closing
            || page == 0
            || page != self.page()
            || subscription <= self.restock.page.subscription
        {
            return false;
        }
        self.restock.reset();
        self.withdraw();
        self.restock.page = Page {
            generation: page,
            subscription,
            connected: true,
            sequence: 0,
            policy: self.restock.page.policy,
            closing: false,
        };
        true
    }
    pub(crate) fn connected(&self, page: u64, subscription: u64) -> bool {
        let p = &self.restock.page;
        p.connected && p.generation == page && p.subscription == subscription
    }
    pub(crate) fn disconnect(&mut self, page: u64, subscription: u64) {
        if self.connected(page, subscription) {
            self.restock.page.connected = false;
            self.restock.reset();
            self.withdraw();
        }
    }
    pub(crate) fn restock_exit(&mut self) {
        self.restock.page.closing = true;
        self.restock.page.connected = false;
        self.restock_lost();
    }

    pub(crate) fn remote_delivery_changed(&mut self) {
        self.restock.page.policy += 1;
        self.clear_selection();
    }

    pub(crate) fn policy(&self) -> u64 {
        self.restock.page.policy
    }

    pub(crate) fn restock_revision(&mut self, process: u64, reply: &v1::ContentReply) {
        let r = &mut self.restock;
        if self.source
            != Some(SourceKey {
                process,
                source: reply.source_generation,
            })
            || r.region != Some(reply.region())
        {
            return;
        }
        // The service can retire outstanding replies with the old revision
        // before the first result from the next installation arrives.
        let bad_cursor = reply.stale_cursor == Some(true) && reply.body.is_none();
        if reply.status() == v1::ContentStatus::Stale && !bad_cursor && reply.revision >= r.revision
        {
            r.retired = r.retired.max(reply.revision);
            self.clear_selection();
        } else if reply.revision > r.revision {
            r.revision = reply.revision;
            self.clear_selection();
        }
    }
    pub(crate) fn restock_apply(&mut self, intent: Intent) -> bool {
        let Some(source) = self.source else {
            return false;
        };
        let r = &self.restock;
        if !self.connected(intent.page, intent.subscription)
            || !r.witnessed
            || intent.process != source.process.to_string()
            || intent.source != source.source.to_string()
            || intent.visit != r.visit.to_string()
            || intent.sequence <= r.page.sequence
        {
            return false;
        }
        let skipped = intent.sequence - r.page.sequence - 1;
        self.restock.page.sequence = intent.sequence;
        if intent.products.is_empty() {
            self.clear_selection();
            return true;
        }
        let r = &mut self.restock;
        let count = intent.products.len();
        if intent.policy != r.page.policy
            || r.revision <= r.retired
            || intent.revision != r.revision.to_string()
            || count > 2048
            || !intent.products.iter().all(|k| canonical(k))
        {
            self.clear_selection();
            return false;
        }
        let selected: BTreeSet<_> = intent.products.into_iter().collect();
        if selected.len() != count {
            self.clear_selection();
            return false;
        }
        r.renewed = Some(Instant::now());
        r.selected = selected;
        r.pending = None;
        if let Some(window) = &r.window
            && !window.verified.is_disjoint(&r.selected)
        {
            let finish = window.finish;
            let continuous = skipped == 0
                || (skipped <= 8
                    && skipped <= intent.preceding.len() as u64
                    && intent
                        .preceding
                        .iter()
                        .rev()
                        .take(skipped as usize)
                        .all(|keys| {
                            keys.len() <= 2048 && keys.iter().any(|k| window.verified.contains(k))
                        }));
            if !continuous {
                self.withdraw();
            }
            // The page may have been verified for weekly products only.
            // Recompute the intersection even if no job existed until now.
            self.jobs.insert(Job {
                finish,
                kind: Kind::Restock,
            });
        } else {
            r.window = None;
            self.withdraw();
        }
        true
    }
    pub(crate) fn restock_check(&mut self, page: u64, subscription: u64, sequence: u64) -> bool {
        if !self.connected(page, subscription) || self.restock.page.sequence != sequence {
            return false;
        }
        let Some(renewed) = self.restock.renewed else {
            return false;
        };
        if renewed.elapsed() < LEASE {
            self.restock.renewed = Some(Instant::now());
            return true;
        }
        self.clear_selection();
        false
    }
    pub(super) fn restock_clock(&mut self, now: i64) {
        let r = &mut self.restock;
        if r.region.is_some() && valid(now) {
            // Keep the boundary through a brief opt-out, including a late reply.
            r.last_wall = Some(now.max(r.last_wall.unwrap_or(now)));
        }
        if r.selected.is_empty() {
            return;
        }
        if r.renewed.is_none_or(|i| i.elapsed() >= LEASE)
            || !valid(now)
            || self.last.is_none_or(|ms| !valid(ms))
        {
            self.clear_selection();
            return;
        }
        if let Some(window) = &r.window
            && (now >= window.finish || now < window.finish - LEAD_MS)
        {
            r.window = None;
            r.pending = None;
            self.withdraw();
        }
    }
    pub(crate) fn restock_query(&mut self, now: i64) -> Option<Probe> {
        self.restock_clock(now);
        let r = &mut self.restock;
        if r.selected.is_empty() || r.busy {
            return None;
        }
        let region = r.region?;
        let shifted = now + i64::from(offset(region)? - 360) * 60000;
        let finish = now + DAY - shifted.rem_euclid(DAY);
        if !valid(finish)
            || finish - now > LEAD_MS
            || self.last? >= finish
            || r.last_wall? >= finish
        {
            return None;
        }
        let window = r.window.get_or_insert_with(|| Window {
            finish,
            attempts: 0,
            retry_after: None,
            verified: Default::default(),
        });
        if window.finish != finish
            || window.attempts >= 3
            || window.retry_after.is_some_and(|at| at > Instant::now())
            || !window.verified.is_empty()
        {
            return None;
        }
        window.attempts += 1;
        r.serial += 1;
        let probe = Probe {
            serial: r.serial,
            region,
            finish,
            revision: r.revision,
            source: self.source?,
            started: Instant::now(),
        };
        r.busy = true;
        r.pending = Some(probe);
        Some(probe)
    }
    pub(crate) fn restock_complete(
        &mut self,
        p: Probe,
        reply: Option<&v1::ContentReply>,
        now: i64,
    ) {
        self.restock_clock(now);
        let r = &mut self.restock;
        if p.serial != r.serial {
            return;
        }
        r.busy = false;
        if r.pending.take() != Some(p) {
            return;
        }
        let Some(w) = &mut r.window else { return };
        if let Some(reply) = reply
            && p.matches(reply)
            && p.started.elapsed() < TIMEOUT
            && self.last.is_some_and(|ms| ms < p.finish)
        {
            if matches!(
                reply.status(),
                v1::ContentStatus::Busy | v1::ContentStatus::NotReady
            ) {
                w.retry_after = Some(Instant::now() + Duration::from_millis(350));
                return;
            }
            if let Some(keys) = p.catalog(reply) {
                w.attempts = 3;
                w.verified = keys;
                if !w.verified.is_disjoint(&r.selected) {
                    self.jobs.insert(Job {
                        finish: p.finish,
                        kind: Kind::Restock,
                    });
                }
                return;
            }
        }
        w.attempts = 3;
    }
}
#[cfg(test)]
mod tests;
