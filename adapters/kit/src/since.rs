//! Where a fresh source starts: the optional `since` of a `collect` call.
//!
//! A `collect` call whose cursor is null may carry `since`, an RFC 3339
//! time. Files last changed before it count as already read, and items that
//! occurred before it are left out; a thread is written only for the items
//! it still has after it. The comparison is made here, in one place, so
//! every adapter makes it the same way. An adapter keeps the time in its
//! cursor, so that a run which stops part way, and the runs after it, leave
//! out the same items (see [`crate::folders::FolderCursors::since`]).

use crate::time;

/// The time a source starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Since(i64);

impl Since {
    /// `since` from an RFC 3339 time, or `None` when it is not one.
    pub fn parse(s: &str) -> Option<Self> {
        time::parse_rfc3339_ms(s).map(Since)
    }

    /// `since` at a time in milliseconds since the epoch.
    pub fn from_ms(ms: i64) -> Self {
        Since(ms)
    }

    /// The time in milliseconds since the epoch.
    pub fn ms(&self) -> i64 {
        self.0
    }

    /// True when a file last changed at `mtime_ms` counts as already read.
    pub fn file_read(&self, mtime_ms: i64) -> bool {
        mtime_ms < self.0
    }

    /// True when an item that occurred at `at` (an RFC 3339 time) is left
    /// out. An item of unknown time is kept: pass the time of the item
    /// before it when the source gives one.
    pub fn skips(&self, at: Option<&str>) -> bool {
        at.and_then(time::parse_rfc3339_ms)
            .is_some_and(|t| t < self.0)
    }
}

/// [`Since::skips`] for an optional `since`: false when there is none.
pub fn skips(since: Option<Since>, at: Option<&str>) -> bool {
    since.is_some_and(|s| s.skips(at))
}

/// [`Since::file_read`] for an optional `since`: false when there is none.
pub fn file_read(since: Option<Since>, mtime_ms: i64) -> bool {
    since.is_some_and(|s| s.file_read(mtime_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_times() {
        let s = Since::parse("2026-01-02T10:00:00Z").unwrap();
        assert!(s.skips(Some("2026-01-02T09:59:59.999Z")));
        assert!(!s.skips(Some("2026-01-02T10:00:00.000Z")));
        assert!(!s.skips(Some("2026-01-02T11:00:00+01:00")));
        assert!(s.skips(Some("2026-01-02T10:59:00+01:00")));
        // Unknown or unreadable times are kept.
        assert!(!s.skips(None));
        assert!(!s.skips(Some("yesterday")));
        assert!(s.file_read(s.ms() - 1));
        assert!(!s.file_read(s.ms()));
        assert!(!skips(None, Some("2000-01-01T00:00:00Z")));
        assert!(!file_read(None, 0));
        assert!(Since::parse("2026-01-02").is_none());
    }
}
