//! Coalesce source snapshots, never enqueue one buffer per incoming batch.
//! The reader only holds the mailbox while swapping cheap Arc snapshots.
use super::{History, HistoryError, Session};
use crate::meter::{
    Meter,
    field_recording::{FieldRecording, Preferences},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Default)]
struct Pending {
    sources: VecDeque<(Session, Preferences)>,
    guild: Vec<super::guild::Message>,
    guild_bytes: usize,
    guild_overflow: bool,
    busy: bool,
    stopping: bool,
    rejected: Option<crate::meter::SourceKey>,
    overflow: bool,
    // Set by history's own segmentation, even if no view has queried the meter.
    deadline: Option<(crate::meter::SourceKey, u64, Option<i64>)>,
}

impl Pending {
    fn unchanged(&self, s: &Session) -> bool {
        self.deadline.is_some_and(|(key, version, idle)| {
            s.key == key
                && s.version == version
                && idle.is_none_or(|deadline| s.history_through().is_none_or(|t| t < deadline))
        })
    }
}
pub(crate) struct Notifier {
    settings: Arc<FieldRecording>,
    state: Arc<(Mutex<Pending>, Condvar)>,
}

pub(crate) struct Worker {
    state: Arc<(Mutex<Pending>, Condvar)>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl Notifier {
    pub(crate) fn guild(&self, message: super::guild::Message) {
        let (lock, cv) = &*self.state;
        let Ok(mut queue) = lock.lock() else { return };
        if queue.stopping {
            return;
        }
        let bytes = message.line.text.len() + message.scope.account_id.len();
        if queue.guild.len() >= 4096 || queue.guild_bytes + bytes > 4 * 1024 * 1024 {
            queue.guild_overflow = true;
        } else {
            queue.guild.push(message);
            queue.guild_bytes += bytes;
        }
        cv.notify_all();
    }

    pub(crate) fn schedule(&self, s: &Session) {
        let (lock, cv) = &*self.state;
        let prefs = self.settings.snapshot();
        let Ok(mut queue) = lock.lock() else { return };
        if queue.stopping || queue.rejected == Some(s.key) || queue.unchanged(s) {
            return;
        }
        if queue.sources.back().is_some_and(|(last, previous)| {
            last.key == s.key
                && last.identity_visit() == s.identity_visit()
                && *previous == prefs
                && last.incomplete == s.incomplete
        }) {
            queue.sources.pop_back();
        }
        if queue.sources.len() == 8 {
            // A missed snapshot may contain a preference change. Later facts
            // cannot safely recover that decision. Stop only this generation.
            queue.rejected = Some(s.key);
            queue.overflow = true;
            cv.notify_all();
            return;
        }
        queue.sources.push_back((s.clone(), prefs));
        cv.notify_all();
    }
}

impl History {
    pub(crate) fn attach(&self, meter: &mut Meter) -> Result<Worker, HistoryError> {
        let notifier = Notifier {
            settings: self.settings.clone(),
            state: Default::default(),
        };
        let state = notifier.state.clone();
        let mut db = self.clone();
        let join = thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                let (lock, cv) = &*state;
                let mut retry = None;
                loop {
                    let (next, overflow, guild, guild_overflow) = {
                        let mut pending = lock.lock().unwrap();
                        pending.busy = false;
                        cv.notify_all();
                        while pending.sources.is_empty()
                            && pending.guild.is_empty()
                            && !pending.stopping
                        {
                            pending = cv.wait(pending).unwrap();
                        }
                        if pending.sources.is_empty() && pending.guild.is_empty() {
                            return;
                        }
                        // A coalesced position may have arrived before the
                        // previous snapshot's deadline was known.
                        let next = pending
                            .sources
                            .pop_front()
                            .filter(|s| !pending.unchanged(&s.0));
                        pending.busy = true;
                        pending.guild_bytes = 0;
                        (
                            next,
                            std::mem::take(&mut pending.overflow),
                            std::mem::take(&mut pending.guild),
                            std::mem::take(&mut pending.guild_overflow),
                        )
                    };
                    if db.append_guild(&guild).is_err() || guild_overflow {
                        log::warn!("Some guild messages could not be saved");
                    }
                    if overflow {
                        log::warn!(
                            "History queue full, automatic saving stopped for the affected source"
                        );
                    }
                    let Some(next) = next else { continue };
                    let spans = super::settlements(&next.0);
                    let deadline = (next.0.key, next.0.version, spans.pending_idle_ns);
                    lock.lock().unwrap().deadline = Some(deadline);
                    if let Err(e) = db.reconcile(&next.0, next.1, spans) {
                        log::warn!("Could not save history ({e:?})");
                        // Let the next notification retry with its own snapshot
                        // and preferences. Keep filtering movement after a
                        // second failure until the version or idle span changes.
                        if retry != Some(deadline) {
                            retry = Some(deadline);
                            lock.lock().unwrap().deadline = None;
                        }
                    } else {
                        retry = None;
                    }
                }
            })?;
        let worker = Worker {
            state: notifier.state.clone(),
            join: Mutex::new(Some(join)),
        };
        meter.history = Some(notifier);
        Ok(worker)
    }
}

impl Worker {
    pub(crate) fn shutdown(&self) {
        let (lock, cv) = &*self.state;
        lock.lock().unwrap().stopping = true;
        cv.notify_all();
        if let Some(thread) = self.join.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.shutdown();
    }
}
#[cfg(test)]
impl Worker {
    pub(super) fn flush(&self) {
        let (lock, cv) = &*self.state;
        drop(
            cv.wait_while(lock.lock().unwrap(), |p| {
                p.busy || !p.sources.is_empty() || !p.guild.is_empty()
            })
            .unwrap(),
        );
    }
}
