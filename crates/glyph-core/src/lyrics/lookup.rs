//! One running lookup per song: the lyrics page, the version picker, a
//! download and an assistant asking for the same song share its requests.

use super::Lyrics;
use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// How long line-synced lyrics wait for something better before they show.
const LINE_SYNC_WAIT: Duration = Duration::from_millis(600);

/// A song looked up this recently is not looked up again only because a
/// source did not answer. Counts per song: other songs ask every source.
const RETRY_PAUSE: Duration = Duration::from_secs(5 * 60);

const STOPPED: &str = "lyrics lookup stopped before its end";

#[derive(Default)]
struct Progress {
    /// Everything found so far, best first.
    found: Vec<Lyrics>,
    line_synced_at: Option<Instant>,
    /// Set when every source answered or gave up: the song's lyrics from now on.
    end: Option<Result<Option<Lyrics>, String>>,
}

/// A running lookup somebody waits for.
#[derive(Clone)]
pub struct Lookup(watch::Receiver<Progress>);

impl Lookup {
    /// The first lyrics worth showing: word-synced ones at once, line-synced
    /// ones after a short wait, else what the whole lookup brings. `true`:
    /// sources are still being asked, better ones may follow.
    pub async fn first(&mut self) -> Result<(Option<Lyrics>, bool)> {
        loop {
            let (best, wait) = {
                let p = self.0.borrow_and_update();
                if let Some(end) = &p.end {
                    return end.clone().map(|best| (best, false)).map_err(|e| anyhow!(e));
                }
                (Lyrics::pick_best(&p.found), p.line_synced_at.map(|at| LINE_SYNC_WAIT.saturating_sub(at.elapsed())))
            };
            // An instrumental match wins over everything found later.
            if best.as_ref().is_some_and(|l| l.instrumental || l.has_word_sync()) {
                return Ok((best, true));
            }
            let changed = self.0.changed();
            let running = match wait {
                Some(left) => match tokio::time::timeout(left, changed).await {
                    Ok(r) => r.is_ok(),
                    Err(_) => return Ok((best, true)),
                },
                None => changed.await.is_ok(),
            };
            if !running {
                return if best.is_some() { Ok((best, false)) } else { Err(anyhow!(STOPPED)) };
            }
        }
    }

    /// Waits for every source: the song's lyrics, and all versions found.
    pub async fn end(mut self) -> Result<(Option<Lyrics>, Vec<Lyrics>)> {
        let p = self.0.wait_for(|p| p.end.is_some()).await.map_err(|_| anyhow!(STOPPED))?;
        match &p.end {
            Some(Ok(best)) => Ok((best.clone(), p.found.clone())),
            Some(Err(e)) => Err(anyhow!(e.clone())),
            None => Err(anyhow!(STOPPED)),
        }
    }
}

#[derive(Default)]
struct Table {
    running: HashMap<String, Lookup>,
    finished: HashMap<String, Instant>,
}

/// The lookups running now, by cache key.
#[derive(Clone, Default)]
pub struct Lookups(Arc<Mutex<Table>>);

impl Lookups {
    fn table(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Joins the running lookup of this song. When there is none, the caller
    /// also gets the [`Lead`] and has to do the work.
    pub fn join(&self, key: &str) -> (Lookup, Option<Lead>) {
        let mut table = self.table();
        if let Some(lookup) = table.running.get(key) {
            return (lookup.clone(), None);
        }
        let (progress, rx) = watch::channel(Progress::default());
        let lookup = Lookup(rx);
        table.running.insert(key.to_string(), lookup.clone());
        (lookup, Some(Lead { lookups: self.clone(), key: key.to_string(), progress }))
    }

    pub fn asked_lately(&self, key: &str) -> bool {
        self.table().finished.get(key).is_some_and(|at| at.elapsed() < RETRY_PAUSE)
    }
}

/// Belongs to the task that does the lookup. Dropping it takes the lookup off
/// the list and wakes everyone who waits, also when the task panicked, was
/// cancelled or never started.
pub struct Lead {
    lookups: Lookups,
    key: String,
    progress: watch::Sender<Progress>,
}

impl Lead {
    /// Another source answered: everything found so far, best first.
    pub fn found(&self, found: Vec<Lyrics>) {
        let synced = Lyrics::pick_best(&found).is_some_and(|l| l.is_synced());
        self.progress.send_modify(|p| {
            p.found = found;
            if synced && p.line_synced_at.is_none() {
                p.line_synced_at = Some(Instant::now());
            }
        });
    }

    /// Every source answered or gave up. `Err`: nothing found and not sure
    /// that there is nothing.
    pub fn end(self, end: Result<Option<Lyrics>, String>) {
        if end.is_ok() {
            let mut table = self.lookups.table();
            table.finished.retain(|_, at| at.elapsed() < RETRY_PAUSE);
            table.finished.insert(self.key.clone(), Instant::now());
        }
        self.progress.send_modify(|p| p.end = Some(end));
    }
}

impl Drop for Lead {
    fn drop(&mut self) {
        self.lookups.table().running.remove(&self.key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_lookup_is_shared_and_never_stays_behind() {
        let line = Lyrics::from_user_text("[00:01.00] a\n[00:02.00] b");
        let lookups = Lookups::default();
        let (mut waiting, lead) = lookups.join("k");
        let lead = lead.unwrap();
        assert!(lookups.join("k").1.is_none());
        lead.found(vec![line.clone()]);
        // Shown while the other sources are still being asked.
        assert_eq!(waiting.first().await.unwrap(), (Some(line.clone()), true));

        // Cancelled or panicked: nobody waits forever, the next one starts anew.
        drop(lead);
        assert!(waiting.end().await.is_err());
        assert!(!lookups.asked_lately("k"));
        let (waiting, lead) = lookups.join("k");
        lead.unwrap().end(Ok(Some(line.clone())));
        assert_eq!(waiting.end().await.unwrap().0, Some(line));
        assert!(lookups.asked_lately("k"));
        assert!(lookups.join("k").1.is_some());
    }
}
