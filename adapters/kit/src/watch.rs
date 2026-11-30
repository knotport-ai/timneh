//! Waiting for files to change, for `collect` with `follow`.
//!
//! [`Watch`] uses the system's file change notifications. When they cannot
//! be set up, [`Watch::working`] is false and the adapter should look at its
//! files itself at least once a second.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::Collect;

/// How long to gather more notifications after the first one.
const GATHER: Duration = Duration::from_millis(30);

enum Msg {
    Paths(Vec<PathBuf>),
    Rescan,
}

/// What changed while waiting.
#[derive(Debug, Default)]
pub struct Changes {
    /// Paths that were created, written, renamed or removed.
    pub paths: Vec<PathBuf>,
    /// The notification may omit some affected files: look at everything.
    pub rescan: bool,
}

pub struct Watch {
    rx: Receiver<Msg>,
    watcher: Option<RecommendedWatcher>,
}

impl Watch {
    /// Watches each folder or file, recursively when its flag is set.
    /// Targets that do not exist are left out.
    pub fn new(targets: &[(PathBuf, bool)]) -> Watch {
        let (tx, rx) = channel();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let msg = match res {
                Ok(ev) if ev.need_rescan() => Msg::Rescan,
                // Files may already exist under a new directory before the
                // watcher receives separate notifications for them.
                Ok(ev)
                    if matches!(
                        ev.kind,
                        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                    ) && ev.paths.iter().any(|path| path.is_dir()) =>
                {
                    Msg::Rescan
                }
                Ok(ev) => Msg::Paths(ev.paths),
                Err(_) => Msg::Rescan,
            };
            let _ = tx.send(msg);
        });
        let watcher = watcher.ok().and_then(|mut w| {
            let mut any = false;
            for (path, recursive) in targets {
                let mode = if *recursive {
                    RecursiveMode::Recursive
                } else {
                    RecursiveMode::NonRecursive
                };
                if path.exists() && w.watch(path, mode).is_ok() {
                    any = true;
                }
            }
            any.then_some(w)
        });
        Watch { rx, watcher }
    }

    /// True when notifications are coming.
    pub fn working(&self) -> bool {
        self.watcher.is_some()
    }

    /// Waits up to `max` for changes. Returns what changed (nothing on a
    /// timeout), or `None` when the call is stopping.
    pub fn wait(&self, call: &Collect, max: Duration) -> Option<Changes> {
        let end = Instant::now() + max;
        let mut changes = Changes::default();
        let mut got = false;
        loop {
            if call.stopping() {
                return None;
            }
            let now = Instant::now();
            if now >= end {
                break;
            }
            let slice = (end - now).min(Duration::from_millis(50));
            match self.rx.recv_timeout(slice) {
                Ok(msg) => {
                    add(&mut changes, msg);
                    got = true;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        if got {
            let until = Instant::now() + GATHER;
            while let Ok(msg) = self
                .rx
                .recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                add(&mut changes, msg);
            }
        }
        changes.paths.sort();
        changes.paths.dedup();
        Some(changes)
    }
}

fn add(changes: &mut Changes, msg: Msg) {
    match msg {
        Msg::Paths(p) => changes.paths.extend(p),
        Msg::Rescan => changes.rescan = true,
    }
}
